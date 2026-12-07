package com.kyroxova.myriad;

import com.mojang.brigadier.arguments.StringArgumentType;
import com.kyroxova.myriad.agent.SimulatedPlayer;
import com.kyroxova.myriad.spi.Platforms;
import com.kyroxova.myriad.wire.BrainSocketClient;
import com.kyroxova.myriad.wire.MiniJson;
import com.kyroxova.myriad.wire.WireMessage;
import com.kyroxova.myriad.wire.WireTypes;
import net.fabricmc.fabric.api.command.v2.CommandRegistrationCallback;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerLifecycleEvents;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerTickEvents;
import net.fabricmc.fabric.api.event.player.PlayerBlockBreakEvents;
import net.fabricmc.fabric.api.event.player.UseBlockCallback;
import net.fabricmc.fabric.api.message.v1.ServerMessageEvents;
import net.minecraft.commands.Commands;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.chat.Component;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.item.ItemStack;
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
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Fabric 1.21.1 version adapter: streams world registries/block-state mappings,
 * relays human observations, handles /myriad commands, and connects autonomous players.
 */
public final class VersionAdapter implements Platforms.VersionBridge {
    public static final Logger LOGGER = LoggerFactory.getLogger("myriad");

    private static final Map<String, SimulatedPlayer> ACTIVE_SIMULATED = new ConcurrentHashMap<>();
    private static final Set<String> REGISTERED_NETWORK_AGENTS = ConcurrentHashMap.newKeySet();
    private static volatile MinecraftServer activeServer = null;
    private static BrainSocketClient coordinatorSocket = null;
    private static boolean knowledgeUploaded = false;
    private static String coordinatorBotId = "fabric-coord";
    private long serverTickCount = 0L;
    private final Map<String, BlockPos> lastPlayerTrailPos = new ConcurrentHashMap<>();

    @Override
    public String getMinecraftVersion() {
        return "1.21.1";
    }

    @Override
    public void onInitialize(String loader) {
        ServerLifecycleEvents.SERVER_STARTED.register(this::onServerStarted);
        ServerLifecycleEvents.SERVER_STOPPING.register(this::onServerStopping);
        ServerTickEvents.END_SERVER_TICK.register(this::onServerTick);
        registerCommands();
        registerWorldEvents();
    }

    @Override
    public void onInitializeClient(String loader) {
        try {
            Class.forName("com.kyroxova.myriad.client.ClientSession")
                    .getMethod("initializeClient")
                    .invoke(null);
        } catch (Throwable e) {
            LOGGER.error("Failed to initialize Myriad ClientSession", e);
        }
    }

    private void registerCommands() {
        CommandRegistrationCallback.EVENT.register((dispatcher, registryAccess, environment) ->
                dispatcher.register(Commands.literal("myriad")
                        .then(Commands.literal("join")
                                .then(Commands.argument("name", StringArgumentType.word())
                                        .executes(ctx -> executeJoin(ctx.getSource().getServer(), ctx.getSource().getPlayer(),
                                                StringArgumentType.getString(ctx, "name"), "all_in_one"))
                                        .then(Commands.argument("role", StringArgumentType.word())
                                                .executes(ctx -> executeJoin(ctx.getSource().getServer(), ctx.getSource().getPlayer(),
                                                        StringArgumentType.getString(ctx, "name"), StringArgumentType.getString(ctx, "role"))))))
                        .then(Commands.literal("spawn")
                                .then(Commands.argument("name", StringArgumentType.word())
                                        .executes(ctx -> executeJoin(ctx.getSource().getServer(), ctx.getSource().getPlayer(),
                                                StringArgumentType.getString(ctx, "name"), "all_in_one"))
                                        .then(Commands.argument("role", StringArgumentType.word())
                                                .executes(ctx -> executeJoin(ctx.getSource().getServer(), ctx.getSource().getPlayer(),
                                                        StringArgumentType.getString(ctx, "name"), StringArgumentType.getString(ctx, "role"))))))
                        .then(Commands.literal("leave")
                                .then(Commands.argument("name", StringArgumentType.word())
                                        .executes(ctx -> executeLeave(ctx.getSource().getServer(), StringArgumentType.getString(ctx, "name")))))
                        .then(Commands.literal("despawn")
                                .then(Commands.argument("name", StringArgumentType.word())
                                        .executes(ctx -> executeLeave(ctx.getSource().getServer(), StringArgumentType.getString(ctx, "name")))))
                        .then(Commands.literal("list")
                                .executes(ctx -> {
                                    List<String> all = listBotNames();
                                    broadcast(ctx.getSource().getServer(),
                                            "\u00A76[Myriad]\u00A7r Active autonomous players: " + (all.isEmpty() ? "none" : String.join(", ", all)));
                                    return 1;
                                }))
                        .then(Commands.argument("prompt", StringArgumentType.greedyString())
                                .executes(ctx -> {
                                    ServerPlayer player = ctx.getSource().getPlayer();
                                    String prompt = StringArgumentType.getString(ctx, "prompt");
                                    if (player != null) handlePlayerPrompt(ctx.getSource().getServer(), player, prompt, true);
                                    return 1;
                                }))));
    }

