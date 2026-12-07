package com.kyroxova.myriad;

import com.kyroxova.myriad.spi.Platforms;

import com.kyroxova.myriad.wire.WireTypes;

/**
 * Thin 1.16.5 Forge/Fabric adapter mapping flattened BlockState + modern Container menus.
 */
public final class VersionAdapter implements Platforms.VersionBridge {
    public String getMinecraftVersion() {
        return "1.16.5";
    }

    public WireTypes.PaletteEntry mapFlattenedState(String blockId, boolean air, boolean liquid, float destroyTime) {
        int traits = air
                ? (WireTypes.BlockTraits.AIR | WireTypes.BlockTraits.PASSABLE)
                : (liquid ? (WireTypes.BlockTraits.LIQUID_WATER | WireTypes.BlockTraits.PASSABLE) : WireTypes.BlockTraits.SOLID);
        if (blockId.contains("elevator")) {
            traits |= WireTypes.BlockTraits.ELEVATOR;
        }
        return new WireTypes.PaletteEntry(blockId, traits, (long) Math.max(0.0f, destroyTime * 1000.0f));
    }
}
