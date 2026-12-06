package dev.myriad.loader.fabric.live;

import dev.myriad.shared.qol.HudOverlayModel;
import dev.myriad.shared.wire.WireTypes;
import net.minecraft.client.DeltaTracker;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphics;

import java.util.List;

/**
 * Lightweight Fabric 1.21.1 HUD overlay displaying active Myriad Brain state,
 * connected bots, and live stream status in top-left corner without obscuring center gameplay.
 */
public final class MyriadHudRenderer {
    private final HudOverlayModel model = new HudOverlayModel();
    private volatile boolean streamingActive = true;
    private volatile boolean brainConnected = false;

    public HudOverlayModel getModel() {
        return model;
    }

    public void setStatus(boolean brainConnected, boolean streamingActive) {
        this.brainConnected = brainConnected;
        this.streamingActive = streamingActive;
    }

    public void render(GuiGraphics gfx, DeltaTracker deltaTracker) {
        Minecraft mc = Minecraft.getInstance();
        if (mc.font == null || mc.options.hideGui) {
            return;
        }
        List<WireTypes.BotHudSummary> bots = model.getBots();
        int lines = 1 + Math.min(4, bots.size());
        int boxH = 8 + lines * 11;
        gfx.fill(6, 6, 224, 6 + boxH, 0x900B0F17);
        String header = "MYRIAD " + (brainConnected ? "[BRAIN OK]" : "[OFFLINE]") + (streamingActive ? " LIVE" : "");
        gfx.drawString(mc.font, header, 11, 10, brainConnected ? 0x38BDF8 : 0xF87171, true);

        int y = 21;
        for (int i = 0; i < Math.min(4, bots.size()); i++) {
            WireTypes.BotHudSummary b = bots.get(i);
            String t = (b.task == null || b.task.isEmpty()) ? "Idle" : b.task;
            if (t.length() > 22) t = t.substring(0, 22) + "..";
            gfx.drawString(mc.font, b.name + ": " + t, 11, y, 0xE2E8F0, false);
            y += 11;
        }
    }
}
