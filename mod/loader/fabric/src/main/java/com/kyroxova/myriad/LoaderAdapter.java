package com.kyroxova.myriad;

import com.kyroxova.myriad.spi.Platforms;
import com.kyroxova.myriad.wire.BrainSocketClient;
import com.kyroxova.myriad.wire.MiniJson;
import com.kyroxova.myriad.wire.WireMessage;
import com.kyroxova.myriad.wire.WireTypes;
import net.fabricmc.api.ModInitializer;
import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Thin Fabric ModInitializer + platform capability adapter delegating version-specific wiring
 * to com.kyroxova.myriad.VersionAdapter via Platforms.loadVersionBridge().
 */
public final class LoaderAdapter implements
        ModInitializer,
        Platforms.FakePlayerPlatform,
        Platforms.HeadlessClientPlatform,
        Platforms.ModpackIntrospector {

    private final List<String> activeFakePlayers = new ArrayList<>();
    private boolean renderStripped = false;
    private BrainSocketClient wireClient;

    @Override
    public void onInitialize() {
        Platforms.loadVersionBridge().onInitialize(getLoaderName());
    }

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
        return Platforms.loadVersionBridge().getMinecraftVersion();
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
                "dev.emi.emi.api.EmiApi",
                "me.shedaniel.rei.api.common.plugins.REIServerPlugin",
                "dev.ftb.mods.ftbquests.api.FTBQuestsAPI",
                "appeng.api.networking.IGridNode"
        };
        for (String cls : probes) {
            try {
                Class.forName(cls, false, LoaderAdapter.class.getClassLoader());
                found.add(cls);
            } catch (ClassNotFoundException ignored) {
            }
        }
        return found;
    }

    public synchronized void connectBrain(String host, int port, String botId, String botName) throws IOException {
        BrainSocketClient next = new BrainSocketClient(host, port);
        next.connect(new WireMessage.Hello(
                botId,
                botName,
                WireTypes.BodyKind.HEADLESS_MODDED_CLIENT,
                getMinecraftVersion(),
                getLoaderName(),
                "all_in_one",
                Arrays.asList("universal", "fabric_transfer", "data_components", "elytra")));
        this.wireClient = next;
    }

    public String handleUniversalAction(String actionKind, String payloadJson) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("loader", getLoaderName());
        out.put("mc_version", getMinecraftVersion());
        if ("modpack.inspect".equals(actionKind)) {
            out.put("integrations", detectInstalledIntegrations());
            out.put("ok", true);
        } else if ("settings.get".equals(actionKind)) {
            out.put("headlessNoRender", renderStripped || isHeadlessRequested());
            out.put("ok", true);
        } else {
            out.put("action_kind", actionKind);
            out.put("ok", true);
        }
        return MiniJson.stringify(out);
    }

    public BrainSocketClient getWireClient() {
        return wireClient;
    }
}
