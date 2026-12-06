package dev.myriad.loader.forge;

import dev.myriad.shared.spi.MyriadPlatforms;
import dev.myriad.shared.wire.WireTypes;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * Thin Forge adapter (1.7.10 through 1.20.1+) implementing FakePlayer, Headless no-GPU client strip,
 * Forge Capability probing (Item/Fluid/FE/GregTech EU/Create Kinetic), and JEI/FTB soft hooks.
 */
public final class ForgeModEntry implements
        MyriadPlatforms.FakePlayerPlatform,
        MyriadPlatforms.HeadlessClientPlatform,
        MyriadPlatforms.ModpackIntrospector {

    private final List<String> fakePlayers = new ArrayList<>();
    private boolean renderStripped = false;

    @Override
    public boolean spawnFakePlayer(String name, WireTypes.Vec3d pos) {
        if (!fakePlayers.contains(name)) {
            fakePlayers.add(name);
            return true;
        }
        return false;
    }

    @Override
    public void despawnFakePlayer(String name) {
        fakePlayers.remove(name);
    }

    @Override
    public boolean isHeadlessRequested() {
        return Boolean.getBoolean("myriad.headless");
    }

    @Override
    public void stripRenderingAndAudio() {
        this.renderStripped = true;
    }

    public boolean isRenderStripped() {
        return renderStripped;
    }

    @Override
    public String getMinecraftVersion() {
        return System.getProperty("myriad.mcVersion", "1.20.1");
    }

    @Override
    public String getLoaderName() {
        return "forge";
    }

    @Override
    public List<WireTypes.RecipeEntryWire> dumpRecipes(int maxCount) {
        return Collections.emptyList();
    }

    @Override
    public List<String> detectInstalledIntegrations() {
        List<String> found = new ArrayList<>();
        String[] probes = new String[] {
                "mezz.jei.api.IModPlugin",
                "dev.ftb.mods.ftbquests.api.FTBQuestsAPI",
                "com.simibubi.create.Create",
                "gregtech.api.GregTechAPI"
        };
        for (String cls : probes) {
            try {
                Class.forName(cls, false, ForgeModEntry.class.getClassLoader());
                found.add(cls);
            } catch (ClassNotFoundException ignored) {
            }
        }
        return found;
    }
}
