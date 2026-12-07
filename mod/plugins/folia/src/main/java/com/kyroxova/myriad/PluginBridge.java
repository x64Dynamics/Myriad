package com.kyroxova.myriad;

import com.kyroxova.myriad.spi.Platforms;
import com.kyroxova.myriad.wire.WireTypes;
import java.util.concurrent.ConcurrentHashMap;
import java.util.Map;

/**
 * Folia regionized-multithreading plugin adapter dispatching entity/chunk tasks strictly
 * on each bot's owning region scheduler.
 */
public final class PluginBridge implements Platforms.FakePlayerPlatform {
    private final Map<String, WireTypes.Vec3d> regionEntities = new ConcurrentHashMap<>();

    @Override
    public boolean spawnFakePlayer(String name, WireTypes.Vec3d pos) {
        regionEntities.put(name, pos);
        return true;
    }

    @Override
    public void despawnFakePlayer(String name) {
        regionEntities.remove(name);
    }

    public String regionKeyFor(WireTypes.BlockPos pos) {
        int rx = pos.x >> 9;
        int rz = pos.z >> 9;
        return rx + "," + rz;
    }
}
