package dev.myriad.plugins.spigot;

import dev.myriad.shared.spi.MyriadPlatforms;
import dev.myriad.shared.wire.WireTypes;
import java.util.HashMap;
import java.util.Map;

/**
 * Spigot plugin adapter bridging Bukkit server worlds, chat events, and NPC/bot spawning
 * to mod/shared/ when a mod loader is not applicable.
 */
public final class SpigotPluginBridge implements MyriadPlatforms.FakePlayerPlatform {
    private final Map<String, WireTypes.Vec3d> activeNpcs = new HashMap<>();

    @Override
    public boolean spawnFakePlayer(String name, WireTypes.Vec3d pos) {
        activeNpcs.put(name, pos);
        return true;
    }

    @Override
    public void despawnFakePlayer(String name) {
        activeNpcs.remove(name);
    }

    public String getServerFlavor() {
        return "spigot";
    }

    public int activeNpcCount() {
        return activeNpcs.size();
    }
}
