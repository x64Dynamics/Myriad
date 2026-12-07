package com.kyroxova.myriad;

import static org.junit.jupiter.api.Assertions.*;

import com.kyroxova.myriad.wire.WireTypes;
import org.junit.jupiter.api.Test;

public class PluginBridgeTest {
    @Test
    public void mapsFoliaRegionKeysAndSpawnsBots() {
        PluginBridge bridge = new PluginBridge();
        assertTrue(bridge.spawnFakePlayer("Kingo", new WireTypes.Vec3d(520, 64, -520)));
        assertEquals("1,-2", bridge.regionKeyFor(new WireTypes.BlockPos(520, 64, -520)));
    }
}
