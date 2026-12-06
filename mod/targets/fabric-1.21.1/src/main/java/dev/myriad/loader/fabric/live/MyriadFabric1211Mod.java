package dev.myriad.loader.fabric.live;

import com.mojang.brigadier.arguments.StringArgumentType;
import dev.myriad.shared.motor.HumanKinematics;
import dev.myriad.shared.motor.WaypointFollower;
import dev.myriad.shared.qol.ChestSortPlanner;
import dev.myriad.shared.spi.MyriadPlatforms;
import dev.myriad.shared.wire.BrainSocketClient;
import dev.myriad.shared.wire.WireMessage;
import dev.myriad.shared.wire.WireTypes;
import net.fabricmc.api.ModInitializer;
import net.fabricmc.fabric.api.command.v2.CommandRegistrationCallback;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerLifecycleEvents;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerTickEvents;
import net.fabricmc.fabric.api.message.v1.ServerMessageEvents;
import net.minecraft.commands.Commands;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.decoration.ArmorStand;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.ChestBlockEntity;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;

public final class MyriadFabric1211Mod implements ModInitializer {
    public static final Logger LOGGER = LoggerFactory.getLogger("myriad");

    private BrainSocketClient kyroClient;
    private BrainSocketClient kingoClient;
    private BrainSocketClient hudClient;

    private boolean arenaInitialized = false;
    private BlockPos baseChestPos = null;
    private ArmorStand kyroEntity = null;
    private ArmorStand kingoEntity = null;
    private final WaypointFollower kingoFollower = new WaypointFollower();
    private WireTypes.KinematicsPolicy activePolicy = WireTypes.KinematicsPolicy.defaults();
    private boolean kingoMissionActive = false;
    private boolean kingoReturningToChest = false;
    private long tickCounter = 0L;

    @Override
    public void onInitialize() {
        ServerLifecycleEvents.SERVER_STARTED.register(this::onServerStarted);
        ServerLifecycleEvents.SERVER_STOPPING.register(this::onServerStopping);
        ServerTickEvents.END_SERVER_TICK.register(this::onServerTick);

        CommandRegistrationCallback.EVENT.register((dispatcher, registryAccess, environment) ->
                dispatcher.register(Commands.literal("myriad")
                        .then(Commands.argument("prompt", StringArgumentType.greedyString())
                                .executes(ctx -> {
                                    ServerPlayer player = ctx.getSource().getPlayer();
                                    String prompt = StringArgumentType.getString(ctx, "prompt");
                                    if (player != null) {
                                        handlePlayerPrompt(ctx.getSource().getServer(), player, prompt);
                                    }
                                    return 1;
                                }))));

        ServerMessageEvents.CHAT_MESSAGE.register((message, sender, params) ->
                handlePlayerPrompt(sender.server, sender, message.decoratedContent().getString()));
    }

    private void onServerStarted(MinecraftServer server) {
        arenaInitialized = false;
        kingoMissionActive = false;
        kingoReturningToChest = false;
        String host = System.getProperty("myriad.brainHost", "127.0.0.1");
        int port = Integer.getInteger("myriad.brainPort", 9400);
        try {
            hudClient = new BrainSocketClient(host, port);
            hudClient.connect(new WireMessage.Hello(
                    "fabric-hud-1", "HudWatcher", WireTypes.BodyKind.HUMAN_CLIENT,
                    "1.21.1", "fabric", "scout", Collections.singletonList("hud")));

            kyroClient = new BrainSocketClient(host, port);
            kyroClient.connect(new WireMessage.Hello(
                    "fabric-kyro-1", "Kyro", WireTypes.BodyKind.SERVER_FAKE_PLAYER,
                    "1.21.1", "fabric", "miner", Arrays.asList("recipes", "containers", "shulkers")));

            kingoClient = new BrainSocketClient(host, port);
            kingoClient.connect(new WireMessage.Hello(
                    "fabric-kingo-1", "Kingo", WireTypes.BodyKind.SERVER_FAKE_PLAYER,
                    "1.21.1", "fabric", "all_in_one", Arrays.asList("recipes", "containers", "shulkers")));
            LOGGER.info("Myriad connected Kyro, Kingo, and HudWatcher to Brain at {}:{}", host, port);
        } catch (IOException e) {
            LOGGER.warn("Myriad Brain not reachable at {}:{} ({})", host, port, e.getMessage());
        }
    }

