package dev.myriad;

import net.fabricmc.loader.api.FabricLoader;
import net.fabricmc.loader.api.ModContainer;
import net.minecraft.client.Minecraft;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Soft reflection bridge probing loaded Fabric mods, recipe viewer APIs (EMI, REI, JEI),
 * storage/tech mod integrations (AE2, Create, FTB Quests), and active server recipe counts.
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

    public static List<dev.myriad.wire.WireTypes.RecipeEntryWire> collectServerRecipes(
            net.minecraft.server.MinecraftServer server,
            int maxCount) {
        List<dev.myriad.wire.WireTypes.RecipeEntryWire> out = new ArrayList<>();
        for (net.minecraft.world.item.crafting.RecipeHolder<?> holder : server.getRecipeManager().getRecipes()) {
            net.minecraft.world.item.crafting.Recipe<?> recipe = holder.value();
            net.minecraft.world.item.ItemStack result = recipe.getResultItem(server.registryAccess());
            if (result.isEmpty()) continue;

            Map<String, Integer> aggInputs = new LinkedHashMap<>();
            for (net.minecraft.world.item.crafting.Ingredient ing : recipe.getIngredients()) {
                net.minecraft.world.item.ItemStack[] stacks = ing.getItems();
                if (stacks.length > 0 && !stacks[0].isEmpty()) {
                    String inId = net.minecraft.core.registries.BuiltInRegistries.ITEM
                            .getKey(stacks[0].getItem()).toString();
                    int cnt = Math.max(1, stacks[0].getCount());
                    aggInputs.merge(inId, cnt, Integer::sum);
                }
            }
            List<dev.myriad.wire.WireTypes.NestedEntry> inputs = new ArrayList<>();
            for (Map.Entry<String, Integer> e : aggInputs.entrySet()) {
                inputs.add(new dev.myriad.wire.WireTypes.NestedEntry(e.getKey(), e.getValue()));
            }
            List<dev.myriad.wire.WireTypes.NestedEntry> outputs = java.util.Collections.singletonList(
                    new dev.myriad.wire.WireTypes.NestedEntry(
                            net.minecraft.core.registries.BuiltInRegistries.ITEM
                                    .getKey(result.getItem()).toString(),
                            result.getCount()));
            String rawType = net.minecraft.core.registries.BuiltInRegistries.RECIPE_TYPE
                    .getKey(recipe.getType()).toString();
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
            out.add(new dev.myriad.wire.WireTypes.RecipeEntryWire(
                    holder.id().toString(),
                    machineType,
                    inputs,
                    java.util.Collections.emptyList(),
                    outputs,
                    java.util.Collections.emptyList(),
                    0L,
                    "furnace".equals(machineType) ? 200L : 10L));
            if (out.size() >= maxCount) break;
        }
        return out;
    }

    public static List<Map.Entry<String, String>> collectItemCatalog(int maxCount) {
        List<Map.Entry<String, String>> out = new ArrayList<>();
        for (net.minecraft.world.item.Item item : net.minecraft.core.registries.BuiltInRegistries.ITEM) {
            if (item == net.minecraft.world.item.Items.AIR) continue;
            String id = net.minecraft.core.registries.BuiltInRegistries.ITEM.getKey(item).toString();
            String name = item.getDefaultInstance().getHoverName().getString();
            out.add(new java.util.AbstractMap.SimpleImmutableEntry<>(id, name));
            if (out.size() >= maxCount) break;
        }
        return out;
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
