package dev.myriad;

import com.mojang.brigadier.arguments.StringArgumentType;
import dev.myriad.wire.BrainSocketClient;
import dev.myriad.wire.MiniJson;
import dev.myriad.wire.WireMessage;
import dev.myriad.wire.WireTypes;
import dev.myriad.spi.Platforms;
import net.fabricmc.fabric.api.command.v2.CommandRegistrationCallback;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerLifecycleEvents;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerTickEvents;
import net.fabricmc.fabric.api.event.player.PlayerBlockBreakEvents;
import net.fabricmc.fabric.api.event.player.UseBlockCallback;
import net.fabricmc.fabric.api.message.v1.ServerMessageEvents;
import net.minecraft.commands.Commands;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.chat.Component;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.crafting.Ingredient;
import net.minecraft.world.item.crafting.Recipe;
import net.minecraft.world.item.crafting.RecipeHolder;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Pure Fabric 1.21.1 server-side entrypoint for Project Myriad.
 * Manages real ServerPlayer-backed FakePlayers (zero hardcoded entities or arenas),
 * relays natural-language chat & recipe registries to the Rust Brain, streams player
 * observation events, and exposes dynamic /myriad spawn|despawn|list|<prompt> commands.
 */
public final class VersionAdapter implements Platforms.VersionBridge {
    public static final Logger LOGGER = LoggerFactory.getLogger("myriad");

    private static final Map<String, FakeServerPlayer> ACTIVE_BOTS = new ConcurrentHashMap<>();
    private static volatile MinecraftServer activeServer = null;
    private static BrainSocketClient coordinatorSocket = null;
    private static boolean recipesUploaded = false;
    private final Map<String, net.minecraft.core.BlockPos> lastPlayerTrailPos = new ConcurrentHashMap<>();

    @Override
    public String getMinecraftVersion() {
        return "1.21.1";
    }

    @Override
    public void onInitialize(String loader) {
        ServerLifecycleEvents.SERVER_STARTED.register(this::onServerStarted);
        ServerLifecycleEvents.SERVER_STOPPING.register(this::onServerStopping);
        ServerTickEvents.END_SERVER_TICK.register(this::onServerTick);

        CommandRegistrationCallback.EVENT.register((dispatcher, registryAccess, environment) ->
                dispatcher.register(Commands.literal("myriad")
                        .then(Commands.literal("spawn")
                                .then(Commands.argument("name", StringArgumentType.word())
                                        .executes(ctx -> executeSpawn(
                                                ctx.getSource().getServer(),
                                                ctx.getSource().getPlayer(),
                                                StringArgumentType.getString(ctx, "name"),
                                                "all_in_one"))
                                        .then(Commands.argument("role", StringArgumentType.word())
                                                .executes(ctx -> executeSpawn(
                                                        ctx.getSource().getServer(),
                                                        ctx.getSource().getPlayer(),
                                                        StringArgumentType.getString(ctx, "name"),
                                                        StringArgumentType.getString(ctx, "role"))))))
                        .then(Commands.literal("despawn")
                                .then(Commands.argument("name", StringArgumentType.word())
                                        .executes(ctx -> {
                                            String name = StringArgumentType.getString(ctx, "name");
                                            boolean ok = despawnFakeBot(name);
                                            broadcast(ctx.getSource().getServer(),
                                                    ok ? "\u00A76[Myriad]\u00A7r Despawned " + name : "\u00A7c[Myriad]\u00A7r Unknown bot: " + name);
                                            return ok ? 1 : 0;
                                        })))
                        .then(Commands.literal("list")
                                .executes(ctx -> {
                                    broadcast(ctx.getSource().getServer(),
                                            "\u00A76[Myriad]\u00A7r Active FakePlayers: " + String.join(", ", ACTIVE_BOTS.keySet()));
                                    return 1;
                                }))
                        .then(Commands.argument("prompt", StringArgumentType.greedyString())
                                .executes(ctx -> {
                                    ServerPlayer player = ctx.getSource().getPlayer();
                                    String prompt = StringArgumentType.getString(ctx, "prompt");
                                    if (player != null) {
                                        handlePlayerPrompt(ctx.getSource().getServer(), player, prompt, true);
                                    }
                                    return 1;
                                }))));

        ServerMessageEvents.CHAT_MESSAGE.register((message, sender, params) -> {
            if (sender instanceof FakeServerPlayer) {
                return;
            }
            handlePlayerPrompt(sender.server, sender, message.decoratedContent().getString(), false);
        });

        PlayerBlockBreakEvents.AFTER.register((world, player, pos, state, blockEntity) -> {
            if (!world.isClientSide() && !(player instanceof FakeServerPlayer)) {
                String blockId = BuiltInRegistries.BLOCK.getKey(state.getBlock()).toString();
                String dim = world.dimension().location().toString();
                sendPlayerObservation(player.getName().getString(), dim, pos.getX(), pos.getY(), pos.getZ(), "break_block", blockId);
            }
        });

        UseBlockCallback.EVENT.register((player, world, hand, hitResult) -> {
            if (!world.isClientSide() && hand == InteractionHand.MAIN_HAND && !(player instanceof FakeServerPlayer)) {
                net.minecraft.core.BlockPos bp = hitResult.getBlockPos();
                String blockId = BuiltInRegistries.BLOCK.getKey(world.getBlockState(bp).getBlock()).toString();
                String dim = world.dimension().location().toString();
                sendPlayerObservation(player.getName().getString(), dim, bp.getX(), bp.getY(), bp.getZ(), "interact_block", blockId);
            }
            return InteractionResult.PASS;
        });
    }

