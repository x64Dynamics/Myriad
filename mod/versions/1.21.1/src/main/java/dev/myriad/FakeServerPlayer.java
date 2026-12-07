package dev.myriad;

import com.mojang.authlib.GameProfile;
import dev.myriad.motor.WaypointFollower;
import dev.myriad.spi.Platforms;
import dev.myriad.wire.BrainSocketClient;
import dev.myriad.wire.MiniJson;
import dev.myriad.wire.WireMessage;
import dev.myriad.wire.WireTypes;
import io.netty.channel.embedded.EmbeddedChannel;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.Connection;
import net.minecraft.network.DisconnectionDetails;
import net.minecraft.network.PacketListener;
import net.minecraft.network.PacketSendListener;
import net.minecraft.network.ProtocolInfo;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.PacketFlow;
import net.minecraft.network.protocol.common.ClientboundKeepAlivePacket;
import net.minecraft.network.protocol.common.ServerboundKeepAlivePacket;
import net.minecraft.network.protocol.game.ClientboundRotateHeadPacket;
import net.minecraft.network.protocol.game.ClientboundTeleportEntityPacket;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ClientInformation;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.server.network.CommonListenerCookie;
import net.minecraft.server.network.ServerCommonPacketListenerImpl;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.MoverType;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.entity.monster.Monster;
import net.minecraft.world.food.FoodProperties;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.ClickType;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.crafting.Ingredient;
import net.minecraft.world.item.crafting.Recipe;
import net.minecraft.world.item.crafting.RecipeHolder;
import net.minecraft.world.item.crafting.RecipeType;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.ChestBlock;
import net.minecraft.world.level.block.CropBlock;
import net.minecraft.world.level.block.DoorBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;

import java.io.IOException;
import java.net.InetSocketAddress;
import java.net.SocketAddress;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;

/**
 * Real ServerPlayer-backed FakePlayer body with full inventory, chunk streaming,
 * persistent vertical/step-up physics, crafting, combat, container interaction, and
 * direct BrainSocketClient wire control.
 */
public final class FakeServerPlayer extends ServerPlayer implements Platforms.BotBodyPlatform {
    public static final class DummyClientConnection extends Connection {
        private PacketListener storedListener;
        private boolean open = true;

        public DummyClientConnection() {
            super(PacketFlow.SERVERBOUND);
            new EmbeddedChannel(this);
        }

        @Override
        public <T extends PacketListener> void setupInboundProtocol(ProtocolInfo<T> info, T listener) {
            this.storedListener = listener;
        }

        @Override
        public void setupOutboundProtocol(ProtocolInfo<?> info) {
        }

        @Override
        public PacketListener getPacketListener() {
            return storedListener;
        }

        @Override
        public boolean isConnected() {
            return open;
        }

        @Override
        public boolean isMemoryConnection() {
            return false;
        }

        @Override
        public SocketAddress getRemoteAddress() {
            return new InetSocketAddress("127.0.0.1", 0);
        }

        @Override
        public void send(Packet<?> packet) {
            send(packet, null, true);
        }

        @Override
        public void send(Packet<?> packet, PacketSendListener listener) {
            send(packet, listener, true);
        }

        @Override
        public void send(Packet<?> packet, PacketSendListener listener, boolean flush) {
            if (packet instanceof ClientboundKeepAlivePacket && storedListener instanceof ServerCommonPacketListenerImpl) {
                long id = ((ClientboundKeepAlivePacket) packet).getId();
                ((ServerCommonPacketListenerImpl) storedListener).handleKeepAlive(new ServerboundKeepAlivePacket(id));
            }
            if (listener != null) {
                listener.onSuccess();
            }
        }

        @Override
        public void disconnect(DisconnectionDetails details) {
            open = false;
        }

        @Override
        public void handleDisconnection() {
            open = false;
        }
    }

    private final String botId;
    private final String botName;
    private final String rolePreset;
    private final WaypointFollower follower = new WaypointFollower();
    private final BrainSocketClient wireClient;
    private WireTypes.KinematicsPolicy policy = WireTypes.KinematicsPolicy.defaults();

    private String activeTask = null;
    private long tickCounter = 0L;
    private int lastChunkX = Integer.MIN_VALUE;
    private int lastChunkZ = Integer.MIN_VALUE;
    private double lastStreamX = Double.NaN;
    private double lastStreamZ = Double.NaN;

    private double velY = 0.0;
    private int jumpCooldownTicks = 0;
    private int sneakUntilTick = 0;
    private float lastBroadcastYaw = 0f;
    private double lastBroadcastX = Double.NaN;
    private double lastBroadcastZ = Double.NaN;

    private float manualForward = 0f;
    private float manualStrafe = 0f;
    private boolean manualJump = false;
    private boolean manualSprint = false;
    private boolean manualSneak = false;
    private long manualUntilMs = 0L;
    private volatile boolean pendingDespawn = false;
    private ItemStack stashedChestArmor = ItemStack.EMPTY;
    private int rocketBoostTicks = 0;
    private int rocketCooldownTicks = 0;
    private long lastStallReportMs = 0L;

    private FakeServerPlayer(
            MinecraftServer server,
            ServerLevel level,
            GameProfile profile,
            String botId,
            String botName,
            String rolePreset,
            String brainHost,
            int brainPort) {
        super(server, level, profile, ClientInformation.createDefault());
        this.botId = botId;
        this.botName = botName;
        this.rolePreset = rolePreset;
        this.wireClient = new BrainSocketClient(brainHost, brainPort);
    }

    public static FakeServerPlayer spawn(
            MinecraftServer server,
            ServerLevel level,
            String botName,
            String rolePreset,
            double x,
            double y,
            double z,
            float yaw,
            float pitch,
            String brainHost,
            int brainPort) {
        String botId = "fake-" + botName.toLowerCase(Locale.ROOT);
        UUID uuid = UUID.nameUUIDFromBytes(("OfflinePlayer:" + botName).getBytes(StandardCharsets.UTF_8));
        GameProfile profile = new GameProfile(uuid, botName);
        DummyClientConnection conn = new DummyClientConnection();
        FakeServerPlayer bot = new FakeServerPlayer(
                server, level, profile, botId, botName, rolePreset, brainHost, brainPort);

        server.getPlayerList().placeNewPlayer(conn, bot, CommonListenerCookie.createInitial(profile, false));
        Vec3 safePos = findSafeSpawnPos(level, x, y, z, botName);
        bot.teleportTo(level, safePos.x, safePos.y, safePos.z, yaw, 0f);
        bot.setYHeadRot(yaw);
        bot.gameMode.changeGameModeForPlayer(GameType.SURVIVAL);

        // Give practical survival gear if completely fresh so bots immediately work & look equipped
        boolean invEmpty = true;
        for (int i = 0; i < bot.getInventory().getContainerSize(); i++) {
            if (!bot.getInventory().getItem(i).isEmpty()) {
                invEmpty = false;
                break;
            }
        }
        if (invEmpty) {
            if ("miner".equalsIgnoreCase(rolePreset)) {
                bot.setItemSlot(EquipmentSlot.HEAD, new ItemStack(Items.DIAMOND_HELMET));
                bot.setItemSlot(EquipmentSlot.CHEST, new ItemStack(Items.DIAMOND_CHESTPLATE));
                bot.getInventory().setItem(0, new ItemStack(Items.DIAMOND_PICKAXE));
                bot.getInventory().setItem(1, new ItemStack(Items.TORCH, 64));
                bot.getInventory().setItem(2, new ItemStack(Items.COBBLESTONE, 64));
                bot.getInventory().setItem(3, new ItemStack(Items.COOKED_BEEF, 32));
                bot.getInventory().setItem(7, new ItemStack(Items.ELYTRA));
                bot.getInventory().setItem(8, new ItemStack(Items.FIREWORK_ROCKET, 32));
            } else {
                bot.setItemSlot(EquipmentSlot.HEAD, new ItemStack(Items.IRON_HELMET));
                bot.setItemSlot(EquipmentSlot.CHEST, new ItemStack(Items.IRON_CHESTPLATE));
                bot.getInventory().setItem(0, new ItemStack(Items.IRON_PICKAXE));
                bot.getInventory().setItem(1, new ItemStack(Items.IRON_AXE));
                bot.getInventory().setItem(2, new ItemStack(Items.CHEST, 4));
                bot.getInventory().setItem(3, new ItemStack(Items.OAK_PLANKS, 64));
                bot.getInventory().setItem(4, new ItemStack(Items.COOKED_BEEF, 32));
                bot.getInventory().setItem(7, new ItemStack(Items.ELYTRA));
                bot.getInventory().setItem(8, new ItemStack(Items.FIREWORK_ROCKET, 32));
                bot.setItemSlot(EquipmentSlot.OFFHAND, new ItemStack(Items.TORCH, 16));
            }
        }

        bot.connectToBrain();
        bot.streamNearbyChunks(2);
        bot.sendInventorySnapshot();
        bot.sendUniversalState(0L, "session", bot.buildSessionMap());
        bot.sendTelemetry();
        return bot;
    }

