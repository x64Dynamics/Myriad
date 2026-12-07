package com.kyroxova.myriad;

import static org.junit.jupiter.api.Assertions.*;

import com.kyroxova.myriad.wire.WireTypes;
import org.junit.jupiter.api.Test;

public class LoaderAdapterTest {
    @Test
    public void supportsFakePlayersAndHeadlessStrip() {
        LoaderAdapter mod = new LoaderAdapter();
        assertEquals("forge", mod.getLoaderName());
        assertTrue(mod.spawnFakePlayer("Kyro", new WireTypes.Vec3d(0, 64, 0)));
        assertFalse(mod.spawnFakePlayer("Kyro", new WireTypes.Vec3d(0, 64, 0)));
        mod.stripRenderingAndAudio();
        assertTrue(mod.isRenderStripped());
        String modpackJson = mod.handleUniversalAction("modpack.inspect", "{}");
        assertTrue(modpackJson.contains("\"ok\":true"));
        assertTrue(mod.handleUniversalAction("settings.get", "{}").contains("\"headlessNoRender\":true"));
    }
}
