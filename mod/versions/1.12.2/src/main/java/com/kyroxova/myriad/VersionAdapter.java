package com.kyroxova.myriad;

import com.kyroxova.myriad.spi.Platforms;

import com.kyroxova.myriad.wire.WireTypes;
import java.util.Arrays;
import java.util.List;

/**
 * Thin 1.12.2 Forge adapter mapping IBlockState properties and OreDictionary tags.
 */
public final class VersionAdapter implements Platforms.VersionBridge {
    public String getMinecraftVersion() {
        return "1.12.2";
    }

    public WireTypes.PaletteEntry mapBlockState(String registryName, int meta, float hardness) {
        int traits = WireTypes.BlockTraits.SOLID;
        if ("minecraft:air".equals(registryName)) {
            traits = WireTypes.BlockTraits.AIR | WireTypes.BlockTraits.PASSABLE;
        } else if (registryName.contains("chest") || registryName.contains("drawer")) {
            traits |= WireTypes.BlockTraits.CONTAINER;
        } else if (registryName.contains("ore")) {
            traits |= WireTypes.BlockTraits.ORE_FORTUNE;
        }
        return new WireTypes.PaletteEntry(
                registryName + "[meta=" + meta + "]", traits, Math.max(0L, (long) (hardness * 1000.0f)));
    }

    public List<String> mapOreDictEntries(String oreName) {
        if ("ingotIron".equals(oreName)) {
            return Arrays.asList("minecraft:iron_ingot", "thermalfoundation:material");
        }
        return Arrays.asList("oredict:" + oreName);
    }
}
