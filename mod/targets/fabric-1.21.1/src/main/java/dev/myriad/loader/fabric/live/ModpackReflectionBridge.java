package dev.myriad.loader.fabric.live;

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
public final class ModpackReflectionBridge {
    private ModpackReflectionBridge() {}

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
        out.put("headless_no_render", HeadlessRenderGate.shouldSkipWorldRender());
        return out;
    }

    private static boolean classExists(String name) {
        try {
            Class.forName(name, false, ModpackReflectionBridge.class.getClassLoader());
            return true;
        } catch (ClassNotFoundException e) {
            return false;
        }
    }
}
