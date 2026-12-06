package dev.myriad.shared.motor;

import dev.myriad.shared.spi.MyriadPlatforms;
import dev.myriad.shared.wire.WireTypes;
import java.util.ArrayDeque;
import java.util.Deque;
import java.util.List;

public final class WaypointFollower {
    private final Deque<WireTypes.WaypointNode> queue = new ArrayDeque<>();

    public void setPath(List<WireTypes.WaypointNode> nodes) {
        queue.clear();
        if (nodes != null) {
            queue.addAll(nodes);
        }
    }

    public void clear() {
        queue.clear();
    }

    public int remainingWaypoints() {
        return queue.size();
    }

    public void tick(MyriadPlatforms.BotBodyPlatform body, WireTypes.KinematicsPolicy policy) {
        WireTypes.WaypointNode wp = queue.peekFirst();
        if (wp == null) {
            body.moveInput(0f, 0f, false, false, false);
            return;
        }
        WireTypes.Vec3d pos = body.getPosition();
        WireTypes.Vec3d target = new WireTypes.Vec3d(wp.pos.x + 0.5, wp.pos.y, wp.pos.z + 0.5);
        double dx = target.x - pos.x;
        double dz = target.z - pos.z;
        double horiz = Math.sqrt(dx * dx + dz * dz);
        if (horiz < 0.65 && Math.abs(target.y - pos.y) < 1.25) {
            queue.pollFirst();
            return;
        }
        if (horiz < 0.65 && target.y <= pos.y - 1.25) {
            // Waypoint is directly below at same X/Z; advance so we don't orbit in place
            queue.pollFirst();
            return;
        }
        WireTypes.Vec3d eye = new WireTypes.Vec3d(pos.x, pos.y + 1.62, pos.z);
        WireTypes.Vec3d aim = new WireTypes.Vec3d(target.x, target.y + 1.0, target.z);
        float[] desired = HumanKinematics.anglesToTarget(eye, aim);
        float[] nextAngles = HumanKinematics.stepToward(
                body.getYaw(), body.getPitch(), desired[0], desired[1], policy);
        body.setLookAngles(nextAngles[0], nextAngles[1]);
        float yawDiff = Math.abs(HumanKinematics.wrapDegrees(desired[0] - nextAngles[0]));
        float forward = yawDiff > 65.0f ? 0.0f : 1.0f;
        boolean jump = target.y > pos.y + 0.4;
        boolean sprint = horiz > 3.0 && yawDiff < 25.0f;
        body.moveInput(forward, 0.0f, jump, sprint, false);
    }
}
