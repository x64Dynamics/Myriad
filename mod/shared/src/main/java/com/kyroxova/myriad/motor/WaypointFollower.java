package com.kyroxova.myriad.motor;

import com.kyroxova.myriad.spi.Platforms;
import com.kyroxova.myriad.wire.WireTypes;
import java.util.ArrayDeque;
import java.util.Deque;
import java.util.List;

public final class WaypointFollower {
    private final Deque<WireTypes.WaypointNode> queue = new ArrayDeque<>();
    private WireTypes.BlockPos trackedWpPos = null;
    private double lastCheckX = Double.NaN;
    private double lastCheckZ = Double.NaN;
    private double lastCheckY = Double.NaN;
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

    public void tick(Platforms.BotBodyPlatform body, WireTypes.KinematicsPolicy policy) {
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
        double dy = target.y - pos.y;
        double dz = target.z - pos.z;
        double horiz = Math.sqrt(dx * dx + dz * dz);
        boolean isElytraNode = (wp.movementKind == WireTypes.MovementKind.ELYTRA_GLIDE);
        boolean isJetpackNode = (wp.movementKind == WireTypes.MovementKind.JETPACK_ASCEND);
        boolean isParkourNode = (wp.movementKind == WireTypes.MovementKind.PARKOUR);

        boolean reached;
        if (isElytraNode) {
            double dist3d = Math.sqrt(dx * dx + dy * dy + dz * dz);
            reached = (dist3d < 2.2) || (queue.size() == 1 && horiz < 1.5 && Math.abs(dy) <= 2.5);
        } else if (isJetpackNode) {
            reached = (horiz < 0.9 && Math.abs(dy) <= 1.4);
        } else {
            reached = (horiz < 0.65 && Math.abs(dy) <= 1.25)
                    || (horiz < 0.65 && target.y <= pos.y - 1.25);
        }
        if (reached) {
            queue.pollFirst();
            trackedWpPos = null;
            stuckTicks = 0;
            if (queue.isEmpty()) {
                body.moveInput(0f, 0f, false, false, false);
            }
            return;
        }

        if (trackedWpPos == null || !trackedWpPos.equals(wp.pos) || Double.isNaN(lastCheckX) || Double.isNaN(lastCheckY)) {
            trackedWpPos = wp.pos;
            lastCheckX = pos.x;
            lastCheckY = pos.y;
            lastCheckZ = pos.z;
            stuckTicks = 0;
        } else {
            double progress = Math.sqrt(
                    (pos.x - lastCheckX) * (pos.x - lastCheckX)
                            + (pos.y - lastCheckY) * (pos.y - lastCheckY)
                            + (pos.z - lastCheckZ) * (pos.z - lastCheckZ));
            if (progress < 0.03) {
                stuckTicks++;
            } else {
                stuckTicks = Math.max(0, stuckTicks - 2);
                lastCheckX = pos.x;
                lastCheckY = pos.y;
                lastCheckZ = pos.z;
            }
        }

        if (stuckTicks >= 40) {
            body.reportNavigationStall(
                    new WireTypes.BlockPos((int) Math.floor(pos.x), (int) Math.floor(pos.y), (int) Math.floor(pos.z)),
                    wp.pos,
                    "waypoint_stalled");
            queue.pollFirst();
            trackedWpPos = null;
            stuckTicks = 0;
            return;
        }

        WireTypes.Vec3d eye = new WireTypes.Vec3d(pos.x, pos.y + (isElytraNode ? 0.5 : 1.62), pos.z);
        WireTypes.Vec3d aim = new WireTypes.Vec3d(target.x, target.y + (isElytraNode ? 0.5 : 1.0), target.z);
        float[] desired = HumanKinematics.anglesToTarget(eye, aim);
        float[] nextAngles = HumanKinematics.stepToward(
                body.getYaw(), body.getPitch(), desired[0], desired[1], policy);
        body.setLookAngles(nextAngles[0], nextAngles[1]);

        if (isElytraNode) {
            if (!body.isFallFlying()) {
                body.startElytraFlight(true);
            }
            WireTypes.Vec3d vel = body.getVelocity();
            boolean needBoost = (target.y > pos.y + 1.5) || (Math.hypot(vel.x, vel.z) < 0.45);
            body.elytraSteer(nextAngles[0], desired[1], needBoost);
            return;
        }

        if (isJetpackNode) {
            body.jetpackThrust(1.0f, target.y >= pos.y ? 1.0f : -0.3f, nextAngles[0]);
            return;
        }

        double yawErr = Math.abs(HumanKinematics.wrapDegrees(desired[0] - nextAngles[0]));
        float forward;
        boolean sprint;
        if (yawErr > 65.0) {
            forward = 0.0f;
            sprint = false;
        } else if (yawErr > 25.0) {
            forward = (float) Math.max(0.15, Math.cos(Math.toRadians(yawErr)));
            sprint = isParkourNode;
        } else {
            forward = 1.0f;
            sprint = isParkourNode || (horiz > 2.2 && stuckTicks < 6);
        }

        boolean jump = isParkourNode
                ? ((horiz > 1.2 && horiz < 3.8) || stuckTicks > 4)
                : ((target.y > pos.y + 0.35) || (horiz > 0.6 && stuckTicks > 8 && (stuckTicks % 6 == 0)));
        float strafe = 0.0f;
        if (stuckTicks > 18) {
            strafe = ((stuckTicks / 10) % 2 == 0) ? 0.6f : -0.6f;
        }
        body.moveInput(forward, strafe, jump, sprint, false);
    }
}
