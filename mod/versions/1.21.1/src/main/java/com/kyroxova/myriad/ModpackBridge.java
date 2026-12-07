package com.kyroxova.myriad;

import com.kyroxova.myriad.wire.WireTypes;
import net.fabricmc.loader.api.FabricLoader;
import net.fabricmc.loader.api.ModContainer;
import net.minecraft.client.Minecraft;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.MinecraftServer;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.crafting.Ingredient;
import net.minecraft.world.item.crafting.Recipe;
import net.minecraft.world.item.crafting.RecipeHolder;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.CropBlock;
import net.minecraft.world.level.block.state.BlockState;

import java.util.AbstractMap;
import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Reflection and registry bridge for loaded Fabric mods, recipes, item catalog, and block states.
 */
public final class ModpackBridge {
    private ModpackBridge() {}

    public static Map<String, Object> inspectEnvironment(Minecraft mc) {
        Map<String, Object> out = new LinkedHashMap<>();
        List<String> mods = new ArrayList<>();
        for (ModContainer c : FabricLoader.getInstance().getAllMods()) {
            String id = c.getMetadata().getId();
            if (!id.startsWith("fabric-") && !"java".equals(id)) {
                mods.add(id + "@" + c.getMetadata().getVersion().getFriendlyString());
            }
        }
        out.put("mods", mods);
        out.put("mod_count", FabricLoader.getInstance().getAllMods().size());

        Map<String, Boolean> integrations = new LinkedHashMap<>();
        integrations.put("emi", classExists("dev.emi.emi.api.EmiApi"));
        integrations.put("rei", classExists("me.shedaniel.rei.api.client.registry.entry.EntryRegistry"));
        integrations.put("jei", classExists("mezz.jei.api.IModPlugin"));
        integrations.put("ae2", classExists("appeng.api.networking.IGrid"));
        integrations.put("ftbquests", classExists("dev.ftb.mods.ftbquests.api.FTBQuestsAPI"));
        integrations.put("create", classExists("com.simibubi.create.Create"));
        out.put("integrations", integrations);

        int recipeCount = 0;
        if (mc.level != null) {
            recipeCount = mc.level.getRecipeManager().getRecipes().size();
        } else if (mc.getSingleplayerServer() != null) {
            recipeCount = mc.getSingleplayerServer().getRecipeManager().getRecipes().size();
        }
        out.put("recipe_count", recipeCount);
        out.put("headless_no_render", RenderGate.shouldSkipWorldRender());
        return out;
    }

    public static List<WireTypes.RecipeEntryWire> collectServerRecipes(MinecraftServer server, int maxCount) {
        List<WireTypes.RecipeEntryWire> out = new ArrayList<>();
        for (RecipeHolder<?> holder : server.getRecipeManager().getRecipes()) {
            Recipe<?> recipe = holder.value();
            ItemStack result = recipe.getResultItem(server.registryAccess());
            if (result.isEmpty()) continue;

            Map<String, Integer> aggInputs = new LinkedHashMap<>();
            for (Ingredient ing : recipe.getIngredients()) {
                ItemStack[] stacks = ing.getItems();
                if (stacks.length > 0 && !stacks[0].isEmpty()) {
                    String inId = BuiltInRegistries.ITEM.getKey(stacks[0].getItem()).toString();
                    int cnt = Math.max(1, stacks[0].getCount());
                    aggInputs.merge(inId, cnt, Integer::sum);
                }
            }
            List<WireTypes.NestedEntry> inputs = new ArrayList<>();
            for (Map.Entry<String, Integer> e : aggInputs.entrySet()) {
                inputs.add(new WireTypes.NestedEntry(e.getKey(), e.getValue()));
            }
            List<WireTypes.NestedEntry> outputs = Collections.singletonList(
                    new WireTypes.NestedEntry(
                            BuiltInRegistries.ITEM.getKey(result.getItem()).toString(),
                            result.getCount()));
            String rawType = BuiltInRegistries.RECIPE_TYPE.getKey(recipe.getType()).toString();
            String machineType;
            if ("minecraft:crafting".equals(rawType)) {
                machineType = "crafting_table";
            } else if ("minecraft:smelting".equals(rawType)
                    || "minecraft:blasting".equals(rawType)
                    || "minecraft:smoking".equals(rawType)) {
                machineType = "furnace";
            } else {
                machineType = rawType;
            }
            out.add(new WireTypes.RecipeEntryWire(
                    holder.id().toString(),
                    machineType,
                    inputs,
                    Collections.emptyList(),
                    outputs,
                    Collections.emptyList(),
                    0L,
                    "furnace".equals(machineType) ? 200L : 10L));
            if (out.size() >= maxCount) break;
        }
        return out;
    }

