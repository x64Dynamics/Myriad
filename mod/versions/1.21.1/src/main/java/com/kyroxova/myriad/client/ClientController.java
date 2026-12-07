package com.kyroxova.myriad.client;

import com.kyroxova.myriad.ItemComponents;
import com.kyroxova.myriad.ModpackBridge;
import com.kyroxova.myriad.VersionAdapter;
import com.kyroxova.myriad.wire.MiniJson;
import net.minecraft.client.CameraType;
import net.minecraft.client.KeyMapping;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.components.AbstractWidget;
import net.minecraft.client.gui.components.Button;
import net.minecraft.client.gui.components.EditBox;
import net.minecraft.client.gui.components.events.GuiEventListener;
import net.minecraft.client.gui.screens.ChatScreen;
import net.minecraft.client.gui.screens.ConnectScreen;
import net.minecraft.client.gui.screens.PauseScreen;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.gui.screens.TitleScreen;
import net.minecraft.client.gui.screens.inventory.AbstractContainerScreen;
import net.minecraft.client.gui.screens.inventory.InventoryScreen;
import net.minecraft.client.gui.screens.multiplayer.JoinMultiplayerScreen;
import net.minecraft.client.gui.screens.options.OptionsScreen;
import net.minecraft.client.gui.screens.worldselection.SelectWorldScreen;
import net.minecraft.client.multiplayer.ServerData;
import net.minecraft.client.multiplayer.resolver.ServerAddress;
import net.minecraft.client.server.IntegratedServer;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.ClickType;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.HitResult;
import net.minecraft.world.phys.Vec3;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * Client-side controller executing on the Minecraft client render/tick thread.
 * Handles world/LAN/server management, GUI inspection, settings sync, and camera focus.
 */
public final class ClientController {
    private final FrameStreamer streamer;
    private final ClientWorldOps worldOps = new ClientWorldOps();

    private long releaseControlsAtMs = 0L;
    private final List<KeyMapping> heldKeys = new ArrayList<>();
    private String pendingConnectAddr = null;
    private String pendingConnectLabel = null;
    private boolean pendingConnectLan = false;

    public ClientController(FrameStreamer streamer) {
        this.streamer = streamer;
    }

    public void queueConnectWhenReady(String addr, String label) {
        if (addr != null && !addr.trim().isEmpty()) {
            this.pendingConnectAddr = addr.trim();
            this.pendingConnectLabel = (label == null || label.trim().isEmpty()) ? addr.trim() : label.trim();
            this.pendingConnectLan = false;
        }
    }

    public static final class DispatchOutcome {
        public final String stateKind;
        public final Map<String, Object> payload;

        public DispatchOutcome(String stateKind, Map<String, Object> payload) {
            this.stateKind = stateKind;
            this.payload = payload;
        }
    }

    public Map<String, Object> buildSessionMap(Minecraft mc) {
        return worldOps.buildSessionMap(mc);
    }

    public Map<String, Object> buildSettingsMap(Minecraft mc) {
        return ClientSettingsOps.buildSettingsMap(mc, streamer);
    }

    public void tick(Minecraft mc) {
        worldOps.tickDiscovery();
        if (pendingConnectAddr != null && mc.isGameLoadFinished() && mc.getOverlay() == null) {
            final String addr = pendingConnectAddr;
            final String lbl = pendingConnectLabel != null ? pendingConnectLabel : addr;
            final boolean isLan = pendingConnectLan;
            pendingConnectAddr = null;
            pendingConnectLabel = null;
            pendingConnectLan = false;
            if (mc.level == null && !(mc.screen instanceof ConnectScreen)) {
                ServerData data = new ServerData(lbl, addr, isLan ? ServerData.Type.LAN : ServerData.Type.OTHER);
                ConnectScreen.startConnecting(new TitleScreen(), mc, ServerAddress.parseString(addr), data, false, null);
            }
        }
        if (releaseControlsAtMs > 0L && System.currentTimeMillis() >= releaseControlsAtMs) {
            releaseAllControls(mc);
        }
    }