    private void registerWorldEvents() {
        ServerMessageEvents.CHAT_MESSAGE.register((message, sender, params) -> {
            if (sender instanceof SimulatedPlayer) return;
            if (REGISTERED_NETWORK_AGENTS.contains(sender.getName().getString().toLowerCase())) return;
            handlePlayerPrompt(sender.server, sender, message.decoratedContent().getString(), false);
        });

        PlayerBlockBreakEvents.AFTER.register((world, player, pos, state, blockEntity) -> {
            if (!world.isClientSide() && !(player instanceof SimulatedPlayer)
                    && !REGISTERED_NETWORK_AGENTS.contains(player.getName().getString().toLowerCase())) {
                String blockId = BuiltInRegistries.BLOCK.getKey(state.getBlock()).toString();
                sendPlayerObservation(player.getName().getString(), world.dimension().location().toString(),
                        pos.getX(), pos.getY(), pos.getZ(), "break_block", blockId);
            }
        });

        UseBlockCallback.EVENT.register((player, world, hand, hitResult) -> {
            if (!world.isClientSide() && hand == InteractionHand.MAIN_HAND && !(player instanceof SimulatedPlayer)
                    && !REGISTERED_NETWORK_AGENTS.contains(player.getName().getString().toLowerCase())) {
                BlockPos bp = hitResult.getBlockPos();
                String blockId = BuiltInRegistries.BLOCK.getKey(world.getBlockState(bp).getBlock()).toString();
                sendPlayerObservation(player.getName().getString(), world.dimension().location().toString(),
                        bp.getX(), bp.getY(), bp.getZ(), "interact_block", blockId);
            }
            return InteractionResult.PASS;
        });
    }

    private void onServerStarted(MinecraftServer server) {
        activeServer = server;
        ACTIVE_SIMULATED.clear();
        REGISTERED_NETWORK_AGENTS.clear();
        lastPlayerTrailPos.clear();
        knowledgeUploaded = false;
        serverTickCount = 0L;

        String defaultCoordId = server.isDedicatedServer() ? "fabric-coord" : "fabric-local-coord";
        coordinatorBotId = System.getProperty("myriad.coordId", defaultCoordId);
        String coordName = server.isDedicatedServer() ? "ServerCoord" : "LocalCoord";
        boolean autoOpenLan = Boolean.parseBoolean(System.getProperty("myriad.autoOpenLan", "true"));
        if (!server.isDedicatedServer() && !server.isPublished() && autoOpenLan) {
            try {
                int lanPort = net.minecraft.util.HttpUtil.getAvailablePort();
                if (server.publishServer(server.getDefaultGameType(), false, lanPort)) {
                    LOGGER.info("Opened Myriad integrated world on LAN port {}", lanPort);
                }
            } catch (Throwable t) {
                LOGGER.warn("Could not auto-open integrated LAN port ({})", t.getMessage());
            }
        }
        String host = System.getProperty("myriad.brainHost", "127.0.0.1");
        int port = Integer.getInteger("myriad.brainPort", 9400);
        try {
            coordinatorSocket = new BrainSocketClient(host, port);
            coordinatorSocket.connect(new WireMessage.Hello(
                    coordinatorBotId, coordName, WireTypes.BodyKind.SERVER_PLUGIN, "1.21.1", "fabric", "coordinator",
                    Arrays.asList("recipes", "block_state_map", "players_stream", "chat_relay", "observations")));
            LOGGER.info("Myriad server coordinator ({}) connected to Brain at {}:{}", coordName, host, port);
            if (server.getPort() > 0) {
                Map<String, Object> readyMap = new LinkedHashMap<>();
                readyMap.put("mc_version", "1.21.1");
                readyMap.put("mc_addr", "127.0.0.1:" + server.getPort());
                readyMap.put("dedicated", server.isDedicatedServer());
                readyMap.put("auto_spawn", Boolean.parseBoolean(System.getProperty("myriad.autoSpawnSquad", "true")));
                coordinatorSocket.send(new WireMessage.UniversalState(
                        coordinatorBotId, 0L, "server_ready", MiniJson.stringify(readyMap)));
            }
        } catch (IOException e) {
            LOGGER.warn("Myriad server coordinator could not reach Brain at {}:{} ({})", host, port, e.getMessage());
        }
    }