    private void onServerStopping(MinecraftServer server) {
        closeQuietly(kyroClient);
        closeQuietly(kingoClient);
        closeQuietly(hudClient);
    }

    private static void closeQuietly(BrainSocketClient c) {
        if (c != null) {
            try {
                c.close();
            } catch (IOException ignored) {
            }
        }
    }

    private void onServerTick(MinecraftServer server) {
        tickCounter++;
        List<ServerPlayer> players = server.getPlayerList().getPlayers();
        if (players.isEmpty()) {
            return;
        }
        ServerPlayer player = players.get(0);
        ServerLevel level = player.serverLevel();

        if (!arenaInitialized) {
            initLiveArena(server, level, player);
            arenaInitialized = true;
        }

        drainBotMessages(server, level, player, kyroClient, "§b§l[Kyro]");
        drainBotMessages(server, level, player, kingoClient, "§a§l[Kingo]");
        if (hudClient != null) {
            while (hudClient.poll() != null) {
                // Keep HUD socket drained
            }
        }

        if (kingoEntity != null && kingoEntity.isAlive()) {
            if (kingoFollower.remainingWaypoints() > 0) {
                kingoFollower.tick(new EntityBotBody(kingoEntity, "fabric-kingo-1", "Kingo"), activePolicy);
            } else if (kingoMissionActive && !kingoReturningToChest) {
                // Sweep nearby dropped items & start returning to Base Storage chest
                sweepDroppedItemsIntoChest(server, level, player);
                kingoReturningToChest = true;
            } else if (kingoReturningToChest && baseChestPos != null) {
                double dx = (baseChestPos.getX() + 1.6) - kingoEntity.getX();
                double dz = (baseChestPos.getZ() + 0.5) - kingoEntity.getZ();
                double dist = Math.sqrt(dx * dx + dz * dz);
                if (dist > 0.45) {
                    float yaw = (float) Math.toDegrees(Math.atan2(-dx, dz));
                    float[] ang = HumanKinematics.stepToward(kingoEntity.getYRot(), kingoEntity.getXRot(), yaw, 10f, activePolicy);
                    double step = Math.min(0.26, dist);
                    double nx = kingoEntity.getX() + (dx / dist) * step;
                    double nz = kingoEntity.getZ() + (dz / dist) * step;
                    kingoEntity.moveTo(nx, baseChestPos.getY(), nz, ang[0], ang[1]);
                    kingoEntity.setYHeadRot(ang[0]);
                } else {
                    kingoReturningToChest = false;
                    kingoMissionActive = false;
                    sortChestInWorld(level, baseChestPos);
                    broadcast(server, "§a§l[Kingo]§r Swept dropped items & sorted Base Storage chest (merged iron stacks + organized by category)!");
                    if (kingoClient != null && kingoClient.isConnected()) {
                        try {
                            kingoClient.send(new WireMessage.ActionAck(1L, true, null));
                        } catch (IOException ignored) {
                        }
                    }
                }
            }
        }

        if (tickCounter % 10 == 0) {
            sendTelemetry(kyroClient, "fabric-kyro-1", kyroEntity, "deep-mining diamonds");
            sendTelemetry(kingoClient, "fabric-kingo-1", kingoEntity, kingoMissionActive ? "Collecting loot" : null);
        }
    }

