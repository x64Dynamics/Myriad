package dev.myriad.loader.fabric.live;

import com.mojang.brigadier.arguments.StringArgumentType;
import dev.myriad.shared.wire.BrainSocketClient;
import dev.myriad.shared.wire.MiniJson;
import dev.myriad.shared.wire.WireMessage;
import dev.myriad.shared.wire.WireTypes;
import net.fabricmc.api.ModInitializer;
import net.fabricmc.fabric.api.command.v2.CommandRegistrationCallback;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerLifecycleEvents;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerTickEvents;
import net.fabricmc.fabric.api.message.v1.ServerMessageEvents;
import net.minecraft.commands.Commands;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.chat.Component;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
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
 * relays natural-language chat & recipe registries to the Rust Brain, and exposes
 * dynamic /myriad spawn|despawn|list|<prompt> commands.
 */
public final class MyriadFabricMod implements ModInitializer {
    public static final Logger LOGGER = LoggerFactory.getLogger("myriad");

    private static final Map<String, MyriadFakeServerPlayer> ACTIVE_BOTS = new ConcurrentHashMap<>();
    private static volatile MinecraftServer activeServer = null;
    private static BrainSocketClient coordinatorSocket = null;
    private static boolean recipesUploaded = false;

    @Override
    public void onInitialize() {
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
            if (sender instanceof MyriadFakeServerPlayer) {
                return;
            }
            handlePlayerPrompt(sender.server, sender, message.decoratedContent().getString(), false);
        });
    }

    private static String coordinatorBotId = "fabric-coord";
    private long serverTickCount = 0L;

    private void onServerStarted(MinecraftServer server) {
        activeServer = server;
        ACTIVE_BOTS.clear();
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
                    "1.21.1", "fabric", "coordinator", Arrays.asList("recipes", "spawn_fake_player", "players_stream", "chat_relay")));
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
            uploadRecipesSample(server);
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
        Iterator<Map.Entry<String, MyriadFakeServerPlayer>> it = ACTIVE_BOTS.entrySet().iterator();
        while (it.hasNext()) {
            Map.Entry<String, MyriadFakeServerPlayer> entry = it.next();
            MyriadFakeServerPlayer bot = entry.getValue();
            if (!bot.tickBot()) {
                it.remove();
                bot.cleanupDespawn();
            }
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
            if (sp instanceof MyriadFakeServerPlayer) continue;
            Map<String, Object> pm = new LinkedHashMap<>();
            pm.put("name", sp.getName().getString());
            pm.put("dimension", sp.serverLevel().dimension().location().toString());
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
                if (!(sp instanceof MyriadFakeServerPlayer)) {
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
        MyriadFakeServerPlayer spawned = spawnFakeBot(server, level, name, role, x, y, z, yaw, 0f);
        broadcast(server, "\u00A76[Myriad]\u00A7r Spawned FakePlayer \u00A7b" + spawned.getBotName() + "\u00A7r [" + role + "]");
        return 1;
    }

    public static MyriadFakeServerPlayer spawnFakeBot(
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
        MyriadFakeServerPlayer bot = MyriadFakeServerPlayer.spawn(server, level, name, role, x, y, z, yaw, pitch, host, port);
        ACTIVE_BOTS.put(name, bot);
        return bot;
    }

    public static boolean despawnFakeBot(String name) {
        MyriadFakeServerPlayer old = ACTIVE_BOTS.remove(name);
        if (old != null) {
            old.cleanupDespawn();
            return true;
        }
        return false;
    }

    public static void despawnAll() {
        for (MyriadFakeServerPlayer bot : ACTIVE_BOTS.values()) {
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
        for (MyriadFakeServerPlayer bot : ACTIVE_BOTS.values()) {
            bot.forwardChatToBrain(player, prompt);
            return;
        }
    }

    private void uploadRecipesSample(MinecraftServer server) {
        List<WireTypes.RecipeEntryWire> batch = new ArrayList<>();
        for (RecipeHolder<?> holder : server.getRecipeManager().getRecipes()) {
            Recipe<?> recipe = holder.value();
            ItemStack result = recipe.getResultItem(server.registryAccess());
            if (result.isEmpty()) continue;

            List<WireTypes.NestedEntry> inputs = new ArrayList<>();
            for (Ingredient ing : recipe.getIngredients()) {
                ItemStack[] stacks = ing.getItems();
                if (stacks.length > 0 && !stacks[0].isEmpty()) {
                    inputs.add(new WireTypes.NestedEntry(
                            BuiltInRegistries.ITEM.getKey(stacks[0].getItem()).toString(),
                            Math.max(1, stacks[0].getCount())));
                }
            }
            List<WireTypes.NestedEntry> outputs = Collections.singletonList(
                    new WireTypes.NestedEntry(
                            BuiltInRegistries.ITEM.getKey(result.getItem()).toString(),
                            result.getCount()));
            batch.add(new WireTypes.RecipeEntryWire(
                    holder.id().toString(),
                    BuiltInRegistries.RECIPE_TYPE.getKey(recipe.getType()).toString(),
                    inputs,
                    Collections.emptyList(),
                    outputs,
                    Collections.emptyList(),
                    0L,
                    10L));
            if (batch.size() >= 250) break;
        }
        if (!batch.isEmpty() && coordinatorSocket != null) {
            try {
                coordinatorSocket.send(new WireMessage.Msg() {
                    @Override
                    public int opcode() {
                        return WireMessage.OP_RECIPE_BATCH;
                    }

                    @Override
                    public byte[] encodePayload() throws IOException {
                        dev.myriad.shared.wire.WireCodec.Writer w = new dev.myriad.shared.wire.WireCodec.Writer();
                        w.writeVarInt(batch.size());
                        for (WireTypes.RecipeEntryWire r : batch) {
                            r.write(w);
                        }
                        return w.toByteArray();
                    }
                });
            } catch (IOException ignored) {
            }
        }
    }

    private static void broadcast(MinecraftServer server, String msg) {
        server.getPlayerList().broadcastSystemMessage(Component.literal(msg), false);
    }
}
