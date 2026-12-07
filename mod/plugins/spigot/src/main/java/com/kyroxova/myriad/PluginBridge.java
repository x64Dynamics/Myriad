package com.kyroxova.myriad;

import com.kyroxova.myriad.spi.Platforms;
import com.kyroxova.myriad.wire.WireTypes;
import java.util.HashMap;
import java.util.Map;

/**
 * Spigot plugin adapter bridging Bukkit server worlds and NPC state to shared SPI.
 */
public final class PluginBridge implements Platforms.FakePlayerPlatform {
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