    private static Vec3 findSafeSpawnPos(ServerLevel level, double prefX, double prefY, double prefZ, String botName) {
        int ox = Math.floorMod(botName.hashCode(), 5) - 2;
        int oz = Math.floorMod(botName.hashCode() * 31 + botName.length(), 5) - 2;
        int baseX = (int) Math.floor(prefX) + ox;
        int baseZ = (int) Math.floor(prefZ) + oz;
        int refY = (int) Math.round(prefY);

        Vec3 bestPos = null;
        double bestScore = -Double.MAX_VALUE;

        for (int r = 0; r <= 6; r++) {
            for (int dx = -r; dx <= r; dx++) {
                for (int dz = -r; dz <= r; dz++) {
                    if (Math.max(Math.abs(dx), Math.abs(dz)) != r) continue;
                    int bx = baseX + dx;
                    int bz = baseZ + dz;
                    int heightY = level.getHeight(Heightmap.Types.MOTION_BLOCKING_NO_LEAVES, bx, bz);

                    for (int cand = 0; cand <= 13; cand++) {
                        int y = (cand == 0) ? heightY : (refY + 6 - (cand - 1));
                        if (!isSafeStandSpot(level, bx, y, bz)) continue;
                        double d2 = (bx + 0.5 - prefX) * (bx + 0.5 - prefX)
                                + (y - prefY) * (y - prefY) * 1.5
                                + (bz + 0.5 - prefZ) * (bz + 0.5 - prefZ);
                        double score = (level.canSeeSky(new BlockPos(bx, y + 1, bz)) ? 1000.0 : 0.0) - d2;
                        if (score > bestScore) {
                            bestScore = score;
                            bestPos = new Vec3(bx + 0.5, y, bz + 0.5);
                        }
                    }
                }
            }
            if (bestPos != null && bestScore > 900.0) {
                break;
            }
        }
        return bestPos != null ? bestPos : new Vec3(prefX, prefY, prefZ);
    }

    private static boolean isSafeStandSpot(ServerLevel level, int bx, int y, int bz) {
        if (y <= level.getMinBuildHeight() + 1 || y >= level.getMaxBuildHeight() - 3) {
            return false;
        }
        BlockPos gPos = new BlockPos(bx, y - 1, bz);
        BlockState ground = level.getBlockState(gPos);
        if (ground.getCollisionShape(level, gPos).isEmpty()
                || !ground.getFluidState().isEmpty()
                || ground.is(Blocks.MAGMA_BLOCK)
                || ground.is(Blocks.CACTUS)) {
            return false;
        }
        for (int dy = 0; dy <= 2; dy++) {
            BlockPos bPos = new BlockPos(bx, y + dy, bz);
            BlockState bs = level.getBlockState(bPos);
            if (!bs.getCollisionShape(level, bPos).isEmpty() || !bs.getFluidState().isEmpty()) {
                return false;
            }
        }
        return true;
    }

    private void connectToBrain() {
        try {
            wireClient.connect(new WireMessage.Hello(
                    botId,
                    botName,
                    WireTypes.BodyKind.SERVER_FAKE_PLAYER,
                    "1.21.1",
                    "fabric",
                    rolePreset,
                    Arrays.asList("recipes", "containers", "shulkers", "universal", "fake_player")));
        } catch (IOException e) {
            VersionAdapter.LOGGER.warn("FakePlayer {} could not connect to Brain: {}", botName, e.getMessage());
        }
    }

    public boolean tickBot() {
        if (pendingDespawn) {
            return false;
        }
        tickCounter++;
        if (jumpCooldownTicks > 0) jumpCooldownTicks--;
        if (rocketBoostTicks > 0) rocketBoostTicks--;
        if (rocketCooldownTicks > 0) rocketCooldownTicks--;
        super.doTick();

        if (sneakUntilTick > 0 && tickCounter >= sneakUntilTick) {
            setShiftKeyDown(false);
            sneakUntilTick = 0;
        }

        // Auto-eat food if hungry or hurt
        if (tickCounter % 40 == 0 && (getFoodData().getFoodLevel() < 16 || getHealth() < 15.0f)) {
            eatBestFoodIfNeeded();
        }

        // Pick up nearby item drops naturally
        List<ItemEntity> drops = serverLevel().getEntitiesOfClass(ItemEntity.class, getBoundingBox().inflate(2.2));
        for (ItemEntity itemEnt : drops) {
            if (!itemEnt.isRemoved() && !itemEnt.hasPickUpDelay()) {
                itemEnt.playerTouch(this);
            }
        }

        drainBrainMessages();

        // Execute manual controls, path follower, or stationary gravity physics
        long now = System.currentTimeMillis();
        if (manualUntilMs > now) {
            setSprinting(manualSprint);
            setShiftKeyDown(manualSneak);
            moveInput(manualForward, manualStrafe, manualJump, manualSprint, manualSneak);
        } else if (follower.remainingWaypoints() > 0) {
            follower.tick(this, policy);
        } else {
            if (isFallFlying() && onGround()) {
                stopFallFlying();
                restoreChestArmorAfterFlight();
            } else if (!stashedChestArmor.isEmpty() && onGround()) {
                restoreChestArmorAfterFlight();
            }
            if (activeTask != null && activeTask.startsWith("Navigating")) {
                activeTask = null;
            }
            moveInput(0f, 0f, false, false, tickCounter < sneakUntilTick);
        }

        // Sync smooth transform & head yaw to nearby client cameras
        boolean movedSignificantly = Double.isNaN(lastBroadcastX)
                || Math.abs(getX() - lastBroadcastX) > 0.08
                || Math.abs(getZ() - lastBroadcastZ) > 0.08
                || Math.abs(getYRot() - lastBroadcastYaw) > 2.5f;
        if (movedSignificantly && tickCounter % 2 == 0) {
            lastBroadcastX = getX();
            lastBroadcastZ = getZ();
            lastBroadcastYaw = getYRot();
            broadcastEntityTransform();
        }

        int cx = Math.floorDiv((int) Math.floor(getX()), 16);
        int cz = Math.floorDiv((int) Math.floor(getZ()), 16);
        boolean movedFar = Double.isNaN(lastStreamX)
                || Math.hypot(getX() - lastStreamX, getZ() - lastStreamZ) >= 12.0;
        if (cx != lastChunkX || cz != lastChunkZ || movedFar) {
            lastChunkX = cx;
            lastChunkZ = cz;
            lastStreamX = getX();
            lastStreamZ = getZ();
            streamNearbyChunks(2);
        }

        if (tickCounter % 5 == 0) {
            sendTelemetry();
        }
        if (tickCounter % 20 == 0) {
            sendInventorySnapshot();
            sendUniversalState(0L, "session", buildSessionMap());
        }
        return !pendingDespawn;
    }

