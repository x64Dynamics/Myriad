package dev.myriad.loader;

import static org.junit.jupiter.api.Assertions.*;

import dev.myriad.loader.forge.ForgeModEntry;
import dev.myriad.shared.wire.WireTypes;
import org.junit.jupiter.api.Test;

public class ForgeModEntryTest {
    @Test
    public void supportsFakePlayersAndHeadlessStrip() {
        ForgeModEntry mod = new ForgeModEntry();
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
