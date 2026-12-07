package com.kyroxova.myriad;

import com.kyroxova.myriad.wire.BrainSocketClient;
import com.kyroxova.myriad.wire.MiniJson;
import com.kyroxova.myriad.wire.WireCodec;
import com.kyroxova.myriad.wire.WireMessage;
import com.kyroxova.myriad.wire.WireTypes;
import cpw.mods.fml.common.event.FMLServerStartingEvent;
import cpw.mods.fml.common.eventhandler.SubscribeEvent;
import cpw.mods.fml.common.gameevent.TickEvent;
import net.minecraft.command.CommandBase;
import net.minecraft.command.ICommandSender;
import net.minecraft.entity.player.EntityPlayerMP;
import net.minecraft.server.MinecraftServer;
import net.minecraft.util.ChatComponentText;
import net.minecraftforge.event.ServerChatEvent;

import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Forge 1.7.10 server coordinator: connects BrainSocketClient, uploads 1.7.10 recipes & block states,
 * handles /myriad commands, and relays live player chat/positions for autonomous clients.
 */
public final class ServerCoordinator1710 {
    private static final ServerCoordinator1710 INSTANCE = new ServerCoordinator1710();
    private final Set<String> registeredAgents = ConcurrentHashMap.newKeySet();
    private BrainSocketClient socket = null;
    private String coordinatorBotId = "forge1710-coord";
    private boolean knowledgeUploaded = false;
    private long tickCount = 0L;

    private ServerCoordinator1710() {}

    public static ServerCoordinator1710 instance() {
        return INSTANCE;
    }

    public void onServerStarting(FMLServerStartingEvent event) {
        event.registerServerCommand(new MyriadCommand1710());
        registeredAgents.clear();
        knowledgeUploaded = false;
        tickCount = 0L;

        MinecraftServer srv = event.getServer();
        String host = System.getProperty("myriad.brainHost", "127.0.0.1");
        int port = Integer.getInteger("myriad.brainPort", 9400);
        coordinatorBotId = System.getProperty("myriad.coordId", "forge1710-coord");
        String coordName = (srv != null && srv.isDedicatedServer()) ? "ServerCoord" : "LocalCoord";
        try {
            socket = new BrainSocketClient(host, port);
            socket.connect(new WireMessage.Hello(
                    coordinatorBotId,
                    coordName,
                    WireTypes.BodyKind.SERVER_PLUGIN,
                    "1.7.10",
                    "forge",
                    "coordinator",
                    Arrays.asList("recipes", "block_state_map", "players_stream", "chat_relay")));
        } catch (IOException ignored) {
        }
    }

    public void onServerStopping() {
        registeredAgents.clear();
        if (socket != null) {
            try { socket.close(); } catch (IOException ignored) {}
            socket = null;
        }
    }

    @SubscribeEvent
    public void onServerTick(TickEvent.ServerTickEvent event) {
        if (event.phase != TickEvent.Phase.END) return;
        MinecraftServer srv = MinecraftServer.getServer();
        if (srv == null) return;
        tickCount++;
        if (!knowledgeUploaded && socket != null && socket.isConnected()) {
            knowledgeUploaded = true;
            uploadKnowledge();
        }
        while (socket != null && socket.isConnected()) {
            WireMessage.Msg msg = socket.poll();
            if (msg == null) break;
            if (msg instanceof WireMessage.UniversalCommand) {
                handleCommand((WireMessage.UniversalCommand) msg);
            } else if (msg instanceof WireMessage.SendChatOut) {
                String text = ((WireMessage.SendChatOut) msg).message;
                if (text != null && !text.trim().isEmpty()) {
                    broadcast(srv, text);
                }
            }
        }
        if (tickCount % 20L == 0L && socket != null && socket.isConnected()) {
            streamPlayers(srv);
        }
    }

    @SubscribeEvent
    public void onServerChat(ServerChatEvent event) {
        if (event.player == null || socket == null || !socket.isConnected()) return;
        String sender = event.username;
        if (registeredAgents.contains(sender.toLowerCase())) return;
        String msg = event.message;
        if (msg == null || msg.trim().isEmpty()) return;
        String dim = "dimension:" + event.player.dimension;
        try {
            socket.send(new WireMessage.ChatInbound(
                    sender,
                    msg.trim(),
                    false,
                    new WireTypes.Vec3d(event.player.posX, event.player.posY, event.player.posZ),
                    "0".equals(String.valueOf(event.player.dimension)) ? "minecraft:overworld" : dim));
        } catch (IOException ignored) {}
    }

