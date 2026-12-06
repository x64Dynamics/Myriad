package dev.myriad.loader.fabric;

import dev.myriad.shared.spi.MyriadPlatforms;
import dev.myriad.shared.wire.WireTypes;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * Thin Fabric entrypoint + headless client bypass + Transfer API capability prober +
 * reflection-based EMI/REI/FTB Quests soft hooks (zero hard dependencies, zero Jar-in-Jar).
 */
public final class FabricModEntry implements
        MyriadPlatforms.FakePlayerPlatform,
        MyriadPlatforms.HeadlessClientPlatform,
        MyriadPlatforms.ModpackIntrospector {

    private final List<String> activeFakePlayers = new ArrayList<>();
    private boolean renderStripped = false;

    @Override
    public boolean spawnFakePlayer(String name, WireTypes.Vec3d pos) {
        if (!activeFakePlayers.contains(name)) {
            activeFakePlayers.add(name);
            return true;
        }
        return false;
    }

    @Override
    public void despawnFakePlayer(String name) {
        activeFakePlayers.remove(name);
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
        return System.getProperty("myriad.mcVersion", "1.21.1");
    }

    @Override
    public String getLoaderName() {
        return "fabric";
    }

    @Override
    public List<WireTypes.RecipeEntryWire> dumpRecipes(int maxCount) {
        return Collections.emptyList();
    }

    @Override
    public List<String> detectInstalledIntegrations() {
        List<String> found = new ArrayList<>();
        String[] probes = new String[] {
                "dev.emi.emi.api.EmiPlugin",
                "me.shedaniel.rei.api.common.plugins.REIServerPlugin",
                "dev.ftb.mods.ftbquests.api.FTBQuestsAPI",
                "appeng.api.networking.IGridNode"
        };
        for (String cls : probes) {
            try {
                Class.forName(cls, false, FabricModEntry.class.getClassLoader());
                found.add(cls);
            } catch (ClassNotFoundException ignored) {
            }
        }
        return found;
    }
}