    private void broadcastEntityTransform() {
        try {
            serverLevel().getChunkSource().broadcast(this, new ClientboundTeleportEntityPacket(this));
            byte headRot = (byte) Math.floor(getYHeadRot() * 256.0f / 360.0f);
            serverLevel().getChunkSource().broadcast(this, new ClientboundRotateHeadPacket(this, headRot));
        } catch (Throwable ignored) {
        }
    }

    private void drainBrainMessages() {
        if (!wireClient.isConnected()) {
            return;
        }
        WireMessage.Msg msg;
        while ((msg = wireClient.poll()) != null) {
            if (msg instanceof WireMessage.Welcome) {
                policy = ((WireMessage.Welcome) msg).kinematics;
            } else if (msg instanceof WireMessage.SendChatOut) {
                String text = ((WireMessage.SendChatOut) msg).message;
                server.getPlayerList().broadcastSystemMessage(
                        Component.literal(VersionAdapter.formatBotChatLine(text)), false);
            } else if (msg instanceof WireMessage.SetWaypointPath) {
                List<WireTypes.WaypointNode> nodes = ((WireMessage.SetWaypointPath) msg).nodes;
                follower.setPath(nodes);
                activeTask = nodes.isEmpty() ? null : ("Navigating (" + nodes.size() + " nodes)");
            } else if (msg instanceof WireMessage.MotorCommand) {
                handleMotorCommand((WireMessage.MotorCommand) msg);
            } else if (msg instanceof WireMessage.ContainerClickBatch) {
                WireMessage.ContainerClickBatch batch = (WireMessage.ContainerClickBatch) msg;
                for (WireTypes.ContainerClickOp op : batch.ops) {
                    ClickType ct = clickTypeFromInt(op.clickMode);
                    containerMenu.clicked(op.slot, op.button, ct, this);
                }
                sendAck(batch.actionId, true, null);
                sendInventorySnapshot();
            } else if (msg instanceof WireMessage.UniversalCommand) {
                handleUniversalCommand((WireMessage.UniversalCommand) msg);
            }
        }
    }

    private void handleMotorCommand(WireMessage.MotorCommand cmd) {
        boolean ok = true;
        String err = null;
        switch (cmd.kind) {
            case 0: // Stop
                follower.clear();
                manualUntilMs = 0L;
                activeTask = null;
                break;
            case 1: // DigBlock
                if (cmd.pos != null) {
                    ok = digBlock(cmd.pos, cmd.face);
                }
                break;
            case 2: // PlaceBlockState
                if (cmd.pos != null) {
                    ok = placeBlock(cmd.pos, cmd.face, cmd.blockState);
                }
                break;
            case 3: // InteractBlockFace
                if (cmd.pos != null) {
                    ok = interactFace(cmd.pos, cmd.face);
                }
                break;
            case 4: // UseHeldItem
                InteractionResult ur = gameMode.useItem(this, serverLevel(), getMainHandItem(), InteractionHand.MAIN_HAND);
                ok = ur.consumesAction();
                break;
            case 5: // EquipHotbar
                if (cmd.hotbarSlot != null) {
                    selectHotbarSlot(cmd.hotbarSlot);
                }
                break;
            case 6: // DropStack
                drop(true);
                break;
            case 7: // AttackEntity
                if (cmd.entityId != null) {
                    Entity target = serverLevel().getEntity(cmd.entityId.intValue());
                    if (target != null) {
                        attack(target);
                    } else {
                        ok = false;
                        err = "Entity not found";
                    }
                }
                break;
            case 8: // SmoothLookAt
                setLookAngles(cmd.lookYaw, cmd.lookPitch);
                break;
            default:
                break;
        }
        sendAck(cmd.actionId, ok, err);
    }

