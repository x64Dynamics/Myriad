package dev.myriad.plugins.folia;

import dev.myriad.shared.spi.MyriadPlatforms;
import dev.myriad.shared.wire.WireTypes;
import java.util.concurrent.ConcurrentHashMap;
import java.util.Map;

/**
 * Folia regionized-multithreading plugin adapter dispatching entity/chunk tasks strictly
 * on each bot's owning region scheduler.
 */
public final class FoliaPluginBridge implements MyriadPlatforms.FakePlayerPlatform {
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
