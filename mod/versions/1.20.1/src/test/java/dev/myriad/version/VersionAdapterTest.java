package dev.myriad.version;

import static org.junit.jupiter.api.Assertions.*;

import dev.myriad.shared.wire.WireTypes;
import dev.myriad.version.VersionAdapter;
import java.util.Collections;
import org.junit.jupiter.api.Test;

public class VersionAdapterTest {
    @Test
    public void mapsCreateBeltWaystonesAndNestedBackpacks() {
        VersionAdapter a = new VersionAdapter();
        WireTypes.PaletteEntry belt = a.mapModdedBlockState("create:belt[facing=east]", 0.8f);
        assertTrue((belt.traits & WireTypes.BlockTraits.CREATE_BELT) != 0);
        WireTypes.PaletteEntry ws = a.mapModdedBlockState("waystones:waystone", 4.0f);
        assertTrue((ws.traits & WireTypes.BlockTraits.WAYSTONE) != 0);

        WireTypes.ItemStackWire bp = a.withNestedBackpackOrShulker(
                (short) 9,
                "sophisticatedbackpacks:diamond_backpack",
                Collections.singletonList(new WireTypes.NestedEntry("minecraft:torch", 64)));
        assertEquals(1, bp.nestedItems.size());
    }
}
