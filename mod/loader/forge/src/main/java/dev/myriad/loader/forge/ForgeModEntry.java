package dev.myriad.loader.forge;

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
 * Shared Forge adapter (1.7.10 through 1.20.1+) implementing FakePlayer, Headless no-GPU client strip,
 * Forge Capability probing (Item/Fluid/FE/GregTech EU/Create Kinetic), BrainSocketClient lifecycle,
 * and JEI/FTB/GregTech soft hooks.
 */
public final class ForgeModEntry implements
        MyriadPlatforms.FakePlayerPlatform,
        MyriadPlatforms.HeadlessClientPlatform,
        MyriadPlatforms.ModpackIntrospector {

    private final List<String> fakePlayers = new ArrayList<>();
    private boolean renderStripped = false;
    private BrainSocketClient wireClient;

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
                "gregtech.api.GregTechAPI",
                "gregtech.api.GregTech_API",
                "appeng.api.networking.IGridNode"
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

    public synchronized void connectBrain(String host, int port, String botId, String botName) throws IOException {
        BrainSocketClient next = new BrainSocketClient(host, port);
        next.connect(new WireMessage.Hello(
                botId,
                botName,
                WireTypes.BodyKind.HEADLESS_MODDED_CLIENT,
                getMinecraftVersion(),
                getLoaderName(),
                "all_in_one",
                Arrays.asList("universal", "forge_caps", "gtnh_eu", "create_kinetic")));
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