    private void handleUniversalCommand(WireMessage.UniversalCommand cmd) {
        Map<String, Object> payload = MiniJson.parseObject(cmd.payloadJson);
        String kind = cmd.actionKind;
        Map<String, Object> res = new LinkedHashMap<>();
        String stateKind = "action_result";

        try {
            if ("input.controls".equals(kind)) {
                List<Object> keys = MiniJson.getList(payload, "keys");
                long dur = MiniJson.getLong(payload, "durationMs", 450L);
                manualForward = 0f;
                manualStrafe = 0f;
                manualJump = false;
                manualSprint = false;
                manualSneak = false;
                for (Object kObj : keys) {
                    String k = String.valueOf(kObj).toLowerCase(Locale.ROOT);
                    if ("forward".equals(k) || "w".equals(k)) manualForward = 1f;
                    else if ("back".equals(k) || "backward".equals(k) || "s".equals(k)) manualForward = -1f;
                    else if ("left".equals(k) || "a".equals(k)) manualStrafe = -1f;
                    else if ("right".equals(k) || "d".equals(k)) manualStrafe = 1f;
                    else if ("jump".equals(k) || "space".equals(k)) manualJump = true;
                    else if ("sprint".equals(k)) manualSprint = true;
                    else if ("sneak".equals(k) || "shift".equals(k)) manualSneak = true;
                }
                manualUntilMs = System.currentTimeMillis() + dur;
                res.put("ok", true);
                res.put("durationMs", dur);
            } else if ("input.release_all".equals(kind)) {
                manualForward = 0f;
                manualStrafe = 0f;
                manualJump = false;
                manualSprint = false;
                manualSneak = false;
                manualUntilMs = 0L;
                setSprinting(false);
                setShiftKeyDown(false);
                res.put("ok", true);
            } else if ("input.look".equals(kind)) {
                float yaw = (float) MiniJson.getDouble(payload, "yaw", getYRot());
                float pitch = (float) MiniJson.getDouble(payload, "pitch", getXRot());
                setLookAngles(yaw, pitch);
                res.put("ok", true);
                res.put("yaw", getYRot());
                res.put("pitch", getXRot());
            } else if ("input.hotbar".equals(kind)) {
                int slot = MiniJson.getInt(payload, "slot", 0);
                selectHotbarSlot(slot);
                res.put("ok", true);
                res.put("slot", getInventory().selected);
            } else if ("input.dig".equals(kind)) {
                BlockPos target = resolveTargetBlock(payload);
                boolean dug = gameMode.destroyBlock(target);
                res.put("ok", dug);
                res.put("pos", Arrays.asList(target.getX(), target.getY(), target.getZ()));
            } else if ("input.place".equals(kind) || "input.use_item".equals(kind)) {
                BlockPos target = resolveTargetBlock(payload);
                boolean used = interactFace(
                        new WireTypes.BlockPos(target.getX(), target.getY(), target.getZ()),
                        WireTypes.BlockFace.UP);
                res.put("ok", used);
            } else if ("input.drop".equals(kind)) {
                boolean all = MiniJson.getBoolean(payload, "all", false);
                res.put("ok", drop(all));
            } else if ("input.command".equals(kind)) {
                String c = MiniJson.getString(payload, "command", "").trim();
                if (c.startsWith("/")) c = c.substring(1);
                if (!c.isEmpty()) {
                    server.getCommands().performPrefixedCommand(createCommandSourceStack(), c);
                }
                res.put("ok", !c.isEmpty());
            } else if ("input.chat".equals(kind)) {
                String m = MiniJson.getString(payload, "message", "");
                server.getPlayerList().broadcastSystemMessage(Component.literal("<" + botName + "> " + m), false);
                res.put("ok", true);
            } else if ("gui.inspect".equals(kind)) {
                stateKind = "gui";
                res = buildGuiSnapshot();
            } else if ("gui.click_slot".equals(kind)) {
                int slot = MiniJson.getInt(payload, "slot", 0);
                int button = MiniJson.getInt(payload, "button", 0);
                String mode = MiniJson.getString(payload, "mode", "PICKUP").toUpperCase(Locale.ROOT);
                ClickType ct = ClickType.valueOf(mode);
                containerMenu.clicked(slot, button, ct, this);
                sendInventorySnapshot();
                stateKind = "gui";
                res = buildGuiSnapshot();
            } else if ("gui.close".equals(kind)) {
                closeContainer();
                res.put("ok", true);
            } else if ("settings.get".equals(kind) || "settings.set".equals(kind)) {
                stateKind = "settings";
                res.put("bodyKind", "ServerFakePlayer");
                res.put("gameType", gameMode.getGameModeForPlayer().getName());
                if ("settings.set".equals(kind) && payload.containsKey("gameMode")) {
                    String gm = MiniJson.getString(payload, "gameMode", "survival").toUpperCase(Locale.ROOT);
                    gameMode.changeGameModeForPlayer(GameType.valueOf(gm));
                    res.put("gameType", gameMode.getGameModeForPlayer().getName());
                }
            } else if ("session.state".equals(kind)) {
                stateKind = "session";
                res = buildSessionMap();
            } else if ("session.disconnect".equals(kind)) {
                pendingDespawn = true;
                res.put("ok", true);
                res.put("disconnected", true);
            } else if ("bot.gather_nearest".equals(kind)) {
                res = handleGatherNearest(payload);
            } else if ("bot.craft".equals(kind)) {
                res = handleProceduralCraft(payload);
            } else if ("bot.drop_to_player".equals(kind)) {
                res = handleDropToPlayer(payload);
            } else if ("bot.attack_nearest_hostile".equals(kind)) {
                res = handleAttackNearestHostile(payload);
            } else if ("bot.look_at".equals(kind)) {
                res = handleLookAtTarget(payload);
            } else if ("bot.eat".equals(kind)) {
                boolean ate = eatBestFoodIfNeeded();
                res.put("ok", ate);
                res.put("food", getFoodData().getFoodLevel());
                res.put("health", getHealth());
            } else {
                res.put("ok", false);
                res.put("error", "Unsupported FakePlayer action: " + kind);
            }
        } catch (Exception e) {
            res.put("ok", false);
            res.put("error", e.getMessage());
        }

        sendUniversalState(cmd.actionId, stateKind, res);
    }

    private Map<String, Object> handleGatherNearest(Map<String, Object> payload) {
        String query = MiniJson.getString(payload, "query", "log").toLowerCase(Locale.ROOT);
        int radius = Math.max(4, Math.min(32, MiniJson.getInt(payload, "radius", 24)));
        boolean mineIfInReach = MiniJson.getBoolean(payload, "mineIfInReach", false);
        ServerLevel level = serverLevel();
        int bx = (int) Math.floor(getX());
        int by = (int) Math.floor(getY());
        int bz = (int) Math.floor(getZ());

        boolean isSpecificLogQuery = query.endsWith("_log") && !query.equals("_log");
        BlockPos best = null;
        String bestId = "";
        double bestDistSq = Double.MAX_VALUE;
        BlockPos fallbackLog = null;
        String fallbackLogId = "";
        double fallbackLogDistSq = Double.MAX_VALUE;
        BlockPos.MutableBlockPos m = new BlockPos.MutableBlockPos();
        for (int dy = -6; dy <= 10; dy++) {
            for (int dx = -radius; dx <= radius; dx++) {
                for (int dz = -radius; dz <= radius; dz++) {
                    m.set(bx + dx, by + dy, bz + dz);
                    BlockState st = level.getBlockState(m);
                    if (st.isAir() || st.getDestroySpeed(level, m) < 0f) continue;
                    String id = BuiltInRegistries.BLOCK.getKey(st.getBlock()).toString().toLowerCase(Locale.ROOT);
                    if (blockMatchesQuery(id, query)) {
                        double d2 = dx * dx + dy * dy + dz * dz;
                        if (d2 < bestDistSq) {
                            bestDistSq = d2;
                            best = m.immutable();
                            bestId = id;
                        }
                    } else if (isSpecificLogQuery && (id.contains("_log") || id.contains("_stem"))) {
                        double d2 = dx * dx + dy * dy + dz * dz;
                        if (d2 < fallbackLogDistSq) {
                            fallbackLogDistSq = d2;
                            fallbackLog = m.immutable();
                            fallbackLogId = id;
                        }
                    }
                }
            }
        }
        if (best == null && fallbackLog != null) {
            best = fallbackLog;
            bestId = fallbackLogId;
            bestDistSq = fallbackLogDistSq;
        }

        Map<String, Object> out = new LinkedHashMap<>();
        if (best == null) {
            out.put("ok", false);
            out.put("found", false);
            out.put("query", query);
            return out;
        }
        out.put("ok", true);
        out.put("found", true);
        out.put("x", best.getX());
        out.put("y", best.getY());
        out.put("z", best.getZ());
        out.put("block_id", bestId);
        out.put("distance", Math.sqrt(bestDistSq));
        if (mineIfInReach && bestDistSq <= 25.0) {
            lookAtPoint(best.getX() + 0.5, best.getY() + 0.5, best.getZ() + 0.5);
            swing(InteractionHand.MAIN_HAND, true);
            boolean broken = gameMode.destroyBlock(best);
            out.put("mined", broken);
            sendInventorySnapshot();
        }
        return out;
    }

    private static boolean blockMatchesQuery(String blockId, String query) {
        String q = query.replace("minecraft:", "").toLowerCase(Locale.ROOT).trim();
        if (q.equals("wood") || q.equals("log") || q.equals("logs") || q.equals("tree") || q.equals("trees")) {
            return blockId.contains("_log") || blockId.contains("_stem") || blockId.contains("wood");
        }
        if (q.equals("iron") || q.equals("iron_ingot") || q.equals("raw_iron")) {
            return blockId.contains("iron_ore");
        }
        if (q.equals("coal") || q.equals("fuel")) {
            return blockId.contains("coal_ore");
        }
        if (q.equals("diamond") || q.equals("diamonds")) {
            return blockId.contains("diamond_ore");
        }
        if (q.equals("gold") || q.equals("gold_ingot")) {
            return blockId.contains("gold_ore");
        }
        if (q.equals("copper")) {
            return blockId.contains("copper_ore");
        }
        if (q.equals("cobble") || q.equals("cobblestone") || q.equals("stone")) {
            return blockId.equals("minecraft:stone") || blockId.equals("minecraft:cobblestone") || blockId.equals("minecraft:deepslate");
        }
        if (q.equals("sand")) return blockId.contains("sand") && !blockId.contains("sandstone");
        if (q.equals("dirt")) return blockId.equals("minecraft:dirt") || blockId.equals("minecraft:grass_block");
        return blockId.contains(q);
    }