    private void handleCommand(WireMessage.UniversalCommand cmd) {
        Map<String, Object> p = MiniJson.parseObject(cmd.payloadJson);
        Map<String, Object> out = new LinkedHashMap<String, Object>();
        if ("coordinator.mark_network_agent".equals(cmd.actionKind)) {
            String name = MiniJson.getString(p, "name", "").trim().toLowerCase();
            boolean active = MiniJson.getBoolean(p, "active", true);
            if (!name.isEmpty()) {
                if (active) registeredAgents.add(name);
                else registeredAgents.remove(name);
            }
            out.put("ok", true);
        } else if ("session.join_player".equals(cmd.actionKind) || "session.spawn_fake_player".equals(cmd.actionKind)) {
            String name = MiniJson.getString(p, "name", "Kyro");
            String role = MiniJson.getString(p, "role", "all_in_one");
            requestJoin(name, role);
            out.put("ok", true);
            out.put("name", name);
        } else if ("session.leave_player".equals(cmd.actionKind) || "session.despawn_fake_player".equals(cmd.actionKind)) {
            String name = MiniJson.getString(p, "name", "");
            requestLeave(name);
            out.put("ok", true);
        } else {
            out.put("ok", false);
        }
        try {
            if (socket != null && socket.isConnected()) {
                socket.send(new WireMessage.UniversalState(coordinatorBotId, cmd.actionId, "action_result", MiniJson.stringify(out)));
            }
        } catch (IOException ignored) {}
    }

    private void streamPlayers(MinecraftServer srv) {
        List<Map<String, Object>> players = new ArrayList<Map<String, Object>>();
        for (Object obj : srv.getConfigurationManager().playerEntityList) {
            if (!(obj instanceof EntityPlayerMP)) continue;
            EntityPlayerMP ep = (EntityPlayerMP) obj;
            String pname = ep.getCommandSenderName();
            if (registeredAgents.contains(pname.toLowerCase())) continue;
            Map<String, Object> m = new LinkedHashMap<String, Object>();
            m.put("name", pname);
            m.put("dimension", ep.dimension == 0 ? "minecraft:overworld" : ("dimension:" + ep.dimension));
            m.put("x", ep.posX);
            m.put("y", ep.posY);
            m.put("z", ep.posZ);
            m.put("yaw", ep.rotationYaw);
            m.put("pitch", ep.rotationPitch);
            m.put("health", ep.getHealth());
            m.put("food", ep.getFoodStats().getFoodLevel());
            players.add(m);
        }
        Map<String, Object> out = new LinkedHashMap<String, Object>();
        out.put("players", players);
        try {
            socket.send(new WireMessage.UniversalState(coordinatorBotId, 0L, "players", MiniJson.stringify(out)));
        } catch (IOException ignored) {}
    }

    private void uploadKnowledge() {
        final List<Map.Entry<String, String>> catalog = ModpackBridge1710.collectItemCatalog(5000);
        for (int i = 0; i < catalog.size(); i += 500) {
            final List<Map.Entry<String, String>> slice = catalog.subList(i, Math.min(i + 500, catalog.size()));
            try {
                socket.send(new WireMessage.Msg() {
                    @Override public int opcode() { return WireMessage.OP_REGISTRY_CATALOG_BATCH; }
                    @Override public byte[] encodePayload() throws IOException {
                        WireCodec.Writer w = new WireCodec.Writer();
                        w.writeVarInt(slice.size());
                        for (Map.Entry<String, String> item : slice) {
                            w.writeString(item.getKey());
                            w.writeString(item.getValue());
                        }
                        return w.toByteArray();
                    }
                });
            } catch (IOException ignored) { break; }
        }
        List<WireTypes.RecipeEntryWire> recipes = ModpackBridge1710.collectRecipes(4000);
        for (int i = 0; i < recipes.size(); i += 250) {
            final List<WireTypes.RecipeEntryWire> slice = recipes.subList(i, Math.min(i + 250, recipes.size()));
            try {
                socket.send(new WireMessage.Msg() {
                    @Override public int opcode() { return WireMessage.OP_RECIPE_BATCH; }
                    @Override public byte[] encodePayload() throws IOException {
                        WireCodec.Writer w = new WireCodec.Writer();
                        w.writeVarInt(slice.size());
                        for (WireTypes.RecipeEntryWire r : slice) r.write(w);
                        return w.toByteArray();
                    }
                });
            } catch (IOException ignored) { break; }
        }
        List<WireTypes.BlockStateRangeWire> ranges = ModpackBridge1710.collectBlockStateRanges(8000);
        try {
            socket.send(new WireMessage.BlockStateMap("1.7.10", ranges));
        } catch (IOException ignored) {}
    }