    private void onServerStopping(MinecraftServer server) {
        despawnAll();
        activeServer = null;
        if (coordinatorSocket != null) {
            try { coordinatorSocket.close(); } catch (IOException ignored) {}
            coordinatorSocket = null;
        }
    }

    private void onServerTick(MinecraftServer server) {
        serverTickCount++;
        if (!knowledgeUploaded && coordinatorSocket != null && coordinatorSocket.isConnected()) {
            knowledgeUploaded = true;
            uploadModpackKnowledge(server);
        }
        while (coordinatorSocket != null && coordinatorSocket.isConnected()) {
            WireMessage.Msg m = coordinatorSocket.poll();
            if (m == null) break;
            if (m instanceof WireMessage.UniversalCommand) {
                handleCoordinatorCommand(server, (WireMessage.UniversalCommand) m);
            } else if (m instanceof WireMessage.SendChatOut) {
                String text = ((WireMessage.SendChatOut) m).message;
                if (text != null && !text.trim().isEmpty()) broadcast(server, formatBotChatLine(text));
            }
        }
        if (serverTickCount % 20L == 0L && coordinatorSocket != null && coordinatorSocket.isConnected()) {
            streamLivePlayersState(server);
        }
        Iterator<Map.Entry<String, SimulatedPlayer>> it = ACTIVE_SIMULATED.entrySet().iterator();
        while (it.hasNext()) {
            SimulatedPlayer bot = it.next().getValue();
            if (!bot.tickBot()) { it.remove(); bot.cleanupDespawn(); }
        }
    }

    private void sendPlayerObservation(String playerName, String dim, int x, int y, int z, String kind, String detail) {
        if (coordinatorSocket == null || !coordinatorSocket.isConnected()) return;
        Map<String, Object> obs = new LinkedHashMap<>();
        obs.put("player", playerName); obs.put("dimension", dim);
        obs.put("x", x); obs.put("y", y); obs.put("z", z);
        obs.put("kind", kind); obs.put("detail", detail);
        try { coordinatorSocket.send(new WireMessage.UniversalState(coordinatorBotId, 0L, "player_observation", MiniJson.stringify(obs))); }
        catch (IOException ignored) {}
    }

    public static String formatBotChatLine(String raw) {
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
            if (sp instanceof SimulatedPlayer) continue;
            String pname = sp.getName().getString();
            if (REGISTERED_NETWORK_AGENTS.contains(pname.toLowerCase())) continue;
            String dim = sp.serverLevel().dimension().location().toString();
            if (sp.onGround()) {
                BlockPos curBp = sp.blockPosition();
                BlockPos prev = lastPlayerTrailPos.get(pname);
                if (prev == null || (Math.abs(curBp.getX() - prev.getX()) + Math.abs(curBp.getZ() - prev.getZ())) >= 2) {
                    lastPlayerTrailPos.put(pname, curBp);
                    String heldId = BuiltInRegistries.ITEM.getKey(sp.getMainHandItem().getItem()).toString();
                    sendPlayerObservation(pname, dim, curBp.getX(), curBp.getY(), curBp.getZ(), "trail", heldId);
                }
            }
            Map<String, Object> pm = new LinkedHashMap<>();
            pm.put("name", pname); pm.put("dimension", dim);
            pm.put("x", sp.getX()); pm.put("y", sp.getY()); pm.put("z", sp.getZ());
            pm.put("yaw", sp.getYRot()); pm.put("pitch", sp.getXRot());
            pm.put("health", sp.getHealth()); pm.put("food", sp.getFoodData().getFoodLevel());
            playersList.add(pm);
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("players", playersList);
        out.put("world_time", overworld.getDayTime());
        out.put("is_day", overworld.isDay());
        out.put("raining", overworld.isRaining());
        try { coordinatorSocket.send(new WireMessage.UniversalState(coordinatorBotId, 0L, "players", MiniJson.stringify(out))); }
        catch (IOException ignored) {}
    }

