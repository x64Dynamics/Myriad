package dev.myriad;

import dev.myriad.wire.MiniJson;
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
import net.minecraft.client.server.LanServer;
import net.minecraft.client.server.LanServerDetection;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.sounds.SoundSource;
import net.minecraft.util.HttpUtil;
import net.minecraft.world.Difficulty;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.ClickType;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.level.GameRules;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.LevelSettings;
import net.minecraft.world.level.WorldDataConfiguration;
import net.minecraft.world.level.levelgen.WorldOptions;
import net.minecraft.world.level.levelgen.presets.WorldPresets;
import net.minecraft.world.level.storage.LevelStorageSource;
import net.minecraft.world.level.storage.LevelSummary;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.HitResult;
import net.minecraft.world.phys.Vec3;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * Full-access Universal Client Controller executing on the Minecraft client render/tick thread.
 * Supports every GUI screen/widget/slot, all movement/mouse/keyboard/camera controls, all game
 * settings, singleplayer world management, Open-to-LAN & UDP LAN discovery, multiplayer server
 * connections, and dynamic FakePlayer spawning inside integrated servers.
 */
public final class ClientController {
    private final FrameStreamer streamer;
    private final LanServerDetection.LanServerList lanList = new LanServerDetection.LanServerList();
    private final List<Map<String, Object>> discoveredLanCache = new ArrayList<>();
    private LanServerDetection.LanServerDetector lanDetector;

    private long releaseControlsAtMs = 0L;
    private final List<KeyMapping> heldKeys = new ArrayList<>();
    private String pendingConnectAddr = null;
    private String pendingConnectLabel = null;
    private boolean pendingConnectLan = false;

    public ClientController(FrameStreamer streamer) {
        this.streamer = streamer;
        try {
            lanDetector = new LanServerDetection.LanServerDetector(lanList);
            lanDetector.start();
        } catch (Exception e) {
            VersionAdapter.LOGGER.warn("Client LAN detector failed to start: {}", e.getMessage());
        }
    }

    public void queueConnectWhenReady(String addr, String label) {
        if (addr != null && !addr.trim().isEmpty()) {
            this.pendingConnectAddr = addr.trim();
            this.pendingConnectLabel = (label == null || label.trim().isEmpty()) ? addr.trim() : label.trim();
            this.pendingConnectLan = false;
        }
    }

    private static CameraType parseCameraType(String raw) {
        if (raw == null) return CameraType.FIRST_PERSON;
        String norm = raw.trim().toUpperCase(Locale.ROOT);
        if ("THIRD_PERSON".equals(norm) || "THIRD_PERSON_BACK".equals(norm) || "BACK".equals(norm)) {
            return CameraType.THIRD_PERSON_BACK;
        }
        if ("THIRD_PERSON_FRONT".equals(norm) || "FRONT".equals(norm)) {
            return CameraType.THIRD_PERSON_FRONT;
        }
        return CameraType.FIRST_PERSON;
    }

    public static final class DispatchOutcome {
        public final String stateKind;
        public final Map<String, Object> payload;

        public DispatchOutcome(String stateKind, Map<String, Object> payload) {
            this.stateKind = stateKind;
            this.payload = payload;
        }
    }

