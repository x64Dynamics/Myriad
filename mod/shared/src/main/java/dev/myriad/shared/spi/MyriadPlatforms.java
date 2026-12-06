package dev.myriad.shared.spi;

import dev.myriad.shared.qol.HudOverlayModel;
import dev.myriad.shared.wire.WireTypes;
import java.util.List;

/**
 * Narrow pure-Java-8 capability contracts implemented by version/loader/plugin adapters.
 * Zero Minecraft, Forge, Fabric, NeoForge, or Bukkit types ever cross into mod/shared/.
 */
public final class MyriadPlatforms {
    private MyriadPlatforms() {}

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