    private void handleCoordinatorCommand(MinecraftServer server, WireMessage.UniversalCommand cmd) {
        Map<String, Object> p = MiniJson.parseObject(cmd.payloadJson);
        Map<String, Object> out = new LinkedHashMap<>();
        if ("coordinator.mark_network_agent".equals(cmd.actionKind)) {
            String name = MiniJson.getString(p, "name", "").trim().toLowerCase();
            boolean active = MiniJson.getBoolean(p, "active", true);
            if (!name.isEmpty()) {
                if (active) REGISTERED_NETWORK_AGENTS.add(name);
                else REGISTERED_NETWORK_AGENTS.remove(name);
            }
            out.put("ok", true);
        } else if ("session.spawn_fake_player".equals(cmd.actionKind) || "session.join_player".equals(cmd.actionKind)) {
            String name = MiniJson.getString(p, "name", "Kyro");
            String role = MiniJson.getString(p, "role", "all_in_one");
            ServerPlayer requester = findFirstHuman(server);
            executeJoin(server, requester, name, role);
            out.put("ok", true); out.put("name", name); out.put("role", role);
        } else if ("session.despawn_fake_player".equals(cmd.actionKind) || "session.leave_player".equals(cmd.actionKind)) {
            String name = MiniJson.getString(p, "name", "");
            out.put("ok", removeSimulatedPlayer(name)); out.put("name", name);
        } else {
            out.put("ok", false); out.put("error", "Unknown coordinator command: " + cmd.actionKind);
        }
        try {
            if (coordinatorSocket != null && coordinatorSocket.isConnected()) {
                coordinatorSocket.send(new WireMessage.UniversalState(coordinatorBotId, cmd.actionId, "action_result", MiniJson.stringify(out)));
            }
        } catch (IOException ignored) {}
    }

    private static ServerPlayer findFirstHuman(MinecraftServer server) {
        for (ServerPlayer sp : server.getPlayerList().getPlayers()) {
            if (!(sp instanceof SimulatedPlayer) && !REGISTERED_NETWORK_AGENTS.contains(sp.getName().getString().toLowerCase())) {
                return sp;
            }
        }
        return null;
    }

    private static int executeJoin(MinecraftServer server, ServerPlayer requester, String name, String role) {
        if (!server.isDedicatedServer() && !server.isPublished()) {
            try {
                int lanPort = net.minecraft.util.HttpUtil.getAvailablePort();
                server.publishServer(server.getDefaultGameType(), false, lanPort);
            } catch (Throwable ignored) {}
        }
        if ((server.isDedicatedServer() || server.isPublished()) && coordinatorSocket != null && coordinatorSocket.isConnected()) {
            REGISTERED_NETWORK_AGENTS.add(name.toLowerCase());
            Map<String, Object> req = new LinkedHashMap<>();
            req.put("name", name);
            req.put("role", role);
            req.put("mc_version", "1.21.1");
            req.put("mc_addr", "127.0.0.1:" + Math.max(1, server.getPort()));
            try {
                coordinatorSocket.send(new WireMessage.UniversalState(
                        coordinatorBotId, 0L, "request_client_join", MiniJson.stringify(req)));
                broadcast(server, "\u00A76[Myriad]\u00A7r Connecting autonomous player \u00A7b" + name + "\u00A7r [" + role + "]");
                return 1;
            } catch (IOException ignored) {}
        }
        double x = server.overworld().getSharedSpawnPos().getX() + 0.5;
        double y = server.overworld().getSharedSpawnPos().getY();
        double z = server.overworld().getSharedSpawnPos().getZ() + 0.5;
        float yaw = 0f;
        ServerLevel level = server.overworld();
        if (requester != null) {
            level = requester.serverLevel();
            double rad = Math.toRadians(requester.getYRot());
            x = requester.getX() - Math.sin(rad) * 3.5;
            y = requester.getY();
            z = requester.getZ() + Math.cos(rad) * 3.5;
            yaw = (requester.getYRot() + 180f) % 360f;
        }
        spawnSimulatedPlayer(server, level, name, role, x, y, z, yaw);
        broadcast(server, "\u00A76[Myriad]\u00A7r Joined autonomous player \u00A7b" + name + "\u00A7r [" + role + "]");
        return 1;
    }

    private static int executeLeave(MinecraftServer server, String name) {
        boolean removed = removeSimulatedPlayer(name);
        if (!removed && coordinatorSocket != null && coordinatorSocket.isConnected()) {
            REGISTERED_NETWORK_AGENTS.remove(name.toLowerCase());
            Map<String, Object> req = new LinkedHashMap<>();
            req.put("name", name);
            try {
                coordinatorSocket.send(new WireMessage.UniversalState(
                        coordinatorBotId, 0L, "request_client_leave", MiniJson.stringify(req)));
                removed = true;
            } catch (IOException ignored) {}
        }
        broadcast(server, removed ? "\u00A76[Myriad]\u00A7r Disconnected " + name : "\u00A7c[Myriad]\u00A7r Unknown player: " + name);
        return removed ? 1 : 0;
    }