    private Map<String, Object> handleProceduralCraft(Map<String, Object> payload) {
        String wantedRaw = MiniJson.getString(payload, "item", "").toLowerCase(Locale.ROOT);
        int targetQty = Math.max(1, Math.min(64, MiniJson.getInt(payload, "qty", 1)));
        int crafted = 0;

        for (int attempt = 0; attempt < 3 && crafted < targetQty; attempt++) {
            for (RecipeHolder<?> holder : server.getRecipeManager().getRecipes()) {
                Recipe<?> recipe = holder.value();
                if (recipe.getType() != RecipeType.CRAFTING) continue;
                ItemStack resStack = recipe.getResultItem(server.registryAccess());
                if (resStack.isEmpty()) continue;
                String resId = BuiltInRegistries.ITEM.getKey(resStack.getItem()).toString().toLowerCase(Locale.ROOT);
                if (!resId.equals(wantedRaw) && !resId.endsWith(":" + wantedRaw.replace("minecraft:", "")) && !resId.contains(wantedRaw.replace("minecraft:", ""))) {
                    continue;
                }
                while (crafted < targetQty && tryConsumeIngredientsAndCraft(recipe, resStack)) {
                    crafted += resStack.getCount();
                }
                if (crafted >= targetQty) break;
            }
            // If missing planks or sticks for a torch/tool craft, pre-craft intermediates from logs/planks
            if (crafted == 0) {
                tryCraftIntermediate("planks");
                tryCraftIntermediate("stick");
            }
        }

        swing(InteractionHand.MAIN_HAND, true);
        sendInventorySnapshot();
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", crafted > 0);
        out.put("crafted", crafted);
        out.put("item", wantedRaw);
        return out;
    }

    private void tryCraftIntermediate(String substr) {
        for (RecipeHolder<?> holder : server.getRecipeManager().getRecipes()) {
            Recipe<?> r = holder.value();
            if (r.getType() != RecipeType.CRAFTING) continue;
            ItemStack st = r.getResultItem(server.registryAccess());
            String id = BuiltInRegistries.ITEM.getKey(st.getItem()).toString();
            if (id.contains(substr)) {
                if (tryConsumeIngredientsAndCraft(r, st)) {
                    return;
                }
            }
        }
    }

    private boolean tryConsumeIngredientsAndCraft(Recipe<?> recipe, ItemStack templateOutput) {
        List<Ingredient> ings = recipe.getIngredients();
        if (ings.isEmpty()) return false;
        // Build dry-run slot consumption counts
        int[] takeFromSlot = new int[getInventory().getContainerSize()];
        for (Ingredient ing : ings) {
            if (ing.isEmpty()) continue;
            boolean matched = false;
            for (int i = 0; i < getInventory().getContainerSize(); i++) {
                ItemStack invStack = getInventory().getItem(i);
                if (!invStack.isEmpty() && invStack.getCount() > takeFromSlot[i] && ing.test(invStack)) {
                    takeFromSlot[i]++;
                    matched = true;
                    break;
                }
            }
            if (!matched) {
                return false;
            }
        }
        for (int i = 0; i < takeFromSlot.length; i++) {
            if (takeFromSlot[i] > 0) {
                getInventory().removeItem(i, takeFromSlot[i]);
            }
        }
        ItemStack out = templateOutput.copy();
        if (!getInventory().add(out)) {
            drop(out, false, true);
        }
        return true;
    }

    private Map<String, Object> handleDropToPlayer(Map<String, Object> payload) {
        String playerName = MiniJson.getString(payload, "player", "");
        String filter = MiniJson.getString(payload, "item", "").toLowerCase(Locale.ROOT).replace("minecraft:", "");
        int maxQty = MiniJson.getInt(payload, "qty", 64);

        ServerPlayer targetPlayer = findOnlineHumanPlayer(playerName);
        if (targetPlayer != null) {
            lookAtPoint(targetPlayer.getX(), targetPlayer.getEyeY(), targetPlayer.getZ());
        }

        int dropped = 0;
        for (int i = 0; i < getInventory().getContainerSize() && dropped < maxQty; i++) {
            ItemStack st = getInventory().getItem(i);
            if (st.isEmpty()) continue;
            String id = BuiltInRegistries.ITEM.getKey(st.getItem()).toString().toLowerCase(Locale.ROOT);
            if (!filter.isEmpty() && !id.contains(filter)) continue;
            // Don't toss bot's primary tools/armor/food unless explicitly asked
            if (filter.isEmpty() && (i == 0 || id.contains("pickaxe") || id.contains("sword") || id.contains("axe") || id.contains("cooked_beef"))) {
                continue;
            }
            int take = Math.min(st.getCount(), maxQty - dropped);
            ItemStack toss = getInventory().removeItem(i, take);
            if (!toss.isEmpty()) {
                drop(toss, false, true);
                dropped += toss.getCount();
            }
        }
        swing(InteractionHand.MAIN_HAND, true);
        sendInventorySnapshot();
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", dropped > 0);
        out.put("dropped", dropped);
        return out;
    }

    private Map<String, Object> handleAttackNearestHostile(Map<String, Object> payload) {
        double radius = Math.max(3.0, Math.min(20.0, MiniJson.getDouble(payload, "radius", 10.0)));
        AABB box = getBoundingBox().inflate(radius);
        List<Monster> mobs = serverLevel().getEntitiesOfClass(Monster.class, box);
        Monster nearest = null;
        double bestDistSq = Double.MAX_VALUE;
        for (Monster m : mobs) {
            if (!m.isAlive()) continue;
            double d2 = distanceToSqr(m);
            if (d2 < bestDistSq) {
                bestDistSq = d2;
                nearest = m;
            }
        }
        Map<String, Object> out = new LinkedHashMap<>();
        if (nearest == null) {
            out.put("ok", true);
            out.put("hostile_found", false);
            return out;
        }
        lookAtPoint(nearest.getX(), nearest.getEyeY(), nearest.getZ());
        out.put("ok", true);
        out.put("hostile_found", true);
        out.put("mob_type", BuiltInRegistries.ENTITY_TYPE.getKey(nearest.getType()).toString());
        out.put("x", nearest.getX());
        out.put("y", nearest.getY());
        out.put("z", nearest.getZ());
        out.put("distance", Math.sqrt(bestDistSq));
        if (bestDistSq <= 16.0) {
            swing(InteractionHand.MAIN_HAND, true);
            attack(nearest);
            out.put("attacked", true);
        }
        return out;
    }

    private Map<String, Object> handleLookAtTarget(Map<String, Object> payload) {
        String playerName = MiniJson.getString(payload, "player", "");
        boolean wave = MiniJson.getBoolean(payload, "greet", false);
        double tx;
        double ty;
        double tz;
        ServerPlayer sp = findOnlineHumanPlayer(playerName);
        if (sp != null && !payload.containsKey("x")) {
            tx = sp.getX();
            ty = sp.getEyeY();
            tz = sp.getZ();
        } else {
            tx = MiniJson.getDouble(payload, "x", getX());
            ty = MiniJson.getDouble(payload, "y", getEyeY());
            tz = MiniJson.getDouble(payload, "z", getZ());
        }
        lookAtPoint(tx, ty, tz);
        if (wave) {
            setShiftKeyDown(true);
            sneakUntilTick = (int) (tickCounter + 6);
            swing(InteractionHand.MAIN_HAND, true);
        }
        broadcastEntityTransform();
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", true);
        out.put("yaw", getYRot());
        out.put("pitch", getXRot());
        return out;
    }

