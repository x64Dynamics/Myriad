package dev.myriad.plugins;

import static org.junit.jupiter.api.Assertions.*;

import dev.myriad.plugins.folia.FoliaPluginBridge;
import dev.myriad.shared.wire.WireTypes;
import org.junit.jupiter.api.Test;

public class FoliaPluginBridgeTest {
    @Test
    public void mapsFoliaRegionKeysAndSpawnsBots() {
        FoliaPluginBridge bridge = new FoliaPluginBridge();
        assertTrue(bridge.spawnFakePlayer("Kingo", new WireTypes.Vec3d(520, 64, -520)));
        assertEquals("1,-2", bridge.regionKeyFor(new WireTypes.BlockPos(520, 64, -520)));
    }
}