    public DispatchOutcome execute(Minecraft mc, String actionKind, String payloadJson) {
        Map<String, Object> p = MiniJson.parseObject(payloadJson);
        try {
            if ("gui.inspect".equals(actionKind)) {
                return new DispatchOutcome("gui", buildGuiState(mc));
            } else if ("gui.click".equals(actionKind)) {
                return handleGuiClick(mc, p);
            } else if ("gui.click_widget".equals(actionKind)) {
                return handleGuiClickWidget(mc, p);
            } else if ("gui.click_slot".equals(actionKind)) {
                return handleGuiClickSlot(mc, p);
            } else if ("gui.type".equals(actionKind)) {
                return handleGuiType(mc, p);
            } else if ("gui.key".equals(actionKind)) {
                return handleGuiKey(mc, p);
            } else if ("gui.open".equals(actionKind)) {
                return handleGuiOpen(mc, p);
            } else if ("gui.close".equals(actionKind)) {
                if (mc.player != null) mc.player.closeContainer();
                mc.setScreen(null);
                return new DispatchOutcome("gui", buildGuiState(mc));
            } else if ("input.controls".equals(actionKind)) {
                return handleInputControls(mc, p);
            } else if ("input.release_all".equals(actionKind)) {
                releaseAllControls(mc);
                return okMap("ok", true);
            } else if ("input.look".equals(actionKind)) {
                return handleInputLook(mc, p);
            } else if ("input.hotbar".equals(actionKind)) {
                int slot = Math.max(0, Math.min(8, MiniJson.getInt(p, "slot", 0)));
                if (mc.player != null) mc.player.getInventory().selected = slot;
                return okMap("slot", slot);
            } else if ("input.dig".equals(actionKind) || "input.place".equals(actionKind)
                    || "input.use_item".equals(actionKind) || "input.drop".equals(actionKind)) {
                return handleWorldInteract(mc, actionKind, p);
            } else if ("input.command".equals(actionKind)) {
                String cmd = MiniJson.getString(p, "command", "").trim();
                if (cmd.startsWith("/")) cmd = cmd.substring(1);
                boolean sent = mc.getConnection() != null && !cmd.isEmpty();
                if (sent) mc.getConnection().sendCommand(cmd);
                Map<String, Object> out = new LinkedHashMap<>();
                out.put("ok", sent);
                out.put("command", cmd);
                return new DispatchOutcome("action_result", out);
            } else if ("input.chat".equals(actionKind)) {
                String msg = MiniJson.getString(p, "message", "");
                boolean sent = mc.getConnection() != null && !msg.isEmpty();
                if (sent) mc.getConnection().sendChat(msg);
                return okMap("ok", sent);
            } else if ("settings.get".equals(actionKind)) {
                return new DispatchOutcome("settings", buildSettingsMap(mc));
            } else if ("settings.set".equals(actionKind)) {
                ClientSettingsOps.applySettings(mc, streamer, p);
                return new DispatchOutcome("settings", buildSettingsMap(mc));
            } else if ("session.state".equals(actionKind)) {
                return new DispatchOutcome("session", worldOps.buildSessionMap(mc));
            } else if ("session.list_worlds".equals(actionKind)) {
                return new DispatchOutcome("worlds", worldOps.buildWorldsMap(mc));
            } else if ("session.create_world".equals(actionKind)) {
                return new DispatchOutcome("session", worldOps.handleCreateWorld(mc, p));
            } else if ("session.load_world".equals(actionKind)) {
                String worldId = MiniJson.getString(p, "worldId", MiniJson.getString(p, "name", ""));
                mc.tell(() -> mc.createWorldOpenFlows().openWorld(worldId, () -> mc.setScreen(new SelectWorldScreen(new TitleScreen()))));
                Map<String, Object> out = worldOps.buildSessionMap(mc);
                out.put("loading", worldId);
                return new DispatchOutcome("session", out);
            } else if ("session.open_to_lan".equals(actionKind)) {
                return new DispatchOutcome("session", worldOps.handleOpenToLan(mc, p));
            } else if ("session.scan_lan".equals(actionKind)) {
                return new DispatchOutcome("lan_worlds", worldOps.buildLanMap());
            } else if ("session.connect_server".equals(actionKind)) {
                return handleConnectServer(mc, p);
            } else if ("session.disconnect".equals(actionKind)) {
                mc.tell(() -> {
                    if (mc.level != null) mc.disconnect(new TitleScreen());
                });
                return new DispatchOutcome("session", worldOps.buildSessionMap(mc));
            } else if ("session.spawn_fake_player".equals(actionKind) || "session.join_player".equals(actionKind)) {
                return handleJoinPlayer(mc, p);
            } else if ("session.despawn_fake_player".equals(actionKind) || "session.leave_player".equals(actionKind)) {
                return handleLeavePlayer(mc, p);
            } else if ("modpack.inspect".equals(actionKind)) {
                return new DispatchOutcome("modpack", ModpackBridge.inspectEnvironment(mc));
            } else if ("camera.focus_entity".equals(actionKind)) {
                return handleCameraFocus(mc, p);
            } else if ("camera.clear_focus".equals(actionKind)) {
                streamer.clearFocus();
                return okMap("ok", true);
            }
            Map<String, Object> unknown = new LinkedHashMap<>();
            unknown.put("ok", false);
            unknown.put("error", "Unknown client action: " + actionKind);
            return new DispatchOutcome("action_result", unknown);
        } catch (Throwable t) {
            Map<String, Object> err = new LinkedHashMap<>();
            err.put("ok", false);
            err.put("action_kind", actionKind);
            err.put("error", t.getClass().getSimpleName() + ": " + String.valueOf(t.getMessage()));
            return new DispatchOutcome("action_result", err);
        }
    }