    private ServerPlayer findOnlineHumanPlayer(String preferredName) {
        for (ServerPlayer sp : server.getPlayerList().getPlayers()) {
            if (sp instanceof FakeServerPlayer) continue;
            if (preferredName == null || preferredName.isEmpty() || sp.getName().getString().equalsIgnoreCase(preferredName)) {
                return sp;
            }
        }
        for (ServerPlayer sp : server.getPlayerList().getPlayers()) {
            if (!(sp instanceof FakeServerPlayer)) return sp;
        }
        return null;
    }

    private void lookAtPoint(double tx, double ty, double tz) {
        double dx = tx - getX();
        double dy = ty - getEyeY();
        double dz = tz - getZ();
        double horiz = Math.sqrt(dx * dx + dz * dz);
        float yaw = (float) (Math.toDegrees(Math.atan2(dz, dx)) - 90.0);
        float pitch = (float) (-Math.toDegrees(Math.atan2(dy, Math.max(1e-4, horiz))));
        setLookAngles(yaw, pitch);
    }

    private boolean eatBestFoodIfNeeded() {
        if (getFoodData().getFoodLevel() >= 18 && getHealth() >= 18.0f) return false;
        for (int i = 0; i < getInventory().getContainerSize(); i++) {
            ItemStack st = getInventory().getItem(i);
            if (st.isEmpty()) continue;
            FoodProperties food = st.get(DataComponents.FOOD);
            if (food != null) {
                getFoodData().eat(food);
                st.shrink(1);
                swing(InteractionHand.MAIN_HAND, true);
                heal(2.0f);
                return true;
            }
        }
        return false;
    }

    private BlockPos resolveTargetBlock(Map<String, Object> payload) {
        if (payload.containsKey("x") && payload.containsKey("y") && payload.containsKey("z")) {
            return new BlockPos(
                    MiniJson.getInt(payload, "x", (int) Math.floor(getX())),
                    MiniJson.getInt(payload, "y", (int) Math.floor(getY())),
                    MiniJson.getInt(payload, "z", (int) Math.floor(getZ())));
        }
        double rad = Math.toRadians(getYRot());
        int tx = (int) Math.floor(getX() - Math.sin(rad) * 1.5);
        int ty = (int) Math.floor(getY());
        int tz = (int) Math.floor(getZ() + Math.cos(rad) * 1.5);
        return new BlockPos(tx, ty, tz);
    }

    private Map<String, Object> buildGuiSnapshot() {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("screen_class", containerMenu == inventoryMenu ? "ServerPlayerInventory" : "ServerContainerMenu");
        out.put("container_id", containerMenu.containerId);
        List<Map<String, Object>> slots = new ArrayList<>();
        for (Slot s : containerMenu.slots) {
            if (!s.getItem().isEmpty()) {
                Map<String, Object> sm = new LinkedHashMap<>();
                sm.put("index", s.index);
                sm.put("item", BuiltInRegistries.ITEM.getKey(s.getItem().getItem()).toString());
                sm.put("count", s.getItem().getCount());
                sm.put("enchantments", ItemComponents.toJsonEnchantments(s.getItem()));
                sm.put("nested_items", ItemComponents.toJsonNestedItems(s.getItem()));
                slots.add(sm);
            }
        }
        out.put("slots", slots);
        out.put("widgets", Collections.emptyList());
        return out;
    }

    private Map<String, Object> buildSessionMap() {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("in_world", true);
        out.put("is_fake_player", true);
        out.put("dimension", serverLevel().dimension().location().toString());
        out.put("game_mode", gameMode.getGameModeForPlayer().getName());
        out.put("x", getX());
        out.put("y", getY());
        out.put("z", getZ());
        return out;
    }

    private void sendUniversalState(long actionId, String stateKind, Map<String, Object> map) {
        if (!wireClient.isConnected()) return;
        try {
            wireClient.send(new WireMessage.UniversalState(botId, actionId, stateKind, MiniJson.stringify(map)));
        } catch (IOException ignored) {
        }
    }

    private void sendAck(long actionId, boolean success, String reason) {
        if (!wireClient.isConnected()) return;
        try {
            wireClient.send(new WireMessage.ActionAck(actionId, success, reason));
        } catch (IOException ignored) {
        }
    }

    private void sendTelemetry() {
        if (!wireClient.isConnected()) return;
        Vec3 v = getDeltaMovement();
        try {
            wireClient.send(new WireMessage.BotTelemetry(
                    botId,
                    serverLevel().dimension().location().toString(),
                    new WireTypes.Vec3d(getX(), getY(), getZ()),
                    new WireTypes.Vec3d(v.x, v.y, v.z),
                    getYRot(),
                    getXRot(),
                    getHealth(),
                    getFoodData().getFoodLevel(),
                    getInventory().selected,
                    activeTask));
        } catch (IOException ignored) {
        }
    }

    private void sendInventorySnapshot() {
        if (!wireClient.isConnected()) return;
        List<WireTypes.ItemStackWire> playerSlots = new ArrayList<>();
        for (int i = 0; i < getInventory().getContainerSize(); i++) {
            ItemStack stack = getInventory().getItem(i);
            if (!stack.isEmpty()) {
                playerSlots.add(ItemComponents.toWireStack((short) i, stack));
            }
        }
        List<WireTypes.ItemStackWire> cSlots = new ArrayList<>();
        if (containerMenu != inventoryMenu) {
            int limit = Math.max(0, containerMenu.slots.size() - 36);
            for (int i = 0; i < limit; i++) {
                ItemStack stack = containerMenu.slots.get(i).getItem();
                if (!stack.isEmpty()) {
                    cSlots.add(ItemComponents.toWireStack((short) i, stack));
                }
            }
        }
        try {
            wireClient.send(new WireMessage.InventorySnapshot(
                    botId,
                    containerMenu.containerId,
                    containerMenu == inventoryMenu ? null : containerMenu.getType().toString(),
                    playerSlots,
                    cSlots));
        } catch (IOException ignored) {
        }
    }

    public void streamNearbyChunks(int radiusChunks) {
        if (!wireClient.isConnected()) return;
        ServerLevel level = serverLevel();
        String dim = level.dimension().location().toString();
        int baseCx = Math.floorDiv((int) Math.floor(getX()), 16);
        int baseCy = Math.floorDiv((int) Math.floor(getY()), 16);
        int baseCz = Math.floorDiv((int) Math.floor(getZ()), 16);
        int minCy = Math.max(level.getMinSection(), baseCy - 1);
        int maxCy = Math.min(level.getMaxSection() - 1, baseCy + 2);

        for (int dcx = -radiusChunks; dcx <= radiusChunks; dcx++) {
            for (int dcz = -radiusChunks; dcz <= radiusChunks; dcz++) {
                for (int cy = minCy; cy <= maxCy; cy++) {
                    int cx = baseCx + dcx;
                    int cz = baseCz + dcz;
                    List<WireTypes.PaletteEntry> palette = new ArrayList<>();
                    Map<BlockState, Integer> stateToIdx = new LinkedHashMap<>();
                    int[] indices = new int[4096];

                    int ox = cx << 4;
                    int oy = cy << 4;
                    int oz = cz << 4;
                    BlockPos.MutableBlockPos mpos = new BlockPos.MutableBlockPos();
                    for (int ly = 0; ly < 16; ly++) {
                        for (int lz = 0; lz < 16; lz++) {
                            for (int lx = 0; lx < 16; lx++) {
                                mpos.set(ox + lx, oy + ly, oz + lz);
                                BlockState st = level.getBlockState(mpos);
                                Integer idx = stateToIdx.get(st);
                                if (idx == null) {
                                    idx = palette.size();
                                    stateToIdx.put(st, idx);
                                    String blockId = BuiltInRegistries.BLOCK.getKey(st.getBlock()).toString();
                                    palette.add(new WireTypes.PaletteEntry(
                                            blockId,
                                            inferBlockTraits(st, level, mpos),
                                            (long) Math.max(0f, st.getDestroySpeed(level, mpos)) * 1000L));
                                }
                                indices[(ly << 8) | (lz << 4) | lx] = idx;
                            }
                        }
                    }
                    try {
                        wireClient.send(new WireMessage.ChunkSectionDelta(dim, cx, cy, cz, palette, indices));
                    } catch (IOException ignored) {
                    }
                }
            }
        }
    }