    @Override
    public void onInitializeClient(String loader) {
        try {
            Class.forName("dev.myriad.ClientSession")
                    .getMethod("initializeClient")
                    .invoke(null);
        } catch (Throwable e) {
            LOGGER.error("Failed to initialize Myriad ClientSession", e);
        }
    }

    private static String coordinatorBotId = "fabric-coord";
    private long serverTickCount = 0L;

    private void onServerStarted(MinecraftServer server) {
        activeServer = server;
        ACTIVE_BOTS.clear();
        lastPlayerTrailPos.clear();
        recipesUploaded = false;
        serverTickCount = 0L;

        String defaultCoordId = server.isDedicatedServer() ? "fabric-coord" : "fabric-local-coord";
        coordinatorBotId = System.getProperty("myriad.coordId", defaultCoordId);
        String coordName = server.isDedicatedServer() ? "ServerCoord" : "LocalCoord";

        String host = System.getProperty("myriad.brainHost", "127.0.0.1");
        int port = Integer.getInteger("myriad.brainPort", 9400);
        try {
            coordinatorSocket = new BrainSocketClient(host, port);
            coordinatorSocket.connect(new WireMessage.Hello(
                    coordinatorBotId, coordName, WireTypes.BodyKind.SERVER_PLUGIN,
                    "1.21.1", "fabric", "coordinator", Arrays.asList("recipes", "spawn_fake_player", "players_stream", "chat_relay", "observations")));
            LOGGER.info("Myriad server coordinator ({}) connected to Brain at {}:{}", coordName, host, port);
        } catch (IOException e) {
            LOGGER.warn("Myriad server coordinator could not reach Brain at {}:{} ({})", host, port, e.getMessage());
        }
    }

    private void onServerStopping(MinecraftServer server) {
        despawnAll();
        activeServer = null;
        if (coordinatorSocket != null) {
            try {
                coordinatorSocket.close();
            } catch (IOException ignored) {
            }
            coordinatorSocket = null;
        }
    }

    private void onServerTick(MinecraftServer server) {
        serverTickCount++;
        if (!recipesUploaded && coordinatorSocket != null && coordinatorSocket.isConnected()) {
            recipesUploaded = true;
            uploadModpackKnowledge(server);
        }
        while (coordinatorSocket != null && coordinatorSocket.isConnected()) {
            WireMessage.Msg m = coordinatorSocket.poll();
            if (m == null) break;
            if (m instanceof WireMessage.UniversalCommand) {
                handleCoordinatorCommand(server, (WireMessage.UniversalCommand) m);
            } else if (m instanceof WireMessage.SendChatOut) {
                String text = ((WireMessage.SendChatOut) m).message;
                if (text != null && !text.trim().isEmpty()) {
                    broadcast(server, formatBotChatLine(text));
                }
            }
        }
        if (serverTickCount % 20L == 0L && coordinatorSocket != null && coordinatorSocket.isConnected()) {
            streamLivePlayersState(server);
        }
        Iterator<Map.Entry<String, FakeServerPlayer>> it = ACTIVE_BOTS.entrySet().iterator();
        while (it.hasNext()) {
            Map.Entry<String, FakeServerPlayer> entry = it.next();
            FakeServerPlayer bot = entry.getValue();
            if (!bot.tickBot()) {
                it.remove();
                bot.cleanupDespawn();
            }
        }
    }

    private void sendPlayerObservation(String playerName, String dim, int x, int y, int z, String kind, String detail) {
        if (coordinatorSocket == null || !coordinatorSocket.isConnected()) {
            return;
        }
        Map<String, Object> obs = new LinkedHashMap<>();
        obs.put("player", playerName);
        obs.put("dimension", dim);
        obs.put("x", x);
        obs.put("y", y);
        obs.put("z", z);
        obs.put("kind", kind);
        obs.put("detail", detail);
        try {
            coordinatorSocket.send(new WireMessage.UniversalState(
                    coordinatorBotId, 0L, "player_observation", MiniJson.stringify(obs)));
        } catch (IOException ignored) {
        }
    }

