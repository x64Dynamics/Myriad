package dev.myriad.loader.fabric.live;

import com.mojang.authlib.GameProfile;
import dev.myriad.shared.motor.WaypointFollower;
import dev.myriad.shared.spi.MyriadPlatforms;
import dev.myriad.shared.wire.BrainSocketClient;
import dev.myriad.shared.wire.MiniJson;
import dev.myriad.shared.wire.WireMessage;
import dev.myriad.shared.wire.WireTypes;
import io.netty.channel.embedded.EmbeddedChannel;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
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
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.ClickType;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.ChestBlock;
import net.minecraft.world.level.block.CropBlock;
import net.minecraft.world.level.block.DoorBlock;
import net.minecraft.world.level.block.state.BlockState;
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
 * physics movement, container interaction, and direct BrainSocketClient wire control.
 */
public final class MyriadFakeServerPlayer extends ServerPlayer implements MyriadPlatforms.BotBodyPlatform {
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

    private float manualForward = 0f;
    private float manualStrafe = 0f;
    private boolean manualJump = false;
    private boolean manualSprint = false;
    private boolean manualSneak = false;
    private long manualUntilMs = 0L;
    private volatile boolean pendingDespawn = false;

    private MyriadFakeServerPlayer(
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

    public static MyriadFakeServerPlayer spawn(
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
        MyriadFakeServerPlayer bot = new MyriadFakeServerPlayer(
                server, level, profile, botId, botName, rolePreset, brainHost, brainPort);

        server.getPlayerList().placeNewPlayer(conn, bot, CommonListenerCookie.createInitial(profile, false));
        bot.teleportTo(level, x, y, z, yaw, pitch);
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
            } else {
                bot.setItemSlot(EquipmentSlot.HEAD, new ItemStack(Items.IRON_HELMET));
                bot.setItemSlot(EquipmentSlot.CHEST, new ItemStack(Items.IRON_CHESTPLATE));
                bot.getInventory().setItem(0, new ItemStack(Items.IRON_PICKAXE));
                bot.getInventory().setItem(1, new ItemStack(Items.IRON_AXE));
                bot.getInventory().setItem(2, new ItemStack(Items.CHEST, 4));
                bot.getInventory().setItem(3, new ItemStack(Items.OAK_PLANKS, 64));
                bot.getInventory().setItem(4, new ItemStack(Items.COOKED_BEEF, 32));
                bot.setItemSlot(EquipmentSlot.OFFHAND, new ItemStack(Items.TORCH, 16));
            }
        }

        bot.connectToBrain();
        bot.streamNearbyChunks(1);
        bot.sendInventorySnapshot();
        bot.sendUniversalState(0L, "session", bot.buildSessionMap());
        bot.sendTelemetry();
        return bot;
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
            MyriadFabric1211Mod.LOGGER.warn("FakePlayer {} could not connect to Brain: {}", botName, e.getMessage());
        }
    }

    public boolean tickBot() {
        if (pendingDespawn) {
            return false;
        }
        tickCounter++;
        super.doTick();

        // Pick up nearby item drops naturally
        List<ItemEntity> drops = serverLevel().getEntitiesOfClass(ItemEntity.class, getBoundingBox().inflate(1.8));
        for (ItemEntity itemEnt : drops) {
            if (!itemEnt.isRemoved() && !itemEnt.hasPickUpDelay()) {
                itemEnt.playerTouch(this);
            }
        }

        drainBrainMessages();

        // Execute manual controls OR path follower
        long now = System.currentTimeMillis();
        if (manualUntilMs > now) {
            setSprinting(manualSprint);
            setShiftKeyDown(manualSneak);
            moveInput(manualForward, manualStrafe, manualJump, manualSprint, manualSneak);
        } else if (follower.remainingWaypoints() > 0) {
            follower.tick(this, policy);
        } else if (!onGround() && !isInWater()) {
            // Apply simple gravity settle when standing
            move(MoverType.SELF, new Vec3(0.0, -0.15, 0.0));
        }

        int cx = Math.floorDiv((int) Math.floor(getX()), 16);
        int cz = Math.floorDiv((int) Math.floor(getZ()), 16);
        if (cx != lastChunkX || cz != lastChunkZ) {
            lastChunkX = cx;
            lastChunkZ = cz;
            streamNearbyChunks(1);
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
                        Component.literal("§b<" + botName + ">§r " + text.replaceFirst("^\\[[^]]+\\]\\s*", "")), false);
            } else if (msg instanceof WireMessage.SetWaypointPath) {
                List<WireTypes.WaypointNode> nodes = ((WireMessage.SetWaypointPath) msg).nodes;
                follower.setPath(nodes);
                activeTask = "Navigating (" + nodes.size() + " nodes)";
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
                String id = BuiltInRegistries.ITEM.getKey(stack.getItem()).toString();
                playerSlots.add(new WireTypes.ItemStackWire(
                        (short) i,
                        id,
                        stack.getCount(),
                        stack.getMaxStackSize(),
                        stack.getDamageValue(),
                        stack.getMaxDamage(),
                        inferCategory(id),
                        Collections.emptyList(),
                        Collections.emptyList()));
            }
        }
        List<WireTypes.ItemStackWire> cSlots = new ArrayList<>();
        if (containerMenu != inventoryMenu) {
            int limit = Math.max(0, containerMenu.slots.size() - 36);
            for (int i = 0; i < limit; i++) {
                ItemStack stack = containerMenu.slots.get(i).getItem();
                if (!stack.isEmpty()) {
                    String id = BuiltInRegistries.ITEM.getKey(stack.getItem()).toString();
                    cSlots.add(new WireTypes.ItemStackWire(
                            (short) i, id, stack.getCount(), stack.getMaxStackSize(),
                            stack.getDamageValue(), stack.getMaxDamage(), inferCategory(id),
                            Collections.emptyList(), Collections.emptyList()));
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

        for (int dcx = -radiusChunks; dcx <= radiusChunks; dcx++) {
            for (int dcz = -radiusChunks; dcz <= radiusChunks; dcz++) {
                for (int cy = Math.max(-4, baseCy - 1); cy <= baseCy + 1; cy++) {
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
        double speed = sneak ? 0.11 : (sprint ? 0.28 : 0.21);

        double dx = (fwdX * forward + rightX * strafe) * speed;
        double dz = (fwdZ * forward + rightZ * strafe) * speed;
        double dy = (jump && onGround()) ? 0.42 : (!onGround() && !isInWater() ? -0.14 : 0.0);

        move(MoverType.SELF, new Vec3(dx, dy, dz));
        serverLevel().getChunkSource().move(this);
    }

    @Override
    public void selectHotbarSlot(int slot) {
        getInventory().selected = Math.max(0, Math.min(8, slot));
    }

    @Override
    public boolean digBlock(WireTypes.BlockPos pos, WireTypes.BlockFace face) {
        return gameMode.destroyBlock(new BlockPos(pos.x, pos.y, pos.z));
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
        Direction dir = toDirection(face);
        BlockHitResult hit = new BlockHitResult(Vec3.atCenterOf(bp), dir, bp, false);
        InteractionResult r = gameMode.useItemOn(this, serverLevel(), getMainHandItem(), InteractionHand.MAIN_HAND, hit);
        return r.consumesAction();
    }

    @Override
    public void sendChat(String message) {
        server.getPlayerList().broadcastSystemMessage(Component.literal("<" + botName + "> " + message), false);
    }
}
