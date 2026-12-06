package dev.myriad.loader.fabric.live;

/**
 * Runtime gate controlled via -Dmyriad.headless=true or Dashboard settings ("headlessNoRender").
 * Short-circuits GameRenderer, LevelRenderer, and SoundManager via SpongePowered Mixins.
 */
public final class HeadlessRenderGate {
    public static volatile boolean HEADLESS_NO_RENDER = Boolean.getBoolean("myriad.headless");
    public static volatile boolean MUTE_AUDIO =
            Boolean.getBoolean("myriad.headless") || Boolean.getBoolean("myriad.muteAudio");

    private HeadlessRenderGate() {}

    public static boolean shouldSkipWorldRender() {
        return HEADLESS_NO_RENDER;
    }

    public static boolean shouldMuteAudio() {
        return MUTE_AUDIO;
    }
}
