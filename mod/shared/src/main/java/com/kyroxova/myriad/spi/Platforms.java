package com.kyroxova.myriad.spi;

import com.kyroxova.myriad.qol.HudOverlayModel;
import com.kyroxova.myriad.wire.WireTypes;
import java.util.List;

/**
 * Narrow pure-Java-8 capability contracts implemented by version, loader, and plugin adapters.
 * Zero Minecraft, Forge, Fabric, NeoForge, or Bukkit types ever cross into mod/shared/.
 */
public final class Platforms {
    private Platforms() {}

    public interface VersionBridge {
        String getMinecraftVersion();

        default void onInitialize(String loader) {}

        default void onInitializeClient(String loader) {}
    }

    public static VersionBridge loadVersionBridge() {
        try {
            Class<?> cls = Class.forName("com.kyroxova.myriad.VersionAdapter");
            Object instance = cls.getDeclaredConstructor().newInstance();
            if (instance instanceof VersionBridge) {
                return (VersionBridge) instance;
            }
        } catch (Throwable ignored) {
        }
        return new VersionBridge() {
            @Override
            public String getMinecraftVersion() {
                return System.getProperty("myriad.mcVersion", "1.21.1");
            }
        };
    }

    public interface WorldPlatform {
        String getDimensionId();
        WireTypes.PaletteEntry getBlockAt(WireTypes.BlockPos pos);
        int getRedstonePowerAt(WireTypes.BlockPos pos);
        boolean hasLineOfSight(WireTypes.Vec3d eye, WireTypes.BlockPos target);
    }

    public interface BotBodyPlatform {
        String getBotId();
        String getBotName();
        WireTypes.Vec3d getPosition();
        WireTypes.Vec3d getVelocity();
        float getYaw();
        float getPitch();
        float getHealth();
        int getFoodLevel();
        int getSelectedHotbarSlot();
        void setLookAngles(float yaw, float pitch);
        void moveInput(float forward, float strafe, boolean jump, boolean sprint, boolean sneak);
        void selectHotbarSlot(int slot);
        boolean digBlock(WireTypes.BlockPos pos, WireTypes.BlockFace face);
        boolean placeBlock(WireTypes.BlockPos againstPos, WireTypes.BlockFace face, String expectedState);
        boolean interactFace(WireTypes.BlockPos pos, WireTypes.BlockFace face);
        void sendChat(String message);

        default boolean isFallFlying() {
            return false;
        }

        default boolean startElytraFlight(boolean boostWithRocket) {
            return false;
        }

        default void elytraSteer(float yaw, float pitch, boolean boostRocket) {
            setLookAngles(yaw, pitch);
            moveInput(1.0f, 0f, false, true, false);
        }

        default void jetpackThrust(float forward, float vertical, float yaw) {
            setLookAngles(yaw, 0f);
            moveInput(forward, 0f, vertical > 0f, true, false);
        }

        default void reportNavigationStall(WireTypes.BlockPos stuckAt, WireTypes.BlockPos target, String reason) {}
    }

    public interface ContainerPlatform {
        int getOpenContainerId();
        String getOpenContainerTitle();
        List<WireTypes.ItemStackWire> snapshotPlayerSlots();
        List<WireTypes.ItemStackWire> snapshotContainerSlots();
        void executeClick(int containerId, WireTypes.ContainerClickOp op);
    }

    public interface ModpackIntrospector {
        String getMinecraftVersion();
        String getLoaderName();
        List<WireTypes.RecipeEntryWire> dumpRecipes(int maxCount);
        List<String> detectInstalledIntegrations();
    }

    public interface FakePlayerPlatform {
        boolean spawnFakePlayer(String name, WireTypes.Vec3d pos);
        void despawnFakePlayer(String name);
    }

    public interface HeadlessClientPlatform {
        boolean isHeadlessRequested();
        void stripRenderingAndAudio();
    }

    public interface HumanClientPlatform {
        void renderHudOverlay(HudOverlayModel model);
    }
}