    public static List<Map.Entry<String, String>> collectItemCatalog(int maxCount) {
        List<Map.Entry<String, String>> out = new ArrayList<>();
        for (Item item : BuiltInRegistries.ITEM) {
            if (item == Items.AIR) continue;
            String id = BuiltInRegistries.ITEM.getKey(item).toString();
            String name = item.getDefaultInstance().getHoverName().getString();
            out.add(new AbstractMap.SimpleImmutableEntry<>(id, name));
            if (out.size() >= maxCount) break;
        }
        return out;
    }

    public static List<WireTypes.BlockStateRangeWire> collectBlockStateRanges(int maxEntries) {
        List<WireTypes.BlockStateRangeWire> ranges = new ArrayList<>();
        int totalStates = Block.BLOCK_STATE_REGISTRY.size();
        String curId = null;
        int startId = -1;
        int lastId = -1;
        int curTraits = 0;
        int curHardness = 0;

        for (int sid = 0; sid < totalStates; sid++) {
            BlockState st = Block.BLOCK_STATE_REGISTRY.byId(sid);
            if (st == null) break;
            Block b = st.getBlock();
            String id = BuiltInRegistries.BLOCK.getKey(b).toString();
            int traits = inferStateTraits(st, b, id);
            float ds = st.getDestroySpeed(EmptyBlockGetter.INSTANCE, BlockPos.ZERO);
            int hard = ds < 0f ? -1 : Math.round(ds * 1000f);
            if (id.equals(curId) && traits == curTraits && hard == curHardness && sid == lastId + 1) {
                lastId = sid;
            } else {
                if (curId != null) {
                    ranges.add(new WireTypes.BlockStateRangeWire(startId, lastId, curId, curTraits, curHardness));
                    if (ranges.size() >= maxEntries) return ranges;
                }
                curId = id;
                startId = sid;
                lastId = sid;
                curTraits = traits;
                curHardness = hard;
            }
        }
        if (curId != null && ranges.size() < maxEntries) {
            ranges.add(new WireTypes.BlockStateRangeWire(startId, lastId, curId, curTraits, curHardness));
        }
        return ranges;
    }

    private static int inferStateTraits(BlockState st, Block b, String id) {
        if (st.isAir()) {
            return WireTypes.BlockTraits.AIR | WireTypes.BlockTraits.PASSABLE;
        }
        int t = 0;
        if (b == Blocks.WATER) {
            t |= WireTypes.BlockTraits.LIQUID_WATER | WireTypes.BlockTraits.PASSABLE;
        } else if (b == Blocks.LAVA) {
            t |= WireTypes.BlockTraits.HAZARD_LAVA;
        } else if (!st.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO).isEmpty()) {
            t |= WireTypes.BlockTraits.SOLID;
        } else {
            t |= WireTypes.BlockTraits.PASSABLE;
        }
        if (b == Blocks.LADDER || b == Blocks.VINE) t |= WireTypes.BlockTraits.CLIMBABLE;
        if (id.contains("chest") || id.contains("barrel") || id.contains("furnace") || id.contains("shulker_box")) {
            t |= WireTypes.BlockTraits.CONTAINER;
        }
        if (id.endsWith("_ore") || id.contains("ancient_debris")) t |= WireTypes.BlockTraits.ORE_FORTUNE;
        if (b instanceof CropBlock) t |= WireTypes.BlockTraits.CROP;
        return t;
    }

    private static boolean classExists(String name) {
        try {
            Class.forName(name, false, ModpackBridge.class.getClassLoader());
            return true;
        } catch (ClassNotFoundException e) {
            return false;
        }
    }
}