    public void cleanupDespawn() {
        try {
            wireClient.close();
        } catch (IOException ignored) {
        }
        server.getPlayerList().remove(this);
    }

    public void forwardChatToBrain(ServerPlayer sender, String text) {
        if (!wireClient.isConnected()) return;
        try {
            wireClient.send(new WireMessage.ChatInbound(
                    sender.getName().getString(),
                    text,
                    false,
                    new WireTypes.Vec3d(sender.getX(), sender.getY(), sender.getZ()),
                    sender.serverLevel().dimension().location().toString()));
        } catch (IOException ignored) {
        }
    }

    private static ClickType clickTypeFromInt(int mode) {
        ClickType[] all = ClickType.values();
        return (mode >= 0 && mode < all.length) ? all[mode] : ClickType.PICKUP;
    }

    private static Direction toDirection(WireTypes.BlockFace face) {
        if (face == null) return Direction.UP;
        switch (face) {
            case DOWN: return Direction.DOWN;
            case NORTH: return Direction.NORTH;
            case SOUTH: return Direction.SOUTH;
            case WEST: return Direction.WEST;
            case EAST: return Direction.EAST;
            default: return Direction.UP;
        }
    }

    private static long inferBlockTraits(BlockState st, ServerLevel level, BlockPos pos) {
        if (st.isAir()) {
            return WireTypes.BlockTraits.AIR | WireTypes.BlockTraits.PASSABLE;
        }
        long t = 0L;
        if (!st.getCollisionShape(level, pos).isEmpty()) t |= WireTypes.BlockTraits.SOLID;
        else t |= WireTypes.BlockTraits.PASSABLE;
        if (st.is(Blocks.WATER)) t |= WireTypes.BlockTraits.LIQUID_WATER;
        if (st.is(Blocks.LAVA)) t |= WireTypes.BlockTraits.HAZARD_LAVA;
        if (st.is(Blocks.FIRE) || st.is(Blocks.SOUL_FIRE)) t |= WireTypes.BlockTraits.HAZARD_FIRE;
        if (st.is(Blocks.LADDER) || st.is(Blocks.VINE)) t |= WireTypes.BlockTraits.CLIMBABLE;
        if (st.getBlock() instanceof ChestBlock || level.getBlockEntity(pos) != null) t |= WireTypes.BlockTraits.CONTAINER;
        if (st.getBlock() instanceof CropBlock) t |= WireTypes.BlockTraits.CROP;
        if (st.getDestroySpeed(level, pos) < 0f) t |= WireTypes.BlockTraits.UNBREAKABLE;
        if (st.getBlock() instanceof DoorBlock) t |= WireTypes.BlockTraits.PASSABLE;
        return t;
    }

    private static String inferCategory(String id) {
        if (id.contains("pickaxe") || id.contains("axe") || id.contains("sword") || id.contains("shovel")) return "tools";
        if (id.contains("ingot") || id.contains("diamond") || id.contains("coal") || id.contains("redstone")) return "ores_metals";
        if (id.contains("shulker") || id.contains("chest")) return "containers";
        if (id.contains("beef") || id.contains("bread") || id.contains("apple")) return "food";
        return "blocks";
    }

    // --- BotBodyPlatform implementation ---
    @Override public String getBotId() { return botId; }
    @Override public String getBotName() { return botName; }
    @Override public WireTypes.Vec3d getPosition() { return new WireTypes.Vec3d(getX(), getY(), getZ()); }
    @Override public WireTypes.Vec3d getVelocity() {
        Vec3 v = getDeltaMovement();
        return new WireTypes.Vec3d(v.x, v.y, v.z);
    }
    @Override public float getYaw() { return getYRot(); }
    @Override public float getPitch() { return getXRot(); }
    @Override public int getFoodLevel() { return getFoodData().getFoodLevel(); }
    @Override public int getSelectedHotbarSlot() { return getInventory().selected; }

    @Override
    public void setLookAngles(float yaw, float pitch) {
        setYRot(yaw);
        setYHeadRot(yaw);
        setXRot(Math.max(-90f, Math.min(90f, pitch)));
    }

    @Override
    public void moveInput(float forward, float strafe, boolean jump, boolean sprint, boolean sneak) {
        double rad = Math.toRadians(getYRot());
        double fwdX = -Math.sin(rad);
        double fwdZ = Math.cos(rad);
        double rightX = -fwdZ;
        double rightZ = fwdX;
        double speed = sneak ? 0.095 : (sprint ? 0.28 : 0.215);

        double dx = (fwdX * forward + rightX * strafe) * speed;
        double dz = (fwdZ * forward + rightZ * strafe) * speed;

        // Auto-jump a 1-block obstacle straight ahead if walking forward & blocked
        boolean triggerJump = jump;
        if (forward > 0.2f && onGround() && jumpCooldownTicks == 0) {
            BlockPos aheadFeet = BlockPos.containing(getX() + fwdX * 0.75, getY() + 0.1, getZ() + fwdZ * 0.75);
            BlockPos aheadHead = aheadFeet.above();
            BlockPos aheadAbove = aheadHead.above();
            ServerLevel lvl = serverLevel();
            if (!lvl.getBlockState(aheadFeet).getCollisionShape(lvl, aheadFeet).isEmpty()
                    && lvl.getBlockState(aheadHead).getCollisionShape(lvl, aheadHead).isEmpty()
                    && lvl.getBlockState(aheadAbove).getCollisionShape(lvl, aheadAbove).isEmpty()) {
                triggerJump = true;
            }
        }

        if (isInWater()) {
            velY = triggerJump ? 0.14 : Math.max(-0.04, velY * 0.8 + 0.015);
        } else if (onGround()) {
            if (triggerJump && jumpCooldownTicks == 0) {
                velY = 0.42;
                jumpCooldownTicks = 6;
            } else {
                velY = -0.04;
            }
        } else {
            velY = (velY - 0.08) * 0.98;
            if (velY < -3.0) velY = -3.0;
        }

        double prevX = getX();
        double prevZ = getZ();
        setSprinting(sprint && forward > 0.2f && !sneak);
        setShiftKeyDown(sneak);
        setDeltaMovement(dx, velY, dz);
        hasImpulse = true;
        move(MoverType.SELF, new Vec3(dx, velY, dz));

        if (onGround() && velY < 0.0) {
            velY = 0.0;
        } else if (verticalCollision && velY > 0.0) {
            velY = 0.0;
        }

        // If still blocked horizontally while on ground, perform an extra hop check on next tick
        double actualHoriz = Math.hypot(getX() - prevX, getZ() - prevZ);
        if (horizontalCollision && actualHoriz < 0.03 && onGround() && jumpCooldownTicks == 0 && (Math.abs(forward) > 0.2f || Math.abs(strafe) > 0.2f)) {
            velY = 0.42;
            jumpCooldownTicks = 8;
        }

        serverLevel().getChunkSource().move(this);
    }

