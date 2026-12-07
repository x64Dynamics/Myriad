package com.kyroxova.myriad.client;

import com.kyroxova.myriad.VersionAdapter;
import com.kyroxova.myriad.wire.MiniJson;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ServerData;
import net.minecraft.client.server.IntegratedServer;
import net.minecraft.client.server.LanServer;
import net.minecraft.client.server.LanServerDetection;
import net.minecraft.util.HttpUtil;
import net.minecraft.world.Difficulty;
import net.minecraft.world.level.GameRules;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.LevelSettings;
import net.minecraft.world.level.WorldDataConfiguration;
import net.minecraft.world.level.levelgen.WorldOptions;
import net.minecraft.world.level.levelgen.presets.WorldPresets;
import net.minecraft.world.level.storage.LevelStorageSource;
import net.minecraft.world.level.storage.LevelSummary;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * Handles client session metadata, singleplayer world management, Open-to-LAN, and UDP LAN discovery.
 */
public final class ClientWorldOps {
    private final LanServerDetection.LanServerList lanList = new LanServerDetection.LanServerList();
    private final List<Map<String, Object>> discoveredLanCache = new ArrayList<>();
    private LanServerDetection.LanServerDetector lanDetector;

    public ClientWorldOps() {
        try {
            lanDetector = new LanServerDetection.LanServerDetector(lanList);
            lanDetector.start();
        } catch (Exception e) {
            VersionAdapter.LOGGER.warn("Client LAN detector failed to start: {}", e.getMessage());
        }
    }

    public void tickDiscovery() {
        List<LanServer> dirty = lanList.takeDirtyServers();
        if (dirty != null && !dirty.isEmpty()) {
            discoveredLanCache.clear();
            for (LanServer srv : dirty) {
                Map<String, Object> m = new LinkedHashMap<>();
                m.put("motd", srv.getMotd());
                m.put("address", srv.getAddress());
                discoveredLanCache.add(m);
            }
        }
    }

    public Map<String, Object> buildSessionMap(Minecraft mc) {
        Map<String, Object> s = new LinkedHashMap<>();
        IntegratedServer srv = mc.getSingleplayerServer();
        s.put("in_world", mc.level != null);
        s.put("is_singleplayer", mc.hasSingleplayerServer());
        s.put("overlay_active", mc.getOverlay() != null);
        s.put("screen_class", ClientSettingsOps.friendlyScreenName(mc.screen));
        s.put("lan_published", srv != null && srv.isPublished());
        s.put("lan_port", srv != null && srv.isPublished() ? srv.getPort() : 0);
        s.put("lan_motd", srv != null ? srv.getMotd() : "");
        s.put("online_mode", srv != null && srv.usesAuthentication());
        ServerData cur = mc.getCurrentServer();
        s.put("remote_server", cur != null ? cur.ip : "");
        s.put("remote_name", cur != null ? cur.name : "");
        s.put("active_agents", VersionAdapter.listBotNames());
        return s;
    }

    public Map<String, Object> buildWorldsMap(Minecraft mc) {
        List<Map<String, Object>> worlds = new ArrayList<>();
        try {
            LevelStorageSource src = mc.getLevelSource();
            LevelStorageSource.LevelCandidates candidates = src.findLevelCandidates();
            List<LevelSummary> summaries = src.loadLevelSummaries(candidates).join();
            for (LevelSummary ls : summaries) {
                Map<String, Object> w = new LinkedHashMap<>();
                w.put("id", ls.getLevelId());
                w.put("name", ls.getLevelName());
                w.put("gameMode", ls.getGameMode().getName());
                w.put("lastPlayed", ls.getLastPlayed());
                w.put("hardcore", ls.isHardcore());
                worlds.add(w);
            }
        } catch (Exception ignored) {
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("worlds", worlds);
        return out;
    }

    public Map<String, Object> buildLanMap() {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("servers", discoveredLanCache);
        return out;
    }

    public Map<String, Object> handleCreateWorld(Minecraft mc, Map<String, Object> p) {
        final String name = MiniJson.getString(p, "name", "Myriad World");
        String baseFolder = name.replaceAll("[^a-zA-Z0-9_-]", "_");
        if (baseFolder.isEmpty()) baseFolder = "myriad_world";
        Path savesDir = mc.getLevelSource().getBaseDir();
        String candidate = baseFolder;
        int suffix = 1;
        while (Files.exists(savesDir.resolve(candidate))) {
            candidate = baseFolder + "_" + suffix++;
        }
        final String folderName = candidate;

        final GameType gt = parseGameType(MiniJson.getString(p, "gameMode", "survival"));
        final Difficulty diff = parseDifficulty(MiniJson.getString(p, "difficulty", "normal"));
        final boolean cheats = MiniJson.getBoolean(p, "allowCommands", true);
        final boolean structures = MiniJson.getBoolean(p, "structures", true);
        String seedStr = MiniJson.getString(p, "seed", "");
        final long seed = seedStr.trim().isEmpty()
                ? WorldOptions.randomSeed()
                : WorldOptions.parseSeed(seedStr).orElse((long) seedStr.hashCode());

        final LevelSettings settings = new LevelSettings(
                name, gt, false, diff, cheats, new GameRules(), WorldDataConfiguration.DEFAULT);
        final WorldOptions options = new WorldOptions(seed, structures, false);

        mc.tell(() -> mc.createWorldOpenFlows().createFreshLevel(
                folderName, settings, options, WorldPresets::createNormalWorldDimensions, mc.screen));

        Map<String, Object> out = buildSessionMap(mc);
        out.put("creating", true);
        out.put("folder", folderName);
        out.put("name", name);
        return out;
    }

    public Map<String, Object> handleOpenToLan(Minecraft mc, Map<String, Object> p) {
        IntegratedServer srv = mc.getSingleplayerServer();
        if (srv == null) {
            Map<String, Object> err = buildSessionMap(mc);
            err.put("ok", false);
            err.put("error", "Not hosting a singleplayer integrated server");
            return err;
        }
        int port = MiniJson.getInt(p, "port", 0);
        if (port <= 0) port = HttpUtil.getAvailablePort();
        GameType gt = parseGameType(MiniJson.getString(p, "gameMode", "survival"));
        boolean cheats = MiniJson.getBoolean(p, "allowCommands", true);
        if (MiniJson.getBoolean(p, "allowOffline", true)) {
            srv.setUsesAuthentication(false);
        }
        boolean ok = srv.isPublished() || srv.publishServer(gt, cheats, port);
        Map<String, Object> out = buildSessionMap(mc);
        out.put("ok", ok);
        return out;
    }

    public static GameType parseGameType(String s) {
        String low = s == null ? "survival" : s.toLowerCase(Locale.ROOT);
        if ("creative".equals(low)) return GameType.CREATIVE;
        if ("adventure".equals(low)) return GameType.ADVENTURE;
        if ("spectator".equals(low)) return GameType.SPECTATOR;
        return GameType.SURVIVAL;
    }

    public static Difficulty parseDifficulty(String s) {
        String low = s == null ? "normal" : s.toLowerCase(Locale.ROOT);
        if ("peaceful".equals(low)) return Difficulty.PEACEFUL;
        if ("easy".equals(low)) return Difficulty.EASY;
        if ("hard".equals(low)) return Difficulty.HARD;
        return Difficulty.NORMAL;
    }
}
