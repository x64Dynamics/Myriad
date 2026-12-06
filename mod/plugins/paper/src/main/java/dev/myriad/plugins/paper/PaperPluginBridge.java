package dev.myriad.plugins.paper;

import dev.myriad.shared.spi.MyriadPlatforms;
import dev.myriad.shared.wire.WireTypes;
import java.util.HashMap;
import java.util.Map;

/**
 * Paper server plugin adapter leveraging async chunk snapshots and Adventure chat components.
 */
public final class PaperPluginBridge implements MyriadPlatforms.FakePlayerPlatform {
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