    static String formatBotChatLine(String raw) {
        if (raw.startsWith("[")) {
            int close = raw.indexOf(']');
            if (close > 1) {
                String speaker = raw.substring(1, close);
                String body = raw.substring(close + 1).trim();
                if ("Myriad".equalsIgnoreCase(speaker) || "Safety Gate".equalsIgnoreCase(speaker)) {
                    return "\u00A76[" + speaker + "]\u00A7r " + body;
                }
                return "\u00A7b<" + speaker + ">\u00A7r " + body;
            }
        }
        return "\u00A7b[Myriad]\u00A7r " + raw;
    }

    private void streamLivePlayersState(MinecraftServer server) {
        List<Map<String, Object>> playersList = new ArrayList<>();
        ServerLevel overworld = server.overworld();
        for (ServerPlayer sp : server.getPlayerList().getPlayers()) {
            if (sp instanceof FakeServerPlayer) continue;
            String pname = sp.getName().getString();
            String dim = sp.serverLevel().dimension().location().toString();
            if (sp.onGround()) {
                net.minecraft.core.BlockPos curBp = sp.blockPosition();
                net.minecraft.core.BlockPos prev = lastPlayerTrailPos.get(pname);
                if (prev == null || (Math.abs(curBp.getX() - prev.getX()) + Math.abs(curBp.getZ() - prev.getZ())) >= 2) {
                    lastPlayerTrailPos.put(pname, curBp);
                    String heldId = BuiltInRegistries.ITEM.getKey(sp.getMainHandItem().getItem()).toString();
                    sendPlayerObservation(pname, dim, curBp.getX(), curBp.getY(), curBp.getZ(), "trail", heldId);
                }
            }
            Map<String, Object> pm = new LinkedHashMap<>();
            pm.put("name", pname);
            pm.put("dimension", dim);
            pm.put("x", sp.getX());
            pm.put("y", sp.getY());
            pm.put("z", sp.getZ());
            pm.put("yaw", sp.getYRot());
            pm.put("pitch", sp.getXRot());
            pm.put("health", sp.getHealth());
            pm.put("food", sp.getFoodData().getFoodLevel());
            playersList.add(pm);
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("players", playersList);
        out.put("world_time", overworld.getDayTime());
        out.put("is_day", overworld.isDay());
        out.put("raining", overworld.isRaining());
        try {
            coordinatorSocket.send(new WireMessage.UniversalState(
                    coordinatorBotId, 0L, "players", MiniJson.stringify(out)));
        } catch (IOException ignored) {
        }
    }

    private void handleCoordinatorCommand(MinecraftServer server, WireMessage.UniversalCommand cmd) {
        Map<String, Object> p = MiniJson.parseObject(cmd.payloadJson);
        Map<String, Object> out = new LinkedHashMap<>();
        if ("session.spawn_fake_player".equals(cmd.actionKind)) {
            String name = MiniJson.getString(p, "name", "Kyro");
            String role = MiniJson.getString(p, "role", "all_in_one");
            ServerPlayer requester = null;
            for (ServerPlayer sp : server.getPlayerList().getPlayers()) {
                if (!(sp instanceof FakeServerPlayer)) {
                    requester = sp;
                    break;
                }
            }
            executeSpawn(server, requester, name, role);
            out.put("ok", true);
            out.put("name", name);
            out.put("role", role);
        } else if ("session.despawn_fake_player".equals(cmd.actionKind)) {
            String name = MiniJson.getString(p, "name", "");
            boolean ok = despawnFakeBot(name);
            out.put("ok", ok);
            out.put("name", name);
        } else {
            out.put("ok", false);
            out.put("error", "Unknown coordinator command: " + cmd.actionKind);
        }
        try {
            if (coordinatorSocket != null && coordinatorSocket.isConnected()) {
                coordinatorSocket.send(new WireMessage.UniversalState(
                        coordinatorBotId, cmd.actionId, "action_result", MiniJson.stringify(out)));
            }
        } catch (IOException ignored) {
        }
    }

    private static int executeSpawn(MinecraftServer server, ServerPlayer requester, String name, String role) {
        double x;
        double y;
        double z;
        float yaw;
        ServerLevel level;
        if (requester != null) {
            level = requester.serverLevel();
            double rad = Math.toRadians(requester.getYRot());
            x = requester.getX() - Math.sin(rad) * 3.5;
            y = requester.getY();
            z = requester.getZ() + Math.cos(rad) * 3.5;
            yaw = (requester.getYRot() + 180f) % 360f;
        } else {
            level = server.overworld();
            x = level.getSharedSpawnPos().getX() + 0.5;
            y = level.getSharedSpawnPos().getY();
            z = level.getSharedSpawnPos().getZ() + 0.5;
            yaw = 0f;
        }
        FakeServerPlayer spawned = spawnFakeBot(server, level, name, role, x, y, z, yaw, 0f);
        broadcast(server, "\u00A76[Myriad]\u00A7r Spawned FakePlayer \u00A7b" + spawned.getBotName() + "\u00A7r [" + role + "]");
        return 1;
    }

    public static FakeServerPlayer spawnFakeBot(
            MinecraftServer server,
            ServerLevel level,
            String name,
            String role,
            double x,
            double y,
            double z,
            float yaw,
            float pitch) {
        despawnFakeBot(name);
        String host = System.getProperty("myriad.brainHost", "127.0.0.1");
        int port = Integer.getInteger("myriad.brainPort", 9400);
        FakeServerPlayer bot = FakeServerPlayer.spawn(server, level, name, role, x, y, z, yaw, pitch, host, port);
        ACTIVE_BOTS.put(name, bot);
        return bot;
    }

    public static boolean despawnFakeBot(String name) {
        FakeServerPlayer old = ACTIVE_BOTS.remove(name);
        if (old != null) {
            old.cleanupDespawn();
            return true;
        }
        return false;
    }

    public static void despawnAll() {
        for (FakeServerPlayer bot : ACTIVE_BOTS.values()) {
            bot.cleanupDespawn();
        }
        ACTIVE_BOTS.clear();
    }

    public static List<String> listBotNames() {
        return new ArrayList<>(ACTIVE_BOTS.keySet());
    }

    public static MinecraftServer getActiveServer() {
        return activeServer;
    }

    private void handlePlayerPrompt(MinecraftServer server, ServerPlayer player, String prompt, boolean echoToChat) {
        if (echoToChat) {
            broadcast(server, "\u00A7e<" + player.getName().getString() + ">\u00A7r " + prompt);
        }
        if (coordinatorSocket != null && coordinatorSocket.isConnected()) {
            try {
                coordinatorSocket.send(new WireMessage.ChatInbound(
                        player.getName().getString(),
                        prompt,
                        false,
                        new WireTypes.Vec3d(player.getX(), player.getY(), player.getZ()),
                        player.serverLevel().dimension().location().toString()));
                return;
            } catch (IOException ignored) {
            }
        }
        for (FakeServerPlayer bot : ACTIVE_BOTS.values()) {
            bot.forwardChatToBrain(player, prompt);
            return;
        }
    }

    private void uploadModpackKnowledge(MinecraftServer server) {
        if (coordinatorSocket == null || !coordinatorSocket.isConnected()) {
            return;
        }
        List<Map.Entry<String, String>> catalog = ModpackBridge.collectItemCatalog(5000);
        for (int i = 0; i < catalog.size(); i += 500) {
            final List<Map.Entry<String, String>> slice = catalog.subList(i, Math.min(i + 500, catalog.size()));
            try {
                coordinatorSocket.send(new WireMessage.Msg() {
                    @Override
                    public int opcode() {
                        return WireMessage.OP_REGISTRY_CATALOG_BATCH;
                    }

                    @Override
                    public byte[] encodePayload() throws IOException {
                        dev.myriad.wire.WireCodec.Writer w = new dev.myriad.wire.WireCodec.Writer();
                        w.writeVarInt(slice.size());
                        for (Map.Entry<String, String> item : slice) {
                            w.writeString(item.getKey());
                            w.writeString(item.getValue());
                        }
                        return w.toByteArray();
                    }
                });
            } catch (IOException ignored) {
                break;
            }
        }

        List<WireTypes.RecipeEntryWire> allRecipes = ModpackBridge.collectServerRecipes(server, 4000);
        for (int i = 0; i < allRecipes.size(); i += 250) {
            final List<WireTypes.RecipeEntryWire> slice = allRecipes.subList(i, Math.min(i + 250, allRecipes.size()));
            try {
                coordinatorSocket.send(new WireMessage.Msg() {
                    @Override
                    public int opcode() {
                        return WireMessage.OP_RECIPE_BATCH;
                    }

                    @Override
                    public byte[] encodePayload() throws IOException {
                        dev.myriad.wire.WireCodec.Writer w = new dev.myriad.wire.WireCodec.Writer();
                        w.writeVarInt(slice.size());
                        for (WireTypes.RecipeEntryWire r : slice) {
                            r.write(w);
                        }
                        return w.toByteArray();
                    }
                });
            } catch (IOException ignored) {
                break;
            }
        }
        LOGGER.info("Uploaded {} catalog items and {} consolidated server recipes to Brain.",
                catalog.size(), allRecipes.size());
    }

    private static void broadcast(MinecraftServer server, String msg) {
        server.getPlayerList().broadcastSystemMessage(Component.literal(msg), false);
    }
}