    private DispatchOutcome handleCameraFocus(Minecraft mc, Map<String, Object> p) {
        String entityName = MiniJson.getString(p, "entityName", "");
        String targetBotId = MiniJson.getString(p, "botId", "");
        CameraType ct = ClientSettingsOps.parseCameraType(MiniJson.getString(p, "cameraType", "FIRST_PERSON"));
        streamer.focusEntity(entityName, targetBotId, ct);
        List<String> visiblePlayers = streamer.listVisibleEntityNames(mc);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", true);
        out.put("focusedEntity", entityName);
        out.put("inRenderDistance", visiblePlayers.stream().anyMatch(n -> n.equalsIgnoreCase(entityName)));
        out.put("visiblePlayers", visiblePlayers);
        return new DispatchOutcome("action_result", out);
    }

    private DispatchOutcome handleConnectServer(Minecraft mc, Map<String, Object> p) {
        String addrStr = MiniJson.getString(p, "address", "").trim();
        String label = MiniJson.getString(p, "name", addrStr);
        boolean isLan = MiniJson.getBoolean(p, "lan", false);
        if (addrStr.isEmpty()) {
            Map<String, Object> err = new LinkedHashMap<>();
            err.put("ok", false);
            err.put("error", "Missing server address");
            return new DispatchOutcome("session", err);
        }
        if (!mc.isGameLoadFinished() || mc.getOverlay() != null) {
            this.pendingConnectAddr = addrStr;
            this.pendingConnectLabel = label;
            this.pendingConnectLan = isLan;
        } else {
            mc.tell(() -> {
                if (mc.level != null) mc.disconnect(new TitleScreen());
                ServerData data = new ServerData(label, addrStr, isLan ? ServerData.Type.LAN : ServerData.Type.OTHER);
                ConnectScreen.startConnecting(new TitleScreen(), mc, ServerAddress.parseString(addrStr), data, false, null);
            });
        }
        Map<String, Object> out = worldOps.buildSessionMap(mc);
        out.put("connecting", addrStr);
        return new DispatchOutcome("session", out);
    }

    private DispatchOutcome handleJoinPlayer(Minecraft mc, Map<String, Object> p) {
        String name = MiniJson.getString(p, "name", "Kyro");
        String role = MiniJson.getString(p, "role", "all_in_one");
        IntegratedServer srv = mc.getSingleplayerServer();
        if (srv == null) {
            if (mc.getConnection() != null) {
                mc.tell(() -> {
                    if (mc.getConnection() != null) {
                        mc.getConnection().sendCommand("myriad join " + name + " " + role);
                    }
                });
                Map<String, Object> out = new LinkedHashMap<>();
                out.put("ok", true);
                out.put("name", name);
                out.put("role", role);
                return new DispatchOutcome("action_result", out);
            }
            Map<String, Object> err = new LinkedHashMap<>();
            err.put("ok", false);
            err.put("error", "Must be connected to a server or integrated world");
            return new DispatchOutcome("action_result", err);
        }
        double fx = MiniJson.getDouble(p, "x", mc.player != null ? mc.player.getX() + 3.0 : 0.5);
        double fy = MiniJson.getDouble(p, "y", mc.player != null ? mc.player.getY() : 64.0);
        double fz = MiniJson.getDouble(p, "z", mc.player != null ? mc.player.getZ() + 3.0 : 0.5);
        float fyaw = (float) MiniJson.getDouble(p, "yaw", 0.0);
        boolean explicitY = p.containsKey("y");
        srv.execute(() -> {
            ServerLevel lvl = srv.overworld();
            if (mc.player != null) {
                ServerPlayer sp = srv.getPlayerList().getPlayer(mc.player.getUUID());
                if (sp != null) lvl = sp.serverLevel();
            }
            double spawnY = explicitY ? fy : lvl.getHeight(Heightmap.Types.MOTION_BLOCKING_NO_LEAVES,
                    (int) Math.floor(fx), (int) Math.floor(fz));
            VersionAdapter.spawnSimulatedPlayer(srv, lvl, name, role, fx, spawnY, fz, fyaw);
        });
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", true);
        out.put("name", name);
        out.put("role", role);
        return new DispatchOutcome("action_result", out);
    }