    private void initLiveArena(MinecraftServer server, ServerLevel level, ServerPlayer player) {
        BlockPos p = player.blockPosition();
        int baseX = p.getX();
        int baseY = p.getY();
        int baseZ = p.getZ();

        // Build crisp stone-brick arena platform in front of player (+Z)
        for (int dx = -6; dx <= 6; dx++) {
            for (int dz = -2; dz <= 12; dz++) {
                level.setBlockAndUpdate(new BlockPos(baseX + dx, baseY - 1, baseZ + dz),
                        ((dx + dz) & 1) == 0 ? Blocks.STONE_BRICKS.defaultBlockState() : Blocks.SMOOTH_STONE.defaultBlockState());
                for (int dy = 0; dy <= 5; dy++) {
                    level.setBlockAndUpdate(new BlockPos(baseX + dx, baseY + dy, baseZ + dz), Blocks.AIR.defaultBlockState());
                }
            }
        }

        // Place Base Storage Chest + nearby Diamond Ore vein for Kyro
        baseChestPos = new BlockPos(baseX, baseY, baseZ + 6);
        level.setBlockAndUpdate(baseChestPos, Blocks.CHEST.defaultBlockState());
        BlockEntity be = level.getBlockEntity(baseChestPos);
        if (be instanceof ChestBlockEntity chest) {
            chest.setItem(0, new ItemStack(Items.IRON_INGOT, 20));
            chest.setItem(2, new ItemStack(Items.OAK_LOG, 12));
            chest.setItem(5, new ItemStack(Items.IRON_INGOT, 44));
            chest.setItem(8, new ItemStack(Items.REDSTONE, 16));
            chest.setItem(11, new ItemStack(Items.DIAMOND, 8));
            chest.setChanged();
        }
        level.setBlockAndUpdate(new BlockPos(baseX - 4, baseY, baseZ + 7), Blocks.DEEPSLATE_DIAMOND_ORE.defaultBlockState());
        level.setBlockAndUpdate(new BlockPos(baseX - 4, baseY + 1, baseZ + 7), Blocks.DEEPSLATE_DIAMOND_ORE.defaultBlockState());

        // Spawn geared visible 3D bot entities Kyro & Kingo
        kyroEntity = spawnGearedBot(
                level,
                baseX - 2.5, baseY, baseZ + 6.5,
                "§b§lKyro §7[Miner]",
                Items.DIAMOND_HELMET, Items.DIAMOND_CHESTPLATE, Items.DIAMOND_LEGGINGS, Items.DIAMOND_BOOTS,
                Items.DIAMOND_PICKAXE, Items.TORCH);

        kingoEntity = spawnGearedBot(
                level,
                baseX + 2.5, baseY, baseZ + 6.0,
                "§a§lKingo §7[All-in-One]",
                Items.PLAYER_HEAD, Items.IRON_CHESTPLATE, Items.IRON_LEGGINGS, Items.IRON_BOOTS,
                Items.IRON_PICKAXE, Items.CYAN_SHULKER_BOX);

        // Stream floor chunk delta around arena to Rust Brain so MyriadNav has live voxel terrain
        sendArenaChunkDelta(kyroClient, baseX, baseY, baseZ);
        sendTelemetry(kyroClient, "fabric-kyro-1", kyroEntity, "deep-mining diamonds");
        sendTelemetry(kingoClient, "fabric-kingo-1", kingoEntity, null);
        broadcast(server, "§6§l[Myriad]§r Connected Kyro [Miner] & Kingo [All-in-One] to Rust Brain! Try /myriad my inventory is full can someone come to me");
    }

    private ArmorStand spawnGearedBot(
            ServerLevel level,
            double x, double y, double z,
            String customName,
            Item head, Item chest, Item legs, Item boots,
            Item mainHand, Item offHand) {
        ArmorStand stand = new ArmorStand(EntityType.ARMOR_STAND, level);
        stand.setPos(x, y, z);
        stand.setYRot(180.0f);
        stand.setYHeadRot(180.0f);
        CompoundTag tag = new CompoundTag();
        stand.saveWithoutId(tag);
        tag.putBoolean("ShowArms", true);
        tag.putBoolean("NoBasePlate", true);
        tag.putBoolean("Invulnerable", true);
        stand.load(tag);
        stand.setCustomName(Component.literal(customName));
        stand.setCustomNameVisible(true);
        stand.setItemSlot(EquipmentSlot.HEAD, new ItemStack(head));
        stand.setItemSlot(EquipmentSlot.CHEST, new ItemStack(chest));
        stand.setItemSlot(EquipmentSlot.LEGS, new ItemStack(legs));
        stand.setItemSlot(EquipmentSlot.FEET, new ItemStack(boots));
        stand.setItemSlot(EquipmentSlot.MAINHAND, new ItemStack(mainHand));
        stand.setItemSlot(EquipmentSlot.OFFHAND, new ItemStack(offHand));
        level.addFreshEntity(stand);
        return stand;
    }

