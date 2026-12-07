package dev.myriad.qol;

import dev.myriad.wire.WireMessage;
import dev.myriad.wire.WireTypes;
import java.util.Collections;
import java.util.List;

public final class HudOverlayModel {
    private volatile List<WireTypes.BotHudSummary> bots = Collections.emptyList();
    private volatile List<WireTypes.BlockPos> activePath = Collections.emptyList();
    private volatile List<WireTypes.HudZoneWire> zones = Collections.emptyList();

    public void updateFrom(WireMessage.HudOverlayUpdate msg) {
        this.bots = msg.botSummaries;
        this.activePath = msg.activePath;
        this.zones = msg.zones;
    }

    public List<WireTypes.BotHudSummary> getBots() { return bots; }
    public List<WireTypes.BlockPos> getActivePath() { return activePath; }
    public List<WireTypes.HudZoneWire> getZones() { return zones; }
}
