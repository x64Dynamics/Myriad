package com.kyroxova.myriad.bootstrap;

import com.kyroxova.myriad.wire.WireTypes;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.Properties;

public final class BotConfig {
    public final String botId;
    public final String botName;
    public final WireTypes.BodyKind bodyKind;
    public final String rolePreset;
    public final String brainHost;
    public final int brainPort;
    public final boolean headlessClient;
    public final boolean enableHumanHudAndQol;
    public final List<String> capabilities;

    public BotConfig(
            String botId,
            String botName,
            WireTypes.BodyKind bodyKind,
            String rolePreset,
            String brainHost,
            int brainPort,
            boolean headlessClient,
            boolean enableHumanHudAndQol,
            List<String> capabilities) {
        this.botId = botId;
        this.botName = botName;
        this.bodyKind = bodyKind;
        this.rolePreset = rolePreset;
        this.brainHost = brainHost;
        this.brainPort = brainPort;
        this.headlessClient = headlessClient;
        this.enableHumanHudAndQol = enableHumanHudAndQol;
        this.capabilities = Collections.unmodifiableList(capabilities);
    }

    public static BotConfig fromProperties(Properties p) {
        boolean headless = Boolean.parseBoolean(
                System.getProperty("myriad.headless", p.getProperty("headless", "false")));
        String modeStr = System.getProperty("myriad.bodyKind", p.getProperty("bodyKind",
                headless ? "HEADLESS_MODDED_CLIENT" : "SERVER_FAKE_PLAYER"));
        WireTypes.BodyKind kind;
        try {
            kind = WireTypes.BodyKind.valueOf(modeStr);
        } catch (IllegalArgumentException e) {
            kind = WireTypes.BodyKind.SERVER_FAKE_PLAYER;
        }
        String botName = System.getProperty("myriad.botName", p.getProperty("botName", "Kingo"));
        String botId = System.getProperty("myriad.botId", p.getProperty("botId", "mod-" + botName.toLowerCase()));
        String role = System.getProperty("myriad.role", p.getProperty("rolePreset", "all_in_one"));
        String host = System.getProperty("myriad.brainHost", p.getProperty("brainHost", "127.0.0.1"));
        int port = Integer.parseInt(
                System.getProperty("myriad.brainPort", p.getProperty("brainPort", "9400")));
        boolean hud = Boolean.parseBoolean(p.getProperty("enableHumanHudAndQol", "true"));
        return new BotConfig(
                botId,
                botName,
                kind,
                role,
                host,
                port,
                headless,
                hud,
                Arrays.asList("recipes", "capabilities", "containers", "shulkers", "elytra"));
    }
}