    private void handlePlayerPrompt(MinecraftServer server, ServerPlayer player, String prompt) {
        broadcast(server, "§e<" + player.getName().getString() + ">§r " + prompt);
        if (prompt.toLowerCase().contains("sort") && baseChestPos != null) {
            sortChestInWorld(player.serverLevel(), baseChestPos);
        }
        if (kingoClient != null && kingoClient.isConnected()) {
            try {
                kingoClient.send(new WireMessage.ChatInbound(
                        player.getName().getString(),
                        prompt,
                        false,
                        new WireTypes.Vec3d(player.getX(), player.getY(), player.getZ()),
                        "minecraft:overworld"));
            } catch (IOException ignored) {
            }
        }
    }

    private void drainBotMessages(
            MinecraftServer server,
            ServerLevel level,
            ServerPlayer player,
            BrainSocketClient client,
            String prefix) {
        if (client == null) return;
        WireMessage.Msg msg;
        while ((msg = client.poll()) != null) {
            if (msg instanceof WireMessage.Welcome) {
                activePolicy = ((WireMessage.Welcome) msg).kinematics;
            } else if (msg instanceof WireMessage.SendChatOut) {
                String text = ((WireMessage.SendChatOut) msg).message;
                broadcast(server, prefix + "§r " + text.replaceFirst("^\\[[^]]+\\]\\s*", ""));
            } else if (msg instanceof WireMessage.SetWaypointPath && client == kingoClient) {
                List<WireTypes.WaypointNode> nodes = ((WireMessage.SetWaypointPath) msg).nodes;
                if (nodes.size() <= 1 && player != null) {
                    // Fallback direct 3-step path across arena if Brain chunk cache hasn't covered player offset
                    nodes = Arrays.asList(
                            new WireTypes.WaypointNode(
                                    new WireTypes.BlockPos((int) Math.floor(player.getX()), (int) Math.floor(player.getY()), (int) Math.floor(player.getZ()) + 2),
                                    0, 180f, 0f, null));
                }
                kingoFollower.setPath(nodes);
                kingoMissionActive = true;
                kingoReturningToChest = false;
            }
        }
    }

    private void sweepDroppedItemsIntoChest(MinecraftServer server, ServerLevel level, ServerPlayer player) {
        if (baseChestPos == null) return;
        BlockEntity be = level.getBlockEntity(baseChestPos);
        if (!(be instanceof ChestBlockEntity chest)) return;
        List<ItemEntity> drops = level.getEntitiesOfClass(ItemEntity.class, player.getBoundingBox().inflate(8.0));
        int collected = 0;
        for (ItemEntity drop : drops) {
            ItemStack st = drop.getItem().copy();
            collected += st.getCount();
            for (int i = 0; i < chest.getContainerSize(); i++) {
                if (chest.getItem(i).isEmpty()) {
                    chest.setItem(i, st);
                    break;
                }
            }
            drop.discard();
        }
        chest.setChanged();
        if (collected > 0) {
            broadcast(server, "§a§l[Kingo]§r Picked up " + collected + " dropped item(s) — returning to Base Storage!");
        }
    }

    private void sortChestInWorld(ServerLevel level, BlockPos pos) {
        BlockEntity be = level.getBlockEntity(pos);
        if (!(be instanceof ChestBlockEntity chest)) return;
        List<WireTypes.ItemStackWire> raw = new ArrayList<>();
        for (int i = 0; i < chest.getContainerSize(); i++) {
            ItemStack st = chest.getItem(i);
            if (!st.isEmpty()) {
                ResourceLocation id = BuiltInRegistries.ITEM.getKey(st.getItem());
                raw.add(new WireTypes.ItemStackWire(
                        (short) i, id.toString(), st.getCount(), st.getMaxStackSize(),
                        st.getDamageValue(), st.getMaxDamage(),
                        ChestSortPlanner.inferCategory(id.toString()), null, null));
            }
        }
        List<WireTypes.ItemStackWire> sorted = ChestSortPlanner.mergeAndSort(raw, ChestSortPlanner.SortMode.BY_CATEGORY);
        for (int i = 0; i < chest.getContainerSize(); i++) {
            chest.setItem(i, ItemStack.EMPTY);
        }
        for (WireTypes.ItemStackWire w : sorted) {
            if (w.slot >= 0 && w.slot < chest.getContainerSize()) {
                ResourceLocation rl = ResourceLocation.tryParse(w.itemId);
                if (rl != null) {
                    Item item = BuiltInRegistries.ITEM.get(rl);
                    chest.setItem(w.slot, new ItemStack(item, w.count));
                }
            }
        }
        chest.setChanged();
    }