    private DispatchOutcome handleLeavePlayer(Minecraft mc, Map<String, Object> p) {
        String name = MiniJson.getString(p, "name", "");
        if (mc.getSingleplayerServer() == null && mc.getConnection() != null && !name.isEmpty()) {
            mc.tell(() -> {
                if (mc.getConnection() != null) mc.getConnection().sendCommand("myriad leave " + name);
            });
            return okMap("name", name);
        }
        boolean ok = VersionAdapter.removeSimulatedPlayer(name);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", ok);
        out.put("name", name);
        return new DispatchOutcome("action_result", out);
    }

    public Map<String, Object> buildGuiState(Minecraft mc) {
        Map<String, Object> out = new LinkedHashMap<>();
        Screen sc = mc.screen;
        out.put("screen_open", sc != null);
        out.put("overlay_active", mc.getOverlay() != null);
        out.put("screen_class", ClientSettingsOps.friendlyScreenName(sc));
        out.put("screen_title", sc == null ? "" : sc.getTitle().getString());
        out.put("screen_width", sc == null ? mc.getWindow().getGuiScaledWidth() : sc.width);
        out.put("screen_height", sc == null ? mc.getWindow().getGuiScaledHeight() : sc.height);
        List<Map<String, Object>> widgets = new ArrayList<>();
        if (sc != null) {
            int idx = 0;
            for (GuiEventListener child : sc.children()) {
                if (child instanceof AbstractWidget) {
                    AbstractWidget w = (AbstractWidget) child;
                    Map<String, Object> wm = new LinkedHashMap<>();
                    wm.put("index", idx);
                    wm.put("class", ClientSettingsOps.friendlyWidgetClass(w));
                    wm.put("text", w.getMessage().getString());
                    wm.put("x", w.getX());
                    wm.put("y", w.getY());
                    wm.put("width", w.getWidth());
                    wm.put("height", w.getHeight());
                    wm.put("active", w.active);
                    wm.put("visible", w.visible);
                    wm.put("focused", w.isFocused());
                    if (w instanceof EditBox) wm.put("value", ((EditBox) w).getValue());
                    widgets.add(wm);
                }
                idx++;
            }
        }
        out.put("widgets", widgets);
        List<Map<String, Object>> slots = new ArrayList<>();
        if (sc instanceof AbstractContainerScreen<?>) {
            AbstractContainerMenu menu = ((AbstractContainerScreen<?>) sc).getMenu();
            out.put("container_id", menu.containerId);
            for (Slot s : menu.slots) {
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
        }
        out.put("slots", slots);
        return out;
    }

    private DispatchOutcome handleGuiClick(Minecraft mc, Map<String, Object> p) {
        Screen sc = mc.screen;
        if (sc == null) {
            Map<String, Object> out = new LinkedHashMap<>();
            out.put("ok", false);
            out.put("error", "No GUI screen open");
            return new DispatchOutcome("gui", out);
        }
        double sx = p.containsKey("nx") ? MiniJson.getDouble(p, "nx", 0.5) * sc.width : MiniJson.getDouble(p, "x", sc.width / 2.0);
        double sy = p.containsKey("ny") ? MiniJson.getDouble(p, "ny", 0.5) * sc.height : MiniJson.getDouble(p, "y", sc.height / 2.0);
        int button = MiniJson.getInt(p, "button", 0);
        boolean clicked = sc.mouseClicked(sx, sy, button);
        sc.mouseReleased(sx, sy, button);
        Map<String, Object> out = buildGuiState(mc);
        out.put("clicked", clicked);
        return new DispatchOutcome("gui", out);
    }

    private DispatchOutcome handleGuiClickWidget(Minecraft mc, Map<String, Object> p) {
        Screen sc = mc.screen;
        if (sc != null) {
            int targetIdx = MiniJson.getInt(p, "index", -1);
            String label = MiniJson.getString(p, "label", "").toLowerCase(Locale.ROOT);
            int i = 0;
            for (GuiEventListener child : sc.children()) {
                if (child instanceof AbstractWidget) {
                    AbstractWidget w = (AbstractWidget) child;
                    if ((targetIdx >= 0 && i == targetIdx)
                            || (!label.isEmpty() && w.getMessage().getString().toLowerCase(Locale.ROOT).contains(label))) {
                        if (w instanceof Button) ((Button) w).onPress();
                        else {
                            w.mouseClicked(w.getX() + w.getWidth() / 2.0, w.getY() + w.getHeight() / 2.0, 0);
                            w.mouseReleased(w.getX() + w.getWidth() / 2.0, w.getY() + w.getHeight() / 2.0, 0);
                        }
                        break;
                    }
                }
                i++;
            }
        }
        return new DispatchOutcome("gui", buildGuiState(mc));
    }

    private DispatchOutcome handleGuiClickSlot(Minecraft mc, Map<String, Object> p) {
        int slot = MiniJson.getInt(p, "slot", 0);
        int button = MiniJson.getInt(p, "button", 0);
        ClickType ct = ClickType.valueOf(MiniJson.getString(p, "mode", "PICKUP").toUpperCase(Locale.ROOT));
        if (mc.gameMode != null && mc.player != null) {
            int cid = (mc.screen instanceof AbstractContainerScreen<?>)
                    ? ((AbstractContainerScreen<?>) mc.screen).getMenu().containerId
                    : mc.player.containerMenu.containerId;
            mc.gameMode.handleInventoryMouseClick(cid, slot, button, ct, mc.player);
        }
        return new DispatchOutcome("gui", buildGuiState(mc));
    }

    private DispatchOutcome handleGuiType(Minecraft mc, Map<String, Object> p) {
        Screen sc = mc.screen;
        String text = MiniJson.getString(p, "text", "");
        boolean replace = MiniJson.getBoolean(p, "replace", true);
        if (sc != null) {
            EditBox targetBox = null;
            for (GuiEventListener child : sc.children()) {
                if (child instanceof EditBox) {
                    EditBox eb = (EditBox) child;
                    if (eb.isFocused()) { targetBox = eb; break; }
                    if (targetBox == null) targetBox = eb;
                }
            }
            if (targetBox != null) {
                targetBox.setFocused(true);
                if (replace) targetBox.setValue(text);
                else targetBox.insertText(text);
            } else {
                for (int i = 0; i < text.length(); i++) sc.charTyped(text.charAt(i), 0);
            }
        }
        return new DispatchOutcome("gui", buildGuiState(mc));
    }

    private DispatchOutcome handleGuiKey(Minecraft mc, Map<String, Object> p) {
        if (mc.screen != null) {
            int kc = MiniJson.getInt(p, "keyCode", 256);
            int sc = MiniJson.getInt(p, "scanCode", 0);
            int mods = MiniJson.getInt(p, "modifiers", 0);
            mc.screen.keyPressed(kc, sc, mods);
            mc.screen.keyReleased(kc, sc, mods);
        }
        return new DispatchOutcome("gui", buildGuiState(mc));
    }

    private DispatchOutcome handleGuiOpen(Minecraft mc, Map<String, Object> p) {
        String which = MiniJson.getString(p, "screen", "options").toLowerCase(Locale.ROOT);
        if ("options".equals(which) || "settings".equals(which)) mc.setScreen(new OptionsScreen(mc.screen, mc.options));
        else if ("singleplayer".equals(which) || "worlds".equals(which)) mc.setScreen(new SelectWorldScreen(mc.screen));
        else if ("multiplayer".equals(which) || "servers".equals(which)) mc.setScreen(new JoinMultiplayerScreen(mc.screen));
        else if ("inventory".equals(which) && mc.player != null) mc.setScreen(new InventoryScreen(mc.player));
        else if ("pause".equals(which)) mc.setScreen(new PauseScreen(true));
        else if ("chat".equals(which)) mc.setScreen(new ChatScreen(""));
        else if ("title".equals(which)) mc.setScreen(new TitleScreen());
        return new DispatchOutcome("gui", buildGuiState(mc));
    }

    private DispatchOutcome handleInputControls(Minecraft mc, Map<String, Object> p) {
        releaseAllControls(mc);
        List<Object> keys = MiniJson.getList(p, "keys");
        long durationMs = MiniJson.getLong(p, "durationMs", 450L);
        for (Object ko : keys) {
            KeyMapping km = mapKeyName(mc, String.valueOf(ko).toLowerCase(Locale.ROOT));
            if (km != null) {
                km.setDown(true);
                heldKeys.add(km);
            }
        }
        releaseControlsAtMs = System.currentTimeMillis() + Math.max(50L, Math.min(10000L, durationMs));
        return okMap("durationMs", durationMs);
    }

    private void releaseAllControls(Minecraft mc) {
        for (KeyMapping km : heldKeys) km.setDown(false);
        heldKeys.clear();
        releaseControlsAtMs = 0L;
    }

    private static KeyMapping mapKeyName(Minecraft mc, String k) {
        if ("w".equals(k) || "forward".equals(k)) return mc.options.keyUp;
        if ("s".equals(k) || "back".equals(k) || "backward".equals(k)) return mc.options.keyDown;
        if ("a".equals(k) || "left".equals(k)) return mc.options.keyLeft;
        if ("d".equals(k) || "right".equals(k)) return mc.options.keyRight;
        if ("space".equals(k) || "jump".equals(k)) return mc.options.keyJump;
        if ("shift".equals(k) || "sneak".equals(k)) return mc.options.keyShift;
        if ("sprint".equals(k) || "ctrl".equals(k)) return mc.options.keySprint;
        if ("attack".equals(k) || "lmb".equals(k)) return mc.options.keyAttack;
        if ("use".equals(k) || "rmb".equals(k)) return mc.options.keyUse;
        return null;
    }

    private DispatchOutcome handleInputLook(Minecraft mc, Map<String, Object> p) {
        if (p.containsKey("cameraType")) {
            mc.options.setCameraType(ClientSettingsOps.parseCameraType(MiniJson.getString(p, "cameraType", "FIRST_PERSON")));
        }
        if (mc.player != null) {
            float yaw = (float) MiniJson.getDouble(p, "yaw", mc.player.getYRot());
            float pitch = (float) MiniJson.getDouble(p, "pitch", mc.player.getXRot());
            if (MiniJson.getBoolean(p, "relative", false)) {
                yaw += (float) MiniJson.getDouble(p, "dyaw", 0.0);
                pitch += (float) MiniJson.getDouble(p, "dpitch", 0.0);
            }
            pitch = Math.max(-90f, Math.min(90f, pitch));
            mc.player.setYRot(yaw);
            mc.player.setYHeadRot(yaw);
            mc.player.setXRot(pitch);
        }
        return okMap("ok", true);
    }

    private DispatchOutcome handleWorldInteract(Minecraft mc, String actionKind, Map<String, Object> p) {
        boolean performed = false;
        if (mc.player != null && mc.gameMode != null) {
            if ("input.drop".equals(actionKind)) {
                performed = mc.player.drop(MiniJson.getBoolean(p, "all", false));
            } else if ("input.use_item".equals(actionKind)) {
                performed = mc.gameMode.useItem(mc.player, InteractionHand.MAIN_HAND).consumesAction();
            } else if (mc.hitResult instanceof BlockHitResult) {
                BlockHitResult bhr = (BlockHitResult) mc.hitResult;
                performed = "input.dig".equals(actionKind)
                        ? mc.gameMode.startDestroyBlock(bhr.getBlockPos(), bhr.getDirection())
                        : mc.gameMode.useItemOn(mc.player, InteractionHand.MAIN_HAND, bhr).consumesAction();
            } else if ("input.dig".equals(actionKind)) {
                BlockPos ahead = mc.player.blockPosition().relative(mc.player.getDirection());
                performed = mc.gameMode.startDestroyBlock(ahead, Direction.UP);
            }
        }
        return okMap("ok", performed);
    }

    private static DispatchOutcome okMap(String key, Object value) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", true);
        out.put(key, value);
        return new DispatchOutcome("action_result", out);
    }
}
