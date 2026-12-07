package dev.myriad.shared.motor;

import dev.myriad.shared.spi.MyriadPlatforms;
import dev.myriad.shared.wire.WireTypes;
import java.util.ArrayDeque;
import java.util.Deque;
import java.util.List;

public final class WaypointFollower {
    private final Deque<WireTypes.WaypointNode> queue = new ArrayDeque<>();
    private WireTypes.BlockPos trackedWpPos = null;
    private double lastCheckX = Double.NaN;
    private double lastCheckZ = Double.NaN;
    private int stuckTicks = 0;

    public void setPath(List<WireTypes.WaypointNode> nodes) {
        queue.clear();
        trackedWpPos = null;
        stuckTicks = 0;
        if (nodes != null) {
            queue.addAll(nodes);
        }
    }

    public void clear() {
        queue.clear();
        trackedWpPos = null;
        stuckTicks = 0;
    }

    public int remainingWaypoints() {
        return queue.size();
    }

    public void tick(MyriadPlatforms.BotBodyPlatform body, WireTypes.KinematicsPolicy policy) {
        WireTypes.WaypointNode wp = queue.peekFirst();
        if (wp == null) {
            trackedWpPos = null;
            stuckTicks = 0;
            body.moveInput(0f, 0f, false, false, false);
            return;
        }
        WireTypes.Vec3d pos = body.getPosition();
        WireTypes.Vec3d target = new WireTypes.Vec3d(wp.pos.x + 0.5, wp.pos.y, wp.pos.z + 0.5);
        double dx = target.x - pos.x;
        double dz = target.z - pos.z;
        double horiz = Math.sqrt(dx * dx + dz * dz);
        if ((horiz < 0.65 && Math.abs(target.y - pos.y) <= 1.25)
                || (horiz < 0.65 && target.y <= pos.y - 1.25)) {
            // Advance once reached (or directly below at same X/Z so we never orbit in place)
            queue.pollFirst();
            trackedWpPos = null;
            stuckTicks = 0;
            if (queue.isEmpty()) {
                body.moveInput(0f, 0f, false, false, false);
            }
            return;
        }

        if (trackedWpPos == null || !trackedWpPos.equals(wp.pos) || Double.isNaN(lastCheckX)) {
            trackedWpPos = wp.pos;
            lastCheckX = pos.x;
            lastCheckZ = pos.z;
            stuckTicks = 0;
        } else {
            double progress = Math.sqrt(
                    (pos.x - lastCheckX) * (pos.x - lastCheckX) + (pos.z - lastCheckZ) * (pos.z - lastCheckZ));
            if (progress < 0.03) {
                stuckTicks++;
            } else {
                stuckTicks = Math.max(0, stuckTicks - 2);
                lastCheckX = pos.x;
                lastCheckZ = pos.z;
            }
        }

        WireTypes.Vec3d eye = new WireTypes.Vec3d(pos.x, pos.y + 1.62, pos.z);
        WireTypes.Vec3d aim = new WireTypes.Vec3d(target.x, target.y + 1.0, target.z);
        float[] desired = HumanKinematics.anglesToTarget(eye, aim);
        float[] nextAngles = HumanKinematics.stepToward(
                body.getYaw(), body.getPitch(), desired[0], desired[1], policy);
        body.setLookAngles(nextAngles[0], nextAngles[1]);

        double yawErr = Math.abs(HumanKinematics.wrapDegrees(desired[0] - nextAngles[0]));
        float forward;
        boolean sprint;
        if (yawErr > 65.0) {
            // Turn in place before accelerating forward so bots never orbit a waypoint in circles
            forward = 0.0f;
            sprint = false;
        } else if (yawErr > 25.0) {
            forward = (float) Math.max(0.15, Math.cos(Math.toRadians(yawErr)));
            sprint = false;
        } else {
            forward = 1.0f;
            sprint = horiz > 2.2 && stuckTicks < 6;
        }

        boolean jump = (target.y > pos.y + 0.35) || (horiz > 0.6 && stuckTicks > 8 && (stuckTicks % 6 == 0));
        float strafe = 0.0f;
        if (stuckTicks > 18) {
            strafe = ((stuckTicks / 10) % 2 == 0) ? 0.6f : -0.6f;
        }
        body.moveInput(forward, strafe, jump, sprint, false);
    }
}