    public static SimulatedPlayer spawnSimulatedPlayer(MinecraftServer server, ServerLevel level,
                                                       String name, String role, double x, double y, double z, float yaw) {
        removeSimulatedPlayer(name);
        String host = System.getProperty("myriad.brainHost", "127.0.0.1");
        int port = Integer.getInteger("myriad.brainPort", 9400);
        SimulatedPlayer bot = SimulatedPlayer.spawn(server, level, name, role, x, y, z, yaw, host, port);
        ACTIVE_SIMULATED.put(name, bot);
        return bot;
    }

    public static boolean removeSimulatedPlayer(String name) {
        SimulatedPlayer old = ACTIVE_SIMULATED.remove(name);
        if (old != null) { old.cleanupDespawn(); return true; }
        return false;
    }

    public static void despawnAll() {
        for (SimulatedPlayer bot : ACTIVE_SIMULATED.values()) bot.cleanupDespawn();
        ACTIVE_SIMULATED.clear();
        REGISTERED_NETWORK_AGENTS.clear();
    }

    public static List<String> listBotNames() {
        List<String> names = new ArrayList<>(ACTIVE_SIMULATED.keySet());
        for (String netName : REGISTERED_NETWORK_AGENTS) {
            if (!names.contains(netName)) names.add(netName);
        }
        return names;
    }

    private void handlePlayerPrompt(MinecraftServer server, ServerPlayer player, String prompt, boolean echoToChat) {
        if (echoToChat) broadcast(server, "\u00A7e<" + player.getName().getString() + ">\u00A7r " + prompt);
        if (coordinatorSocket != null && coordinatorSocket.isConnected()) {
            try {
                coordinatorSocket.send(new WireMessage.ChatInbound(
                        player.getName().getString(), prompt, false,
                        new WireTypes.Vec3d(player.getX(), player.getY(), player.getZ()),
                        player.serverLevel().dimension().location().toString()));
                return;
            } catch (IOException ignored) {}
        }
        for (SimulatedPlayer bot : ACTIVE_SIMULATED.values()) { bot.forwardChatToBrain(player, prompt); return; }
    }

    private void uploadModpackKnowledge(MinecraftServer server) {
        if (coordinatorSocket == null || !coordinatorSocket.isConnected()) return;
        List<Map.Entry<String, String>> catalog = ModpackBridge.collectItemCatalog(5000);
        for (int i = 0; i < catalog.size(); i += 500) {
            List<Map.Entry<String, String>> slice = catalog.subList(i, Math.min(i + 500, catalog.size()));
            try {
                coordinatorSocket.send(new WireMessage.Msg() {
                    @Override public int opcode() { return WireMessage.OP_REGISTRY_CATALOG_BATCH; }
                    @Override public byte[] encodePayload() throws IOException {
                        com.kyroxova.myriad.wire.WireCodec.Writer w = new com.kyroxova.myriad.wire.WireCodec.Writer();
                        w.writeVarInt(slice.size());
                        for (Map.Entry<String, String> item : slice) { w.writeString(item.getKey()); w.writeString(item.getValue()); }
                        return w.toByteArray();
                    }
                });
            } catch (IOException ignored) { break; }
        }

        List<WireTypes.RecipeEntryWire> allRecipes = ModpackBridge.collectServerRecipes(server, 4000);
        for (int i = 0; i < allRecipes.size(); i += 250) {
            List<WireTypes.RecipeEntryWire> slice = allRecipes.subList(i, Math.min(i + 250, allRecipes.size()));
            try {
                coordinatorSocket.send(new WireMessage.Msg() {
                    @Override public int opcode() { return WireMessage.OP_RECIPE_BATCH; }
                    @Override public byte[] encodePayload() throws IOException {
                        com.kyroxova.myriad.wire.WireCodec.Writer w = new com.kyroxova.myriad.wire.WireCodec.Writer();
                        w.writeVarInt(slice.size());
                        for (WireTypes.RecipeEntryWire r : slice) r.write(w);
                        return w.toByteArray();
                    }
                });
            } catch (IOException ignored) { break; }
        }

        List<WireTypes.BlockStateRangeWire> ranges = ModpackBridge.collectBlockStateRanges(8000);
        try {
            coordinatorSocket.send(new WireMessage.BlockStateMap("1.21.1", ranges));
        } catch (IOException ignored) {}

        LOGGER.info("Uploaded {} items, {} recipes, and {} block state ranges to Brain.",
                catalog.size(), allRecipes.size(), ranges.size());
    }

    private static void broadcast(MinecraftServer server, String msg) {
        server.getPlayerList().broadcastSystemMessage(Component.literal(msg), false);
    }
}
