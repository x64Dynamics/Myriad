package dev.myriad;

import dev.myriad.spi.Platforms;

import dev.myriad.wire.WireTypes;
import java.util.Collections;
import java.util.HashMap;
import java.util.Map;

/**
 * Thin 1.7.10 legacy MCP adapter (GTNH target):
 * translates numeric blockId:meta + IInventory/ISidedInventory + GregTech MetaTileEntity metadata
 * into version-independent WireTypes for mod/shared/.
 */
public final class VersionAdapter implements Platforms.VersionBridge {
    private static final Map<Integer, String> LEGACY_ID_MAP = new HashMap<>();

    static {
        LEGACY_ID_MAP.put(0, "minecraft:air");
        LEGACY_ID_MAP.put(1, "minecraft:stone");
        LEGACY_ID_MAP.put(54, "minecraft:chest");
        LEGACY_ID_MAP.put(56, "minecraft:diamond_ore");
        LEGACY_ID_MAP.put(152, "minecraft:redstone_block");
    }

    public String getMinecraftVersion() {
        return "1.7.10";
    }

    public WireTypes.PaletteEntry mapLegacyBlock(int numericBlockId, int meta) {
        String id = LEGACY_ID_MAP.get(numericBlockId);
        if (id == null) {
            id = "legacy:block_" + numericBlockId + "_" + meta;
        }
        int traits = WireTypes.BlockTraits.SOLID;
        if (numericBlockId == 0) {
            traits = WireTypes.BlockTraits.AIR | WireTypes.BlockTraits.PASSABLE;
        } else if (numericBlockId == 54) {
            traits |= WireTypes.BlockTraits.CONTAINER;
        } else if (numericBlockId == 56) {
            traits |= WireTypes.BlockTraits.ORE_FORTUNE;
        }
        return new WireTypes.PaletteEntry(id, traits, numericBlockId == 0 ? 0L : 1500L);
    }

    public WireTypes.RecipeEntryWire mapGtnhRecipe(
            String id,
            String machineTier,
            String inItem,
            int inQty,
            String catalyst,
            String outItem,
            int outQty,
            int euPerTick,
            int ticks) {
        return new WireTypes.RecipeEntryWire(
                id,
                machineTier,
                Collections.singletonList(new WireTypes.NestedEntry(inItem, inQty)),
                catalyst == null ? Collections.<String>emptyList() : Collections.singletonList(catalyst),
                Collections.singletonList(new WireTypes.NestedEntry(outItem, outQty)),
                Collections.<WireTypes.NestedEntry>emptyList(),
                euPerTick,
                ticks);
    }
}
