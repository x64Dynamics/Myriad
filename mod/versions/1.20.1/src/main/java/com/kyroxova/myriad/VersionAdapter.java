package com.kyroxova.myriad;

import com.kyroxova.myriad.spi.Platforms;

import com.kyroxova.myriad.wire.WireTypes;
import java.util.Collections;
import java.util.List;

/**
 * Thin 1.20.1 Forge/Fabric adapter supporting Create belts/shafts, Waystones, Mekanism, AE2, and Shulker NBT.
 */
public final class VersionAdapter implements Platforms.VersionBridge {
    public String getMinecraftVersion() {
        return "1.20.1";
    }

    public WireTypes.PaletteEntry mapModdedBlockState(String fullStateString, float destroySpeed) {
        int traits = WireTypes.BlockTraits.SOLID;
        if (fullStateString.startsWith("minecraft:air") || fullStateString.startsWith("minecraft:cave_air")) {
            traits = WireTypes.BlockTraits.AIR | WireTypes.BlockTraits.PASSABLE;
        } else if (fullStateString.startsWith("create:belt")) {
            traits |= WireTypes.BlockTraits.CREATE_BELT;
        } else if (fullStateString.contains("waystone")) {
            traits |= WireTypes.BlockTraits.WAYSTONE;
        } else if (fullStateString.contains("elevator")) {
            traits |= WireTypes.BlockTraits.ELEVATOR;
        } else if (fullStateString.contains("chest") || fullStateString.contains("barrel") || fullStateString.contains("drawer")) {
            traits |= WireTypes.BlockTraits.CONTAINER;
        } else if (fullStateString.contains("mekanism:") || fullStateString.contains("create:") || fullStateString.contains("ae2:")) {
            traits |= WireTypes.BlockTraits.MACHINE;
        }
        return new WireTypes.PaletteEntry(fullStateString, traits, (long) Math.max(0.0f, destroySpeed * 1000.0f));
    }

    public WireTypes.ItemStackWire withNestedBackpackOrShulker(
            short slot,
            String itemId,
            List<WireTypes.NestedEntry> contents) {
        return new WireTypes.ItemStackWire(
                slot, itemId, 1, 1, 0, 0, "storage",
                Collections.<WireTypes.EnchantEntry>emptyList(), contents);
    }
}
