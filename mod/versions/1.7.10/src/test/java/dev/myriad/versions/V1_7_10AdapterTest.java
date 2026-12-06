package dev.myriad.versions;

import static org.junit.jupiter.api.Assertions.*;

import dev.myriad.shared.wire.WireTypes;
import dev.myriad.versions.v1_7_10.V1_7_10Adapter;
import org.junit.jupiter.api.Test;

public class V1_7_10AdapterTest {
    @Test
    public void mapsLegacyNumericBlocksAndGtnhRecipes() {
        V1_7_10Adapter a = new V1_7_10Adapter();
        WireTypes.PaletteEntry ore = a.mapLegacyBlock(56, 0);
        assertEquals("minecraft:diamond_ore", ore.blockId);
        assertTrue((ore.traits & WireTypes.BlockTraits.ORE_FORTUNE) != 0);

        WireTypes.RecipeEntryWire r = a.mapGtnhRecipe(
                "gt:plate", "gt:bender", "gt:steel_ingot", 1, "gt:program_1", "gt:steel_plate", 1, 24, 60);
        assertEquals("gt:bender", r.machineType);
        assertEquals(24L, r.energyPerTick);
    }
}