    public void tick(Minecraft mc) {
        List<LanServer> dirty = lanList.takeDirtyServers();
        if (dirty != null && !dirty.isEmpty()) {
            discoveredLanCache.clear();
            for (LanServer srv : dirty) {
                Map<String, Object> m = new LinkedHashMap<>();
                m.put("motd", srv.getMotd());
                m.put("address", srv.getAddress());
                discoveredLanCache.add(m);
            }
        }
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
                if (mc.screen != null) mc.screen.onClose();
                if (mc.player != null) mc.player.closeContainer();
                mc.setScreen(null);
                return new DispatchOutcome("gui", buildGuiState(mc));
            } else if ("input.controls".equals(actionKind)) {
                return handleInputControls(mc, p);
            } else if ("input.release_all".equals(actionKind)) {
                releaseAllControls(mc);
                Map<String, Object> out = new LinkedHashMap<>();
                out.put("ok", true);
                return new DispatchOutcome("action_result", out);
            } else if ("input.look".equals(actionKind)) {
                return handleInputLook(mc, p);
            } else if ("input.hotbar".equals(actionKind)) {
                int slot = Math.max(0, Math.min(8, MiniJson.getInt(p, "slot", 0)));
                if (mc.player != null) {
                    mc.player.getInventory().selected = slot;
                }
                Map<String, Object> out = new LinkedHashMap<>();
                out.put("ok", mc.player != null);
                out.put("slot", slot);
                return new DispatchOutcome("action_result", out);
            } else if ("input.dig".equals(actionKind)) {
                return handleDigOrPlace(mc, true);
            } else if ("input.place".equals(actionKind) || "input.use_item".equals(actionKind)) {
                return handleDigOrPlace(mc, false);
            } else if ("input.drop".equals(actionKind)) {
                boolean all = MiniJson.getBoolean(p, "all", false);
                boolean ok = mc.player != null && mc.player.drop(all);
                Map<String, Object> out = new LinkedHashMap<>();
                out.put("ok", ok);
                return new DispatchOutcome("action_result", out);
            } else if ("input.command".equals(actionKind)) {
                String cmd = MiniJson.getString(p, "command", "").trim();
                if (cmd.startsWith("/")) cmd = cmd.substring(1);
                if (mc.getConnection() != null && !cmd.isEmpty()) {
                    mc.getConnection().sendCommand(cmd);
                }
                Map<String, Object> out = new LinkedHashMap<>();
                out.put("ok", mc.getConnection() != null && !cmd.isEmpty());
                out.put("command", cmd);
                return new DispatchOutcome("action_result", out);
            } else if ("input.chat".equals(actionKind)) {
                String msg = MiniJson.getString(p, "message", "");
                if (mc.getConnection() != null && !msg.isEmpty()) {
                    mc.getConnection().sendChat(msg);
                }
                Map<String, Object> out = new LinkedHashMap<>();
                out.put("ok", mc.getConnection() != null && !msg.isEmpty());
                return new DispatchOutcome("action_result", out);
            } else if ("settings.get".equals(actionKind)) {
                return new DispatchOutcome("settings", buildSettingsMap(mc));
            } else if ("settings.set".equals(actionKind)) {
                applySettings(mc, p);
                return new DispatchOutcome("settings", buildSettingsMap(mc));
            } else if ("session.state".equals(actionKind)) {
                return new DispatchOutcome("session", buildSessionMap(mc));
            } else if ("session.list_worlds".equals(actionKind)) {
                return new DispatchOutcome("worlds", buildWorldsMap(mc));
            } else if ("session.create_world".equals(actionKind)) {
                return handleCreateWorld(mc, p);
            } else if ("session.load_world".equals(actionKind)) {
                final String worldId = MiniJson.getString(p, "worldId", MiniJson.getString(p, "name", ""));
                mc.tell(() -> {
                    mc.createWorldOpenFlows().openWorld(worldId, () -> mc.setScreen(new SelectWorldScreen(new TitleScreen())));
                });
                Map<String, Object> out = buildSessionMap(mc);
                out.put("loading", worldId);
                return new DispatchOutcome("session", out);
            } else if ("session.open_to_lan".equals(actionKind)) {
                return handleOpenToLan(mc, p);
            } else if ("session.scan_lan".equals(actionKind)) {
                return new DispatchOutcome("lan_worlds", buildLanMap());
            } else if ("session.connect_server".equals(actionKind)) {
                return handleConnectServer(mc, p);
            } else if ("session.disconnect".equals(actionKind)) {
                mc.tell(() -> {
                    if (mc.level != null) {
                        mc.disconnect(new TitleScreen());
                    }
                });
                return new DispatchOutcome("session", buildSessionMap(mc));
            } else if ("session.spawn_fake_player".equals(actionKind)) {
                return handleSpawnFakePlayer(mc, p);
            } else if ("session.despawn_fake_player".equals(actionKind)) {
                String botName = MiniJson.getString(p, "name", "");
                if (mc.getSingleplayerServer() == null && mc.getConnection() != null && !botName.isEmpty()) {
                    mc.tell(() -> {
                        if (mc.getConnection() != null) {
                            mc.getConnection().sendCommand("myriad despawn " + botName);
                        }
                    });
                    Map<String, Object> out = new LinkedHashMap<>();
                    out.put("ok", true);
                    out.put("name", botName);
                    out.put("mode", "remote_server_command");
                    return new DispatchOutcome("action_result", out);
                }
                boolean ok = VersionAdapter.despawnFakeBot(botName);
                Map<String, Object> out = new LinkedHashMap<>();
                out.put("ok", ok);
                out.put("name", botName);
                return new DispatchOutcome("action_result", out);
            } else if ("modpack.inspect".equals(actionKind)) {
                return new DispatchOutcome("modpack", ModpackBridge.inspectEnvironment(mc));
            } else if ("camera.focus_entity".equals(actionKind)) {
                String entityName = MiniJson.getString(p, "entityName", "");
                String targetBotId = MiniJson.getString(p, "botId", "");
                CameraType ct = parseCameraType(MiniJson.getString(p, "cameraType", "FIRST_PERSON"));
                streamer.focusEntity(entityName, targetBotId, ct);
                List<String> visiblePlayers = streamer.listVisibleEntityNames(mc);
                boolean inRange = visiblePlayers.stream().anyMatch(n -> n.equalsIgnoreCase(entityName));
                Map<String, Object> out = new LinkedHashMap<>();
                out.put("ok", true);
                out.put("focusedEntity", entityName);
                out.put("inRenderDistance", inRange);
                out.put("visiblePlayers", visiblePlayers);
                return new DispatchOutcome("action_result", out);
            } else if ("camera.clear_focus".equals(actionKind)) {
                streamer.clearFocus();
                Map<String, Object> out = new LinkedHashMap<>();
                out.put("ok", true);
                return new DispatchOutcome("action_result", out);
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

    public Map<String, Object> buildGuiState(Minecraft mc) {
        Map<String, Object> out = new LinkedHashMap<>();
        Screen sc = mc.screen;
        out.put("screen_open", sc != null);
        out.put("overlay_active", mc.getOverlay() != null);
        out.put("screen_class", friendlyScreenName(sc));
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
                    wm.put("class", friendlyWidgetClass(w));
                    wm.put("text", w.getMessage().getString());
                    wm.put("x", w.getX());
                    wm.put("y", w.getY());
                    wm.put("width", w.getWidth());
                    wm.put("height", w.getHeight());
                    wm.put("active", w.active);
                    wm.put("visible", w.visible);
                    wm.put("focused", w.isFocused());
                    if (w instanceof EditBox) {
                        wm.put("value", ((EditBox) w).getValue());
                    }
                    widgets.add(wm);
                }
                idx++;
            }
        }
        out.put("widgets", widgets);

        List<Map<String, Object>> slots = new ArrayList<>();
        if (sc instanceof AbstractContainerScreen<?>) {
            AbstractContainerScreen<?> acs = (AbstractContainerScreen<?>) sc;
            AbstractContainerMenu menu = acs.getMenu();
            out.put("container_id", menu.containerId);
            out.put("panel_left", (sc.width - 176) / 2);
            out.put("panel_top", (sc.height - 166) / 2);
            for (Slot s : menu.slots) {
                if (!s.getItem().isEmpty()) {
                    Map<String, Object> sm = new LinkedHashMap<>();
                    sm.put("index", s.index);
                    sm.put("x", s.x);
                    sm.put("y", s.y);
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
        double sx;
        double sy;
        if (p.containsKey("nx") || p.containsKey("ny")) {
            double nx = MiniJson.getDouble(p, "nx", 0.5);
            double ny = MiniJson.getDouble(p, "ny", 0.5);
            sx = nx * sc.width;
            sy = ny * sc.height;
        } else {
            sx = MiniJson.getDouble(p, "x", sc.width / 2.0);
            sy = MiniJson.getDouble(p, "y", sc.height / 2.0);
        }
        int button = MiniJson.getInt(p, "button", 0);
        boolean clicked = sc.mouseClicked(sx, sy, button);
        sc.mouseReleased(sx, sy, button);
        Map<String, Object> out = buildGuiState(mc);
        out.put("clicked", clicked);
        out.put("click_x", sx);
        out.put("click_y", sy);
        return new DispatchOutcome("gui", out);
    }

    private DispatchOutcome handleGuiClickWidget(Minecraft mc, Map<String, Object> p) {
        Screen sc = mc.screen;
        if (sc == null) {
            return new DispatchOutcome("gui", buildGuiState(mc));
        }
        int targetIdx = MiniJson.getInt(p, "index", -1);
        String label = MiniJson.getString(p, "label", "").toLowerCase(Locale.ROOT);
        int i = 0;
        for (GuiEventListener child : sc.children()) {
            if (child instanceof AbstractWidget) {
                AbstractWidget w = (AbstractWidget) child;
                boolean match = (targetIdx >= 0 && i == targetIdx)
                        || (!label.isEmpty() && w.getMessage().getString().toLowerCase(Locale.ROOT).contains(label));
                if (match) {
                    if (w instanceof Button) {
                        ((Button) w).onPress();
                    } else {
                        w.mouseClicked(w.getX() + w.getWidth() / 2.0, w.getY() + w.getHeight() / 2.0, 0);
                        w.mouseReleased(w.getX() + w.getWidth() / 2.0, w.getY() + w.getHeight() / 2.0, 0);
                    }
                    break;
                }
            }
            i++;
        }
        return new DispatchOutcome("gui", buildGuiState(mc));
    }

    private DispatchOutcome handleGuiClickSlot(Minecraft mc, Map<String, Object> p) {
        int slot = MiniJson.getInt(p, "slot", 0);
        int button = MiniJson.getInt(p, "button", 0);
        String mode = MiniJson.getString(p, "mode", "PICKUP").toUpperCase(Locale.ROOT);
        ClickType ct = ClickType.valueOf(mode);
        if (mc.gameMode != null && mc.player != null) {
            int containerId = (mc.screen instanceof AbstractContainerScreen<?>)
                    ? ((AbstractContainerScreen<?>) mc.screen).getMenu().containerId
                    : mc.player.containerMenu.containerId;
            mc.gameMode.handleInventoryMouseClick(containerId, slot, button, ct, mc.player);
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
                    if (eb.isFocused()) {
                        targetBox = eb;
                        break;
                    }
                    if (targetBox == null) targetBox = eb;
                }
            }
            if (targetBox != null) {
                targetBox.setFocused(true);
                if (replace) {
                    targetBox.setValue(text);
                } else {
                    targetBox.insertText(text);
                }
            } else {
                for (int i = 0; i < text.length(); i++) {
                    sc.charTyped(text.charAt(i), 0);
                }
            }
        }
        return new DispatchOutcome("gui", buildGuiState(mc));
    }

    private DispatchOutcome handleGuiKey(Minecraft mc, Map<String, Object> p) {
        int keyCode = MiniJson.getInt(p, "keyCode", 256);
        int scanCode = MiniJson.getInt(p, "scanCode", 0);
        int mods = MiniJson.getInt(p, "modifiers", 0);
        if (mc.screen != null) {
            mc.screen.keyPressed(keyCode, scanCode, mods);
            mc.screen.keyReleased(keyCode, scanCode, mods);
        }
        return new DispatchOutcome("gui", buildGuiState(mc));
    }

    private DispatchOutcome handleGuiOpen(Minecraft mc, Map<String, Object> p) {
        String which = MiniJson.getString(p, "screen", "options").toLowerCase(Locale.ROOT);
        if ("options".equals(which) || "settings".equals(which)) {
            mc.setScreen(new OptionsScreen(mc.screen, mc.options));
        } else if ("singleplayer".equals(which) || "worlds".equals(which)) {
            mc.setScreen(new SelectWorldScreen(mc.screen));
        } else if ("multiplayer".equals(which) || "servers".equals(which)) {
            mc.setScreen(new JoinMultiplayerScreen(mc.screen));
        } else if ("inventory".equals(which) && mc.player != null) {
            mc.setScreen(new InventoryScreen(mc.player));
        } else if ("pause".equals(which)) {
            mc.setScreen(new PauseScreen(true));
        } else if ("chat".equals(which)) {
            mc.setScreen(new ChatScreen(""));
        } else if ("title".equals(which)) {
            mc.setScreen(new TitleScreen());
        }
        return new DispatchOutcome("gui", buildGuiState(mc));
    }

    private DispatchOutcome handleInputControls(Minecraft mc, Map<String, Object> p) {
        releaseAllControls(mc);
        List<Object> keys = MiniJson.getList(p, "keys");
        long durationMs = MiniJson.getLong(p, "durationMs", 450L);
        for (Object ko : keys) {
            String k = String.valueOf(ko).toLowerCase(Locale.ROOT);
            KeyMapping km = mapKeyName(mc, k);
            if (km != null) {
                km.setDown(true);
                heldKeys.add(km);
            }
        }
        releaseControlsAtMs = System.currentTimeMillis() + Math.max(50L, Math.min(10000L, durationMs));
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", true);
        out.put("durationMs", durationMs);
        out.put("heldCount", heldKeys.size());
        return new DispatchOutcome("action_result", out);
    }

    private void releaseAllControls(Minecraft mc) {
        for (KeyMapping km : heldKeys) {
            km.setDown(false);
        }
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
            String ct = MiniJson.getString(p, "cameraType", "FIRST_PERSON").toUpperCase(Locale.ROOT);
            mc.options.setCameraType(CameraType.valueOf(ct));
        }
        if (mc.player != null) {
            float yaw = (float) MiniJson.getDouble(p, "yaw", mc.player.getYRot());
            float pitch = (float) MiniJson.getDouble(p, "pitch", mc.player.getXRot());
            if (MiniJson.getBoolean(p, "relative", false)) {
                yaw = mc.player.getYRot() + (float) MiniJson.getDouble(p, "dyaw", 0.0);
                pitch = mc.player.getXRot() + (float) MiniJson.getDouble(p, "dpitch", 0.0);
            }
            pitch = Math.max(-90f, Math.min(90f, pitch));
            mc.player.setYRot(yaw);
            mc.player.setYHeadRot(yaw);
            mc.player.setXRot(pitch);
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", true);
        if (mc.player != null) {
            out.put("yaw", mc.player.getYRot());
            out.put("pitch", mc.player.getXRot());
        }
        out.put("cameraType", mc.options.getCameraType().name());
        return new DispatchOutcome("action_result", out);
    }

    private DispatchOutcome handleDigOrPlace(Minecraft mc, boolean dig) {
        boolean ok = false;
        if (mc.player != null && mc.gameMode != null && mc.hitResult != null
                && mc.hitResult.getType() == HitResult.Type.BLOCK) {
            BlockHitResult bhr = (BlockHitResult) mc.hitResult;
            BlockPos bp = bhr.getBlockPos();
            Direction dir = bhr.getDirection();
            if (dig) {
                ok = mc.gameMode.startDestroyBlock(bp, dir);
            } else {
                ok = mc.gameMode.useItemOn(mc.player, InteractionHand.MAIN_HAND, bhr).consumesAction();
            }
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", ok);
        return new DispatchOutcome("action_result", out);
    }

    public Map<String, Object> buildSettingsMap(Minecraft mc) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("fov", mc.options.fov().get());
        m.put("renderDistance", mc.options.renderDistance().get());
        m.put("simulationDistance", mc.options.simulationDistance().get());
        m.put("guiScale", mc.options.guiScale().get());
        m.put("gamma", mc.options.gamma().get());
        m.put("maxFps", mc.options.framerateLimit().get());
        m.put("masterVolume", mc.options.getSoundSourceOptionInstance(SoundSource.MASTER).get());
        m.put("autoJump", mc.options.autoJump().get());
        m.put("bobView", mc.options.bobView().get());
        m.put("pauseOnLostFocus", mc.options.pauseOnLostFocus);
        m.put("cameraType", mc.options.getCameraType().name());
        m.put("streamEnabled", streamer.isEnabled());
        m.put("streamFps", streamer.getTargetFps());
        m.put("streamWidth", streamer.getTargetWidth());
        m.put("headlessNoRender", RenderGate.shouldSkipWorldRender());
        return m;
    }

    private void applySettings(Minecraft mc, Map<String, Object> p) {
        if (p.containsKey("fov")) mc.options.fov().set(Math.max(30, Math.min(110, MiniJson.getInt(p, "fov", 70))));
        if (p.containsKey("renderDistance")) mc.options.renderDistance().set(Math.max(2, Math.min(32, MiniJson.getInt(p, "renderDistance", 8))));
        if (p.containsKey("simulationDistance")) mc.options.simulationDistance().set(Math.max(5, Math.min(32, MiniJson.getInt(p, "simulationDistance", 8))));
        if (p.containsKey("guiScale")) mc.options.guiScale().set(Math.max(0, Math.min(4, MiniJson.getInt(p, "guiScale", 2))));
        if (p.containsKey("gamma")) mc.options.gamma().set(Math.max(0.0, Math.min(1.0, MiniJson.getDouble(p, "gamma", 0.5))));
        if (p.containsKey("maxFps")) mc.options.framerateLimit().set(Math.max(10, Math.min(260, MiniJson.getInt(p, "maxFps", 60))));
        if (p.containsKey("masterVolume")) mc.options.getSoundSourceOptionInstance(SoundSource.MASTER).set(Math.max(0.0, Math.min(1.0, MiniJson.getDouble(p, "masterVolume", 0.0))));
        if (p.containsKey("autoJump")) mc.options.autoJump().set(MiniJson.getBoolean(p, "autoJump", false));
        if (p.containsKey("bobView")) mc.options.bobView().set(MiniJson.getBoolean(p, "bobView", true));
        if (p.containsKey("pauseOnLostFocus")) mc.options.pauseOnLostFocus = MiniJson.getBoolean(p, "pauseOnLostFocus", false);
        if (p.containsKey("cameraType")) {
            mc.options.setCameraType(parseCameraType(MiniJson.getString(p, "cameraType", "FIRST_PERSON")));
        }
        if (p.containsKey("streamEnabled")) streamer.setEnabled(MiniJson.getBoolean(p, "streamEnabled", true));
        if (p.containsKey("streamFps")) streamer.setTargetFps(MiniJson.getInt(p, "streamFps", 5));
        if (p.containsKey("streamWidth")) streamer.setTargetWidth(MiniJson.getInt(p, "streamWidth", 640));
        if (p.containsKey("headlessNoRender")) {
            boolean hr = MiniJson.getBoolean(p, "headlessNoRender", false);
            RenderGate.HEADLESS_NO_RENDER = hr;
            RenderGate.MUTE_AUDIO = hr || Boolean.getBoolean("myriad.muteAudio");
        }
        mc.options.save();
    }

    private static String friendlyScreenName(Screen sc) {
        if (sc == null) return "InGameHUD";
        if (sc instanceof TitleScreen) return "TitleScreen";
        if (sc instanceof SelectWorldScreen) return "SelectWorldScreen";
        if (sc instanceof JoinMultiplayerScreen) return "JoinMultiplayerScreen";
        if (sc instanceof OptionsScreen) return "OptionsScreen";
        if (sc instanceof PauseScreen) return "PauseScreen";
        if (sc instanceof InventoryScreen) return "InventoryScreen";
        if (sc instanceof ChatScreen) return "ChatScreen";
        if (sc instanceof ConnectScreen) return "ConnectScreen";
        if (sc instanceof net.minecraft.client.gui.screens.ReceivingLevelScreen) return "ReceivingLevelScreen";
        if (sc instanceof net.minecraft.client.gui.screens.LevelLoadingScreen) return "LevelLoadingScreen";
        if (sc instanceof AbstractContainerScreen<?>) return "ContainerScreen";
        String title = sc.getTitle() != null ? sc.getTitle().getString() : "";
        return !title.isEmpty() ? title : sc.getClass().getSimpleName();
    }

    private static String friendlyWidgetClass(AbstractWidget w) {
        if (w instanceof EditBox) return "EditBox";
        if (w instanceof Button) return "Button";
        return "Widget";
    }

    public Map<String, Object> buildSessionMap(Minecraft mc) {
        Map<String, Object> s = new LinkedHashMap<>();
        IntegratedServer srv = mc.getSingleplayerServer();
        s.put("in_world", mc.level != null);
        s.put("is_singleplayer", mc.hasSingleplayerServer());
        s.put("overlay_active", mc.getOverlay() != null);
        s.put("screen_class", friendlyScreenName(mc.screen));
        s.put("lan_published", srv != null && srv.isPublished());
        s.put("lan_port", srv != null && srv.isPublished() ? srv.getPort() : 0);
        s.put("lan_motd", srv != null ? srv.getMotd() : "");
        s.put("online_mode", srv != null && srv.usesAuthentication());
        ServerData cur = mc.getCurrentServer();
        s.put("remote_server", cur != null ? cur.ip : "");
        s.put("remote_name", cur != null ? cur.name : "");
        s.put("fake_players", VersionAdapter.listBotNames());
        return s;
    }

    private Map<String, Object> buildWorldsMap(Minecraft mc) {
        List<Map<String, Object>> worlds = new ArrayList<>();
        try {
            LevelStorageSource src = mc.getLevelSource();
            LevelStorageSource.LevelCandidates candidates = src.findLevelCandidates();
            List<LevelSummary> summaries = src.loadLevelSummaries(candidates).join();
            for (LevelSummary ls : summaries) {
                Map<String, Object> w = new LinkedHashMap<>();
                w.put("id", ls.getLevelId());
                w.put("name", ls.getLevelName());
                w.put("game_mode", ls.getGameMode().getName());
                w.put("hardcore", ls.isHardcore());
                w.put("last_played", ls.getLastPlayed());
                worlds.add(w);
            }
            if (worlds.isEmpty() && Files.isDirectory(src.getBaseDir())) {
                try (java.util.stream.Stream<Path> dirs = Files.list(src.getBaseDir())) {
                    dirs.filter(Files::isDirectory).forEach(d -> {
                        if (Files.exists(d.resolve("level.dat")) || Files.exists(d.resolve("region"))) {
                            Map<String, Object> w = new LinkedHashMap<>();
                            String folder = d.getFileName().toString();
                            w.put("id", folder);
                            w.put("name", folder);
                            w.put("game_mode", "survival");
                            w.put("hardcore", false);
                            w.put("last_played", 0L);
                            worlds.add(w);
                        }
                    });
                }
            }
        } catch (Exception ignored) {
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("worlds", worlds);
        return out;
    }

    private DispatchOutcome handleCreateWorld(Minecraft mc, Map<String, Object> p) {
        final String name = MiniJson.getString(p, "name", "Myriad World");
        String baseFolder = name.replaceAll("[^a-zA-Z0-9_-]", "_");
        if (baseFolder.isEmpty()) baseFolder = "myriad_world";
        Path savesDir = mc.getLevelSource().getBaseDir();
        String candidate = baseFolder;
        int suffix = 1;
        while (Files.exists(savesDir.resolve(candidate))) {
            candidate = baseFolder + "_" + suffix++;
        }
        final String folderName = candidate;

        final GameType gt = parseGameType(MiniJson.getString(p, "gameMode", "survival"));
        final Difficulty diff = parseDifficulty(MiniJson.getString(p, "difficulty", "normal"));
        final boolean cheats = MiniJson.getBoolean(p, "allowCommands", true);
        final boolean structures = MiniJson.getBoolean(p, "structures", true);
        String seedStr = MiniJson.getString(p, "seed", "");
        final long seed = seedStr.trim().isEmpty()
                ? WorldOptions.randomSeed()
                : WorldOptions.parseSeed(seedStr).orElse(seedStr.hashCode());

        final LevelSettings settings = new LevelSettings(
                name, gt, false, diff, cheats, new GameRules(), WorldDataConfiguration.DEFAULT);
        final WorldOptions options = new WorldOptions(seed, structures, false);

        mc.tell(() -> {
            mc.createWorldOpenFlows().createFreshLevel(
                    folderName, settings, options, WorldPresets::createNormalWorldDimensions, mc.screen);
        });

        Map<String, Object> out = buildSessionMap(mc);
        out.put("creating", true);
        out.put("folder", folderName);
        out.put("name", name);
        return new DispatchOutcome("session", out);
    }

    private DispatchOutcome handleOpenToLan(Minecraft mc, Map<String, Object> p) {
        IntegratedServer srv = mc.getSingleplayerServer();
        if (srv == null) {
            Map<String, Object> err = buildSessionMap(mc);
            err.put("ok", false);
            err.put("error", "Not hosting a singleplayer integrated server");
            return new DispatchOutcome("session", err);
        }
        int port = MiniJson.getInt(p, "port", 0);
        if (port <= 0) port = HttpUtil.getAvailablePort();
        GameType gt = parseGameType(MiniJson.getString(p, "gameMode", "survival"));
        boolean cheats = MiniJson.getBoolean(p, "allowCommands", true);
        if (MiniJson.getBoolean(p, "allowOffline", true)) {
            srv.setUsesAuthentication(false);
        }
        boolean ok = srv.isPublished() || srv.publishServer(gt, cheats, port);
        Map<String, Object> out = buildSessionMap(mc);
        out.put("ok", ok);
        return new DispatchOutcome("session", out);
    }

    private Map<String, Object> buildLanMap() {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("servers", discoveredLanCache);
        return out;
    }

    private DispatchOutcome handleConnectServer(Minecraft mc, Map<String, Object> p) {
        final String addrStr = MiniJson.getString(p, "address", "").trim();
        final String label = MiniJson.getString(p, "name", addrStr);
        final boolean isLan = MiniJson.getBoolean(p, "lan", false);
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
                if (mc.level != null) {
                    mc.disconnect(new TitleScreen());
                }
                ServerData data = new ServerData(label, addrStr, isLan ? ServerData.Type.LAN : ServerData.Type.OTHER);
                ConnectScreen.startConnecting(new TitleScreen(), mc, ServerAddress.parseString(addrStr), data, false, null);
            });
        }
        Map<String, Object> out = buildSessionMap(mc);
        out.put("connecting", addrStr);
        return new DispatchOutcome("session", out);
    }

    private DispatchOutcome handleSpawnFakePlayer(Minecraft mc, Map<String, Object> p) {
        final String name = MiniJson.getString(p, "name", "Kyro");
        final String role = MiniJson.getString(p, "role", "all_in_one");
        IntegratedServer srv = mc.getSingleplayerServer();
        if (srv == null) {
            if (mc.getConnection() != null) {
                mc.tell(() -> {
                    if (mc.getConnection() != null) {
                        mc.getConnection().sendCommand("myriad spawn " + name + " " + role);
                    }
                });
                Map<String, Object> out = new LinkedHashMap<>();
                out.put("ok", true);
                out.put("name", name);
                out.put("role", role);
                out.put("mode", "remote_server_command");
                return new DispatchOutcome("action_result", out);
            }
            Map<String, Object> err = new LinkedHashMap<>();
            err.put("ok", false);
            err.put("error", "FakePlayer spawning requires an active singleplayer integrated server or multiplayer server connection");
            return new DispatchOutcome("action_result", err);
        }
        double defX = 0.5;
        double defY = 64.0;
        double defZ = 0.5;
        float defYaw = 0f;
        if (mc.player != null) {
            double rad = Math.toRadians(mc.player.getYRot());
            double dist = MiniJson.getDouble(p, "distance", 4.0);
            defX = mc.player.getX() - Math.sin(rad) * dist;
            defY = mc.player.getY();
            defZ = mc.player.getZ() + Math.cos(rad) * dist;
            defYaw = (mc.player.getYRot() + 180f) % 360f;
        }
        final boolean explicitY = p.containsKey("y");
        final double fx = MiniJson.getDouble(p, "x", defX);
        final double fy = MiniJson.getDouble(p, "y", defY);
        final double fz = MiniJson.getDouble(p, "z", defZ);
        final float fyaw = (float) MiniJson.getDouble(p, "yaw", defYaw);
        final float fpitch = (float) MiniJson.getDouble(p, "pitch", 0.0);

        srv.execute(() -> {
            ServerLevel lvl = srv.overworld();
            if (mc.player != null) {
                ServerPlayer sp = srv.getPlayerList().getPlayer(mc.player.getUUID());
                if (sp != null) lvl = sp.serverLevel();
            }
            double spawnY = fy;
            if (!explicitY) {
                int sy = lvl.getHeight(net.minecraft.world.level.levelgen.Heightmap.Types.MOTION_BLOCKING_NO_LEAVES,
                        (int) Math.floor(fx), (int) Math.floor(fz));
                if (Math.abs(sy - fy) <= 12) {
                    spawnY = sy;
                }
            }
            VersionAdapter.spawnFakeBot(srv, lvl, name, role, fx, spawnY, fz, fyaw, fpitch);
        });

        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", true);
        out.put("name", name);
        out.put("role", role);
        out.put("x", fx);
        out.put("y", fy);
        out.put("z", fz);
        return new DispatchOutcome("action_result", out);
    }

    public static GameType parseGameType(String s) {
        String low = s == null ? "survival" : s.toLowerCase(Locale.ROOT);
        if ("creative".equals(low)) return GameType.CREATIVE;
        if ("adventure".equals(low)) return GameType.ADVENTURE;
        if ("spectator".equals(low)) return GameType.SPECTATOR;
        return GameType.SURVIVAL;
    }

    public static Difficulty parseDifficulty(String s) {
        String low = s == null ? "normal" : s.toLowerCase(Locale.ROOT);
        if ("peaceful".equals(low)) return Difficulty.PEACEFUL;
        if ("easy".equals(low)) return Difficulty.EASY;
        if ("hard".equals(low)) return Difficulty.HARD;
        return Difficulty.NORMAL;
    }
}
