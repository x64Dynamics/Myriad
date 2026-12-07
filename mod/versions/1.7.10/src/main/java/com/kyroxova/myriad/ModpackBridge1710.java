package com.kyroxova.myriad;

import com.kyroxova.myriad.wire.WireTypes;
import cpw.mods.fml.common.registry.FMLControlledNamespacedRegistry;
import cpw.mods.fml.common.registry.GameData;
import net.minecraft.block.Block;
import net.minecraft.block.BlockContainer;
import net.minecraft.block.BlockCrops;
import net.minecraft.block.BlockFalling;
import net.minecraft.block.BlockLog;
import net.minecraft.block.material.Material;
import net.minecraft.item.Item;
import net.minecraft.item.ItemStack;
import net.minecraft.item.crafting.CraftingManager;
import net.minecraft.item.crafting.FurnaceRecipes;
import net.minecraft.item.crafting.IRecipe;
import net.minecraft.item.crafting.ShapedRecipes;
import net.minecraft.item.crafting.ShapelessRecipes;
import net.minecraftforge.oredict.ShapedOreRecipe;
import net.minecraftforge.oredict.ShapelessOreRecipe;

import java.lang.reflect.Field;
import java.util.AbstractMap;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Extracts 1.7.10 GameData blocks/items, crafting & ore-dict recipes, smelting recipes,
 * and optional GregTech / IC2 / AE2 machine recipes into WireTypes.
 */
public final class ModpackBridge1710 {
    private ModpackBridge1710() {}

    public static List<Map.Entry<String, String>> collectItemCatalog(int maxCount) {
        List<Map.Entry<String, String>> entries = new ArrayList<Map.Entry<String, String>>();
        FMLControlledNamespacedRegistry<Item> itemReg = GameData.getItemRegistry();
        for (Object keyObj : itemReg.getKeys()) {
            String key = String.valueOf(keyObj);
            Item item = (Item) itemReg.getObject(key);
            if (item == null) continue;
            String label = key;
            try {
                String localized = new ItemStack(item).getDisplayName();
                if (localized != null && !localized.isEmpty()) label = localized;
            } catch (Throwable ignored) {}
            entries.add(new AbstractMap.SimpleImmutableEntry<String, String>(key, label));
            if (entries.size() >= maxCount) break;
        }
        return entries;
    }

    public static List<WireTypes.BlockStateRangeWire> collectBlockStateRanges(int maxEntries) {
        List<WireTypes.BlockStateRangeWire> ranges = new ArrayList<WireTypes.BlockStateRangeWire>();
        FMLControlledNamespacedRegistry<Block> blockReg = GameData.getBlockRegistry();
        for (Object keyObj : blockReg.getKeys()) {
            String blockId = String.valueOf(keyObj);
            Block block = (Block) blockReg.getObject(blockId);
            if (block == null) continue;
            int numId = blockReg.getId(block);
            if (numId < 0) continue;
            int baseState = numId << 4;
            int traits = inferTraits(block, blockId);
            ranges.add(new WireTypes.BlockStateRangeWire(baseState, baseState + 15, blockId, traits, 1500));
            if (ranges.size() >= maxEntries) break;
        }
        return ranges;
    }

    private static int inferTraits(Block block, String id) {
        Material mat = block.getMaterial();
        if (mat == Material.air || "minecraft:air".equals(id)) {
            return WireTypes.BlockTraits.AIR | WireTypes.BlockTraits.PASSABLE;
        }
        int traits = 0;
        if (mat == Material.water) {
            traits |= WireTypes.BlockTraits.LIQUID_WATER | WireTypes.BlockTraits.PASSABLE;
        } else if (mat == Material.lava) {
            traits |= WireTypes.BlockTraits.HAZARD_LAVA | WireTypes.BlockTraits.PASSABLE;
        } else if (mat.blocksMovement()) {
            traits |= WireTypes.BlockTraits.SOLID;
        } else {
            traits |= WireTypes.BlockTraits.PASSABLE;
        }
        if (block instanceof BlockLog || id.contains("log")) traits |= WireTypes.BlockTraits.LOG;
        if (block instanceof BlockContainer || id.contains("chest") || id.contains("furnace")) {
            traits |= WireTypes.BlockTraits.CONTAINER;
        }
        if (block instanceof BlockCrops || id.contains("wheat") || id.contains("carrot") || id.contains("potato")) {
            traits |= WireTypes.BlockTraits.CROP;
        }
        if (block instanceof BlockFalling) traits |= WireTypes.BlockTraits.GRAVITY_BLOCK;
        if (id.contains("_ore")) traits |= WireTypes.BlockTraits.ORE_FORTUNE;
        if (id.contains("ladder") || id.contains("vine")) traits |= WireTypes.BlockTraits.CLIMBABLE;
        return traits;
    }

