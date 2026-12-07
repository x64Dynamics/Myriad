package com.kyroxova.myriad.client;

import com.kyroxova.myriad.RenderGate;
import com.kyroxova.myriad.wire.MiniJson;
import net.minecraft.client.CameraType;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.components.AbstractWidget;
import net.minecraft.client.gui.components.Button;
import net.minecraft.client.gui.components.EditBox;
import net.minecraft.client.gui.screens.ChatScreen;
import net.minecraft.client.gui.screens.ConnectScreen;
import net.minecraft.client.gui.screens.LevelLoadingScreen;
import net.minecraft.client.gui.screens.PauseScreen;
import net.minecraft.client.gui.screens.ReceivingLevelScreen;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.gui.screens.TitleScreen;
import net.minecraft.client.gui.screens.inventory.AbstractContainerScreen;
import net.minecraft.client.gui.screens.inventory.InventoryScreen;
import net.minecraft.client.gui.screens.multiplayer.JoinMultiplayerScreen;
import net.minecraft.client.gui.screens.options.OptionsScreen;
import net.minecraft.client.gui.screens.worldselection.SelectWorldScreen;
import net.minecraft.sounds.SoundSource;

import java.util.LinkedHashMap;
import java.util.Locale;
import java.util.Map;

/**
 * Client options synchronization, CameraType parsing, and GUI naming helpers.
 */
public final class ClientSettingsOps {
    private ClientSettingsOps() {}

    public static CameraType parseCameraType(String raw) {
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

    public static Map<String, Object> buildSettingsMap(Minecraft mc, FrameStreamer streamer) {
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

    public static void applySettings(Minecraft mc, FrameStreamer streamer, Map<String, Object> p) {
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

    public static String friendlyScreenName(Screen sc) {
        if (sc == null) return "InGameHUD";
        if (sc instanceof TitleScreen) return "TitleScreen";
        if (sc instanceof SelectWorldScreen) return "SelectWorldScreen";
        if (sc instanceof JoinMultiplayerScreen) return "JoinMultiplayerScreen";
        if (sc instanceof OptionsScreen) return "OptionsScreen";
        if (sc instanceof PauseScreen) return "PauseScreen";
        if (sc instanceof InventoryScreen) return "InventoryScreen";
        if (sc instanceof ChatScreen) return "ChatScreen";
        if (sc instanceof ConnectScreen) return "ConnectScreen";
        if (sc instanceof ReceivingLevelScreen) return "ReceivingLevelScreen";
        if (sc instanceof LevelLoadingScreen) return "LevelLoadingScreen";
        if (sc instanceof AbstractContainerScreen<?>) return "ContainerScreen";
        String title = sc.getTitle() != null ? sc.getTitle().getString() : "";
        return !title.isEmpty() ? title : sc.getClass().getSimpleName();
    }

    public static String friendlyWidgetClass(AbstractWidget w) {
        if (w instanceof EditBox) return "EditBox";
        if (w instanceof Button) return "Button";
        return "Widget";
    }
}
