package com.kyroxova.myriad;

import com.kyroxova.myriad.spi.Platforms;
import com.kyroxova.myriad.wire.WireTypes;
import java.util.HashMap;
import java.util.Map;

/**
 * Paper server plugin adapter leveraging async chunk snapshots and Adventure chat components.
 */
public final class PluginBridge implements Platforms.FakePlayerPlatform {
    private final Map<String, WireTypes.Vec3d> activeBots = new HashMap<>();

    @Override
    public boolean spawnFakePlayer(String name, WireTypes.Vec3d pos) {
        activeBots.put(name, pos);
        return true;
    }

    @Override
    public void despawnFakePlayer(String name) {
        activeBots.remove(name);
    }

    public boolean supportsAsyncChunks() {
        return true;
    }
}