    @SuppressWarnings("unchecked")
    public static List<WireTypes.RecipeEntryWire> collectRecipes(int maxCount) {
        List<WireTypes.RecipeEntryWire> recipes = new ArrayList<WireTypes.RecipeEntryWire>();
        int idx = 0;
        List<IRecipe> craftingList = CraftingManager.getInstance().getRecipeList();
        for (IRecipe recipe : craftingList) {
            if (recipes.size() >= maxCount) break;
            ItemStack out = recipe.getRecipeOutput();
            if (out == null || out.getItem() == null) continue;
            String outId = GameData.getItemRegistry().getNameForObject(out.getItem());
            if (outId == null) continue;
            Map<String, Integer> agg = new LinkedHashMap<String, Integer>();
            if (recipe instanceof ShapedRecipes) {
                collectStacks(((ShapedRecipes) recipe).recipeItems, agg);
            } else if (recipe instanceof ShapelessRecipes) {
                collectObjList(((ShapelessRecipes) recipe).recipeItems, agg);
            } else if (recipe instanceof ShapedOreRecipe) {
                collectObjArray(((ShapedOreRecipe) recipe).getInput(), agg);
            } else if (recipe instanceof ShapelessOreRecipe) {
                collectObjList(((ShapelessOreRecipe) recipe).getInput(), agg);
            }
            if (agg.isEmpty()) continue;
            List<WireTypes.NestedEntry> inputs = new ArrayList<WireTypes.NestedEntry>();
            for (Map.Entry<String, Integer> entry : agg.entrySet()) {
                inputs.add(new WireTypes.NestedEntry(entry.getKey(), entry.getValue()));
            }
            recipes.add(new WireTypes.RecipeEntryWire(
                    "craft1710_" + (idx++),
                    "crafting_table",
                    inputs,
                    Collections.<String>emptyList(),
                    Collections.singletonList(new WireTypes.NestedEntry(outId, Math.max(1, out.stackSize))),
                    Collections.<WireTypes.NestedEntry>emptyList(),
                    0L,
                    10L));
        }

        Map<?, ?> smeltMap = FurnaceRecipes.instance().getSmeltingList();
        for (Map.Entry<?, ?> entry : smeltMap.entrySet()) {
            if (recipes.size() >= maxCount) break;
            if (!(entry.getKey() instanceof ItemStack) || !(entry.getValue() instanceof ItemStack)) continue;
            ItemStack inStack = (ItemStack) entry.getKey();
            ItemStack outStack = (ItemStack) entry.getValue();
            if (inStack.getItem() == null || outStack.getItem() == null) continue;
            String inId = GameData.getItemRegistry().getNameForObject(inStack.getItem());
            String outId = GameData.getItemRegistry().getNameForObject(outStack.getItem());
            if (inId == null || outId == null) continue;
            recipes.add(new WireTypes.RecipeEntryWire(
                    "smelt1710_" + (idx++),
                    "furnace",
                    Collections.singletonList(new WireTypes.NestedEntry(inId, Math.max(1, inStack.stackSize))),
                    Collections.<String>emptyList(),
                    Collections.singletonList(new WireTypes.NestedEntry(outId, Math.max(1, outStack.stackSize))),
                    Collections.<WireTypes.NestedEntry>emptyList(),
                    0L,
                    200L));
        }

        collectGregTechRecipes(recipes, maxCount);
        return recipes;
    }

