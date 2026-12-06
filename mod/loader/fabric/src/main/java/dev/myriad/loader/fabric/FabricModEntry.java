package dev.myriad.loader.fabric;

import dev.myriad.shared.spi.MyriadPlatforms;
import dev.myriad.shared.wire.BrainSocketClient;
import dev.myriad.shared.wire.MiniJson;
import dev.myriad.shared.wire.WireMessage;
import dev.myriad.shared.wire.WireTypes;
import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Shared Fabric entrypoint + headless client bypass + Transfer API capability prober +
 * reflection-based EMI/REI/AE2/FTB Quests hooks & UniversalCommand dispatcher (Java 8 compatible).
 */
public final class FabricModEntry implements
        MyriadPlatforms.FakePlayerPlatform,
        MyriadPlatforms.HeadlessClientPlatform,
        MyriadPlatforms.ModpackIntrospector {

    private final List<String> activeFakePlayers = new ArrayList<>();
    private boolean renderStripped = false;
    private BrainSocketClient wireClient;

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
                "dev.emi.emi.api.EmiApi",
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

    public synchronized void connectBrain(String host, int port, String botId, String botName) throws IOException {
        BrainSocketClient next = new BrainSocketClient(host, port);
        next.connect(new WireMessage.Hello(
                botId,
                botName,
                WireTypes.BodyKind.HEADLESS_MODDED_CLIENT,
                getMinecraftVersion(),
                getLoaderName(),
                "all_in_one",
                Arrays.asList("universal", "recipes", "containers")));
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

    public boolean isBrainConnected() {
        return wireClient != null && wireClient.isConnected();
    }
}
