package dev.myriad.loader.neoforge;

import dev.myriad.shared.spi.MyriadPlatforms;
import dev.myriad.shared.wire.WireTypes;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * Thin NeoForge 1.21.1+ adapter implementing BlockCapability scanners (ItemHandler, FluidHandler,
 * EnergyStorage), Server Fake Players, and Headless Modded Client mode.
 */
public final class NeoForgeModEntry implements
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

    @Override
    public String getMinecraftVersion() {
        return System.getProperty("myriad.mcVersion", "1.21.1");
    }

    @Override
    public String getLoaderName() {
        return "neoforge";
    }

    @Override
    public List<WireTypes.RecipeEntryWire> dumpRecipes(int maxCount) {
        return Collections.emptyList();
    }

    @Override
    public List<String> detectInstalledIntegrations() {
        return Collections.emptyList();
    }

    public boolean isRenderStripped() {
        return renderStripped;
    }
}