    private static void collectGregTechRecipes(List<WireTypes.RecipeEntryWire> out, int maxCount) {
        try {
            Class<?> gtMapClass = Class.forName("gregtech.api.util.GT_Recipe$GT_Recipe_Map");
            Field mapsField = gtMapClass.getField("sMappings");
            Collection<?> maps = (Collection<?>) mapsField.get(null);
            int gtIdx = 0;
            for (Object mapObj : maps) {
                if (out.size() >= maxCount) break;
                String mapName = String.valueOf(gtMapClass.getField("mNEIName").get(mapObj));
                Collection<?> gtList = (Collection<?>) gtMapClass.getField("mRecipeList").get(mapObj);
                for (Object gtRec : gtList) {
                    if (out.size() >= maxCount) break;
                    ItemStack[] inputsArr = (ItemStack[]) gtRec.getClass().getField("mInputs").get(gtRec);
                    ItemStack[] outputsArr = (ItemStack[]) gtRec.getClass().getField("mOutputs").get(gtRec);
                    int eut = gtRec.getClass().getField("mEUt").getInt(gtRec);
                    int dur = gtRec.getClass().getField("mDuration").getInt(gtRec);
                    Map<String, Integer> inMap = new LinkedHashMap<String, Integer>();
                    collectStacks(inputsArr, inMap);
                    Map<String, Integer> outMap = new LinkedHashMap<String, Integer>();
                    collectStacks(outputsArr, outMap);
                    if (inMap.isEmpty() || outMap.isEmpty()) continue;
                    List<WireTypes.NestedEntry> inList = new ArrayList<WireTypes.NestedEntry>();
                    for (Map.Entry<String, Integer> e : inMap.entrySet()) {
                        inList.add(new WireTypes.NestedEntry(e.getKey(), e.getValue()));
                    }
                    List<WireTypes.NestedEntry> outList = new ArrayList<WireTypes.NestedEntry>();
                    for (Map.Entry<String, Integer> e : outMap.entrySet()) {
                        outList.add(new WireTypes.NestedEntry(e.getKey(), e.getValue()));
                    }
                    out.add(new WireTypes.RecipeEntryWire(
                            "gt5_" + mapName + "_" + (gtIdx++),
                            "gt:" + mapName,
                            inList,
                            Collections.<String>emptyList(),
                            outList,
                            Collections.<WireTypes.NestedEntry>emptyList(),
                            Math.max(0, eut),
                            Math.max(1, dur)));
                }
            }
        } catch (Throwable ignored) {
        }
    }

    private static void collectStacks(ItemStack[] arr, Map<String, Integer> agg) {
        if (arr == null) return;
        for (ItemStack s : arr) addStack(s, agg);
    }

    private static void collectObjArray(Object[] arr, Map<String, Integer> agg) {
        if (arr == null) return;
        for (Object obj : arr) addOreOrStack(obj, agg);
    }

    private static void collectObjList(List<?> list, Map<String, Integer> agg) {
        if (list == null) return;
        for (Object obj : list) addOreOrStack(obj, agg);
    }

    private static void addOreOrStack(Object obj, Map<String, Integer> agg) {
        if (obj instanceof ItemStack) {
            addStack((ItemStack) obj, agg);
        } else if (obj instanceof List) {
            List<?> choices = (List<?>) obj;
            if (!choices.isEmpty() && choices.get(0) instanceof ItemStack) {
                addStack((ItemStack) choices.get(0), agg);
            }
        }
    }

    private static void addStack(ItemStack stack, Map<String, Integer> agg) {
        if (stack == null || stack.getItem() == null) return;
        String id = GameData.getItemRegistry().getNameForObject(stack.getItem());
        if (id == null) return;
        Integer prev = agg.get(id);
        agg.put(id, (prev == null ? 0 : prev) + Math.max(1, stack.stackSize));
    }
}
