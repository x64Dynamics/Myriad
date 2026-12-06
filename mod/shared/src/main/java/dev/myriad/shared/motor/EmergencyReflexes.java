package dev.myriad.shared.motor;

import dev.myriad.shared.spi.MyriadPlatforms;
import dev.myriad.shared.wire.WireTypes;
import java.util.List;

public final class EmergencyReflexes {
    private EmergencyReflexes() {}

    /**
     * Zero-latency local survival reflex (lava / fatal fall water-bucket / emergency food)
     * executing directly inside the 20-TPS body tick without waiting for Brain round-trip.
     */
    public static boolean checkAndReact(
            MyriadPlatforms.BotBodyPlatform body,
            MyriadPlatforms.WorldPlatform world,
            List<WireTypes.ItemStackWire> slots) {
        WireTypes.Vec3d pos = body.getPosition();
        WireTypes.BlockPos feet = new WireTypes.BlockPos(
                (int) Math.floor(pos.x), (int) Math.floor(pos.y), (int) Math.floor(pos.z));
        WireTypes.PaletteEntry atFeet = world.getBlockAt(feet);
        if ((atFeet.traits & WireTypes.BlockTraits.HAZARD_LAVA) != 0) {
            body.moveInput(-1.0f, 0.0f, true, true, false);
            return true;
        }
        // Fatal fall velocity check: look straight down & equip water bucket if available
        if (body.getVelocity().y < -0.65) {
            for (WireTypes.ItemStackWire s : slots) {
                if (s.slot >= 0 && s.slot < 9 && "minecraft:water_bucket".equals(s.itemId)) {
                    body.selectHotbarSlot(s.slot);
                    body.setLookAngles(body.getYaw(), 90.0f);
                    WireTypes.BlockPos below = new WireTypes.BlockPos(feet.x, feet.y - 2, feet.z);
                    if ((world.getBlockAt(below).traits & WireTypes.BlockTraits.SOLID) != 0) {
                        body.interactFace(below, WireTypes.BlockFace.UP);
                    }
                    return true;
                }
            }
        }
        return false;
    }
}
