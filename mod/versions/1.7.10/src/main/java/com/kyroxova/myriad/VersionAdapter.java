package com.kyroxova.myriad;

import com.kyroxova.myriad.spi.Platforms;
import com.kyroxova.myriad.wire.WireTypes;
import cpw.mods.fml.common.FMLCommonHandler;
import net.minecraftforge.common.MinecraftForge;

import java.util.Collections;
import java.util.HashMap;
import java.util.Map;

/**
 * Forge 1.7.10 adapter handling FML lifecycle registration and legacy block/GTNH mappings.
 */
public final class VersionAdapter implements Platforms.VersionBridge {
    private static final Map<Integer, String> LEGACY_BLOCK_IDS = new HashMap<Integer, String>();

    static {
        LEGACY_BLOCK_IDS.put(0, "minecraft:air");
        LEGACY_BLOCK_IDS.put(1, "minecraft:stone");
        LEGACY_BLOCK_IDS.put(14, "minecraft:gold_ore");
        LEGACY_BLOCK_IDS.put(15, "minecraft:iron_ore");
        LEGACY_BLOCK_IDS.put(16, "minecraft:coal_ore");
        LEGACY_BLOCK_IDS.put(17, "minecraft:log");
        LEGACY_BLOCK_IDS.put(54, "minecraft:chest");
        LEGACY_BLOCK_IDS.put(56, "minecraft:diamond_ore");
        LEGACY_BLOCK_IDS.put(58, "minecraft:crafting_table");
        LEGACY_BLOCK_IDS.put(61, "minecraft:furnace");
        LEGACY_BLOCK_IDS.put(152, "minecraft:redstone_block");
    }

    @Override
    public String getMinecraftVersion() {
        return "1.7.10";
    }

    @Override
    public void onInitialize(String loader) {
        ServerCoordinator1710 coordinator = ServerCoordinator1710.instance();
        FMLCommonHandler.instance().bus().register(coordinator);
        MinecraftForge.EVENT_BUS.register(coordinator);
    }

    @Override
    public void onInitializeClient(String loader) {
        ClientSession1710 clientBridge = ClientSession1710.instance();
        FMLCommonHandler.instance().bus().register(clientBridge);
    }

    public WireTypes.PaletteEntry mapLegacyBlock(int numericBlockId, int meta) {
        String id = LEGACY_BLOCK_IDS.get(numericBlockId);
        if (id == null) {
            id = "legacy:block_" + numericBlockId + "_" + meta;
        }
        int traits = WireTypes.BlockTraits.SOLID;
        if (numericBlockId == 0) {
            traits = WireTypes.BlockTraits.AIR | WireTypes.BlockTraits.PASSABLE;
        } else if (numericBlockId == 54) {
            traits |= WireTypes.BlockTraits.CONTAINER;
        } else if (numericBlockId == 56 || numericBlockId == 14 || numericBlockId == 15 || numericBlockId == 16) {
            traits |= WireTypes.BlockTraits.ORE_FORTUNE;
        } else if (numericBlockId == 17) {
            traits |= WireTypes.BlockTraits.LOG;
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