    private void sendArenaChunkDelta(BrainSocketClient client, int bx, int by, int bz) {
        if (client == null || !client.isConnected()) return;
        int cx = Math.floorDiv(bx, 16);
        int cy = Math.floorDiv(by - 1, 16);
        int cz = Math.floorDiv(bz, 16);
        int[] indices = new int[4096];
        int ly = Math.floorMod(by - 1, 16);
        for (int lz = 0; lz < 16; lz++) {
            for (int lx = 0; lx < 16; lx++) {
                indices[(ly << 8) | (lz << 4) | lx] = 1;
            }
        }
        List<WireTypes.PaletteEntry> pal = Arrays.asList(
                new WireTypes.PaletteEntry("minecraft:air", WireTypes.BlockTraits.AIR | WireTypes.BlockTraits.PASSABLE, 0),
                new WireTypes.PaletteEntry("minecraft:stone_bricks", WireTypes.BlockTraits.SOLID, 1500));
        try {
            client.send(new WireMessage.ChunkSectionDelta("minecraft:overworld", cx, cy, cz, pal, indices));
        } catch (IOException ignored) {
        }
    }

    private void sendTelemetry(BrainSocketClient client, String botId, ArmorStand entity, String task) {
        if (client == null || !client.isConnected() || entity == null) return;
        try {
            client.send(new WireMessage.BotTelemetry(
                    botId,
                    "minecraft:overworld",
                    new WireTypes.Vec3d(entity.getX(), entity.getY(), entity.getZ()),
                    new WireTypes.Vec3d(0, 0, 0),
                    entity.getYRot(),
                    entity.getXRot(),
                    20f, 20, 0, task));
        } catch (IOException ignored) {
        }
    }

    private static void broadcast(MinecraftServer server, String msg) {
        server.getPlayerList().broadcastSystemMessage(Component.literal(msg), false);
    }

    private static final class EntityBotBody implements MyriadPlatforms.BotBodyPlatform {
        private final ArmorStand entity;
        private final String botId;
        private final String botName;

        EntityBotBody(ArmorStand entity, String botId, String botName) {
            this.entity = entity;
            this.botId = botId;
            this.botName = botName;
        }

        @Override public String getBotId() { return botId; }
        @Override public String getBotName() { return botName; }
        @Override public WireTypes.Vec3d getPosition() { return new WireTypes.Vec3d(entity.getX(), entity.getY(), entity.getZ()); }
        @Override public WireTypes.Vec3d getVelocity() { return new WireTypes.Vec3d(0, 0, 0); }
        @Override public float getYaw() { return entity.getYRot(); }
        @Override public float getPitch() { return entity.getXRot(); }
        @Override public float getHealth() { return 20f; }
        @Override public int getFoodLevel() { return 20; }
        @Override public int getSelectedHotbarSlot() { return 0; }
        @Override public void setLookAngles(float yaw, float pitch) {
            entity.setYRot(yaw);
            entity.setXRot(pitch);
            entity.setYHeadRot(yaw);
        }
        @Override public void moveInput(float forward, float strafe, boolean jump, boolean sprint, boolean sneak) {
            if (Math.abs(forward) > 0.05f) {
                double rad = Math.toRadians(entity.getYRot());
                double speed = sprint ? 0.28 : 0.22;
                double nx = entity.getX() - Math.sin(rad) * speed * forward;
                double nz = entity.getZ() + Math.cos(rad) * speed * forward;
                entity.moveTo(nx, entity.getY(), nz, entity.getYRot(), entity.getXRot());
            }
        }
        @Override public void selectHotbarSlot(int slot) {}
        @Override public boolean digBlock(WireTypes.BlockPos pos, WireTypes.BlockFace face) { return true; }
        @Override public boolean placeBlock(WireTypes.BlockPos pos, WireTypes.BlockFace face, String expectedState) { return true; }
        @Override public boolean interactFace(WireTypes.BlockPos pos, WireTypes.BlockFace face) { return true; }
        @Override public void sendChat(String message) {}
    }
}