    private void requestJoin(String name, String role) {
        registeredAgents.add(name.toLowerCase());
        MinecraftServer srv = MinecraftServer.getServer();
        int port = (srv != null && srv.getServerPort() > 0) ? srv.getServerPort() : 25565;
        Map<String, Object> req = new LinkedHashMap<String, Object>();
        req.put("name", name);
        req.put("role", role);
        req.put("mc_version", "1.7.10");
        req.put("mc_addr", "127.0.0.1:" + port);
        try {
            if (socket != null && socket.isConnected()) {
                socket.send(new WireMessage.UniversalState(coordinatorBotId, 0L, "request_client_join", MiniJson.stringify(req)));
            }
        } catch (IOException ignored) {}
    }

    private void requestLeave(String name) {
        registeredAgents.remove(name.toLowerCase());
        Map<String, Object> req = new LinkedHashMap<String, Object>();
        req.put("name", name);
        try {
            if (socket != null && socket.isConnected()) {
                socket.send(new WireMessage.UniversalState(coordinatorBotId, 0L, "request_client_leave", MiniJson.stringify(req)));
            }
        } catch (IOException ignored) {}
    }

    private static void broadcast(MinecraftServer srv, String msg) {
        srv.getConfigurationManager().sendChatMsg(new ChatComponentText(msg));
    }

    private final class MyriadCommand1710 extends CommandBase {
        @Override public int compareTo(Object other) {
            if (other instanceof net.minecraft.command.ICommand) {
                return getCommandName().compareTo(((net.minecraft.command.ICommand) other).getCommandName());
            }
            return 0;
        }
        @Override public String getCommandName() { return "myriad"; }
        @Override public String getCommandUsage(ICommandSender sender) {
            return "/myriad <join|leave|list|ask> [args...]";
        }
        @Override public int getRequiredPermissionLevel() { return 0; }
        @Override public void processCommand(ICommandSender sender, String[] args) {
            if (args.length == 0) {
                sender.addChatMessage(new ChatComponentText("[Myriad] Usage: /myriad join <name> [role] | leave <name> | list | <prompt>"));
                return;
            }
            String sub = args[0].toLowerCase();
            if ("join".equals(sub) || "spawn".equals(sub)) {
                String name = args.length >= 2 ? args[1] : "Kyro";
                String role = args.length >= 3 ? args[2] : "all_in_one";
                requestJoin(name, role);
                sender.addChatMessage(new ChatComponentText("[Myriad] Connecting autonomous player " + name + " [" + role + "]"));
            } else if ("leave".equals(sub) || "despawn".equals(sub)) {
                String name = args.length >= 2 ? args[1] : "Kyro";
                requestLeave(name);
                sender.addChatMessage(new ChatComponentText("[Myriad] Disconnected " + name));
            } else if ("list".equals(sub)) {
                sender.addChatMessage(new ChatComponentText("[Myriad] Active agents: " + String.join(", ", registeredAgents)));
            } else {
                String prompt = String.join(" ", args);
                if (socket != null && socket.isConnected()) {
                    try {
                        socket.send(new WireMessage.ChatInbound(sender.getCommandSenderName(), prompt, false, new WireTypes.Vec3d(0, 64, 0), "minecraft:overworld"));
                    } catch (IOException ignored) {}
                }
            }
        }
    }
}