    @Override
    public void selectHotbarSlot(int slot) {
        getInventory().selected = Math.max(0, Math.min(8, slot));
    }

    @Override
    public boolean digBlock(WireTypes.BlockPos pos, WireTypes.BlockFace face) {
        BlockPos bp = new BlockPos(pos.x, pos.y, pos.z);
        if (distanceToSqr(bp.getX() + 0.5, bp.getY() + 0.5, bp.getZ() + 0.5) > 25.0) {
            return false;
        }
        lookAtPoint(bp.getX() + 0.5, bp.getY() + 0.5, bp.getZ() + 0.5);
        swing(InteractionHand.MAIN_HAND, true);
        boolean ok = gameMode.destroyBlock(bp);
        if (ok) {
            sendInventorySnapshot();
        }
        return ok;
    }

    @Override
    public boolean placeBlock(WireTypes.BlockPos pos, WireTypes.BlockFace face, String expectedState) {
        if (expectedState != null) {
            ResourceLocation rl = ResourceLocation.tryParse(expectedState);
            if (rl != null) {
                Item wanted = BuiltInRegistries.ITEM.get(rl);
                for (int i = 0; i < 9; i++) {
                    if (getInventory().getItem(i).is(wanted)) {
                        getInventory().selected = i;
                        break;
                    }
                }
            }
        }
        return interactFace(pos, face);
    }

    @Override
    public boolean interactFace(WireTypes.BlockPos pos, WireTypes.BlockFace face) {
        BlockPos bp = new BlockPos(pos.x, pos.y, pos.z);
        lookAtPoint(bp.getX() + 0.5, bp.getY() + 0.5, bp.getZ() + 0.5);
        swing(InteractionHand.MAIN_HAND, true);
        Direction dir = toDirection(face);
        BlockHitResult hit = new BlockHitResult(Vec3.atCenterOf(bp), dir, bp, false);
        InteractionResult r = gameMode.useItemOn(this, serverLevel(), getMainHandItem(), InteractionHand.MAIN_HAND, hit);
        return r.consumesAction();
    }

    @Override
    public void sendChat(String message) {
        server.getPlayerList().broadcastSystemMessage(
                Component.literal(VersionAdapter.formatBotChatLine(message)), false);
    }

    @Override
    public boolean isFallFlying() {
        return super.isFallFlying();
    }

    @Override
    public boolean startElytraFlight(boolean boostWithRocket) {
        ItemStack chest = getItemBySlot(EquipmentSlot.CHEST);
        if (!chest.is(Items.ELYTRA)) {
            int foundSlot = -1;
            for (int i = 0; i < 36; i++) {
                if (getInventory().getItem(i).is(Items.ELYTRA)) {
                    foundSlot = i;
                    break;
                }
            }
            if (foundSlot < 0) {
                return false;
            }
            ItemStack elytra = getInventory().getItem(foundSlot).copy();
            if (!chest.isEmpty()) {
                stashedChestArmor = chest.copy();
            }
            getInventory().setItem(foundSlot, ItemStack.EMPTY);
            setItemSlot(EquipmentSlot.CHEST, elytra);
        }
        if (onGround()) {
            setPos(getX(), getY() + 0.65, getZ());
            velY = 0.52;
            setDeltaMovement(getDeltaMovement().x, 0.52, getDeltaMovement().z);
            setOnGround(false);
        }
        startFallFlying();
        if (boostWithRocket && consumeOneRocketIfPresent()) {
            rocketBoostTicks = 18;
            rocketCooldownTicks = 20;
        }
        sendInventorySnapshot();
        broadcastEntityTransform();
        return true;
    }

    @Override
    public void elytraSteer(float yaw, float pitch, boolean boostRocket) {
        setLookAngles(yaw, pitch);
        if (!super.isFallFlying() && !onGround() && getItemBySlot(EquipmentSlot.CHEST).is(Items.ELYTRA)) {
            startFallFlying();
        }
        if (boostRocket && rocketCooldownTicks <= 0 && consumeOneRocketIfPresent()) {
            rocketBoostTicks = 16;
            rocketCooldownTicks = 20;
        }
        double yawRad = Math.toRadians(yaw);
        double pitchRad = Math.toRadians(pitch);
        double cosP = Math.cos(pitchRad);
        double lx = -Math.sin(yawRad) * cosP;
        double ly = -Math.sin(pitchRad);
        double lz = Math.cos(yawRad) * cosP;
        double speed = (rocketBoostTicks > 0) ? 1.15 : 0.72;
        Vec3 cur = getDeltaMovement();
        double nx = cur.x * 0.35 + lx * speed * 0.65;
        double ny = (rocketBoostTicks > 0)
                ? (cur.y * 0.3 + ly * speed * 0.7 + 0.05)
                : Math.max(-0.65, cur.y * 0.5 + ly * 0.45 - 0.03);
        double nz = cur.z * 0.35 + lz * speed * 0.65;
        velY = ny;
        setDeltaMovement(nx, ny, nz);
        hasImpulse = true;
        move(MoverType.SELF, new Vec3(nx, ny, nz));
        serverLevel().getChunkSource().move(this);
        if (onGround()) {
            stopFallFlying();
            restoreChestArmorAfterFlight();
        }
    }

    @Override
    public void reportNavigationStall(WireTypes.BlockPos stuckAt, WireTypes.BlockPos target, String reason) {
        long now = System.currentTimeMillis();
        if (now - lastStallReportMs < 2500L) {
            return;
        }
        lastStallReportMs = now;
        Map<String, Object> map = new LinkedHashMap<>();
        map.put("stuck_x", stuckAt.x);
        map.put("stuck_y", stuckAt.y);
        map.put("stuck_z", stuckAt.z);
        map.put("target_x", target.x);
        map.put("target_y", target.y);
        map.put("target_z", target.z);
        map.put("reason", reason);
        map.put("dimension", serverLevel().dimension().location().toString());
        sendUniversalState(0L, "nav_feedback", map);
    }

    private boolean consumeOneRocketIfPresent() {
        for (int i = 0; i < 36; i++) {
            ItemStack st = getInventory().getItem(i);
            if (!st.isEmpty() && st.is(Items.FIREWORK_ROCKET)) {
                st.shrink(1);
                if (st.isEmpty()) {
                    getInventory().setItem(i, ItemStack.EMPTY);
                }
                return true;
            }
        }
        return false;
    }

    private void restoreChestArmorAfterFlight() {
        if (stashedChestArmor.isEmpty()) {
            return;
        }
        ItemStack chest = getItemBySlot(EquipmentSlot.CHEST);
        if (chest.is(Items.ELYTRA)) {
            int free = getInventory().getFreeSlot();
            if (free >= 0) {
                getInventory().setItem(free, chest.copy());
            }
            setItemSlot(EquipmentSlot.CHEST, stashedChestArmor.copy());
            stashedChestArmor = ItemStack.EMPTY;
            sendInventorySnapshot();
        }
    }
}
