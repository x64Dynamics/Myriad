package com.kyroxova.myriad.motor;

import com.kyroxova.myriad.wire.WireTypes;

public final class HumanKinematics {
    private HumanKinematics() {}

    public static float wrapDegrees(float deg) {
        float wrapped = deg % 360.0f;
        if (wrapped >= 180.0f) wrapped -= 360.0f;
        if (wrapped < -180.0f) wrapped += 360.0f;
        return wrapped;
    }

    public static float clamp(float val, float min, float max) {
        return Math.max(min, Math.min(max, val));
    }

    public static float[] stepToward(
            float curYaw,
            float curPitch,
            float targetYaw,
            float targetPitch,
            WireTypes.KinematicsPolicy policy) {
        float dy = wrapDegrees(targetYaw - curYaw);
        float dp = clamp(targetPitch, -90.0f, 90.0f) - curPitch;

        float stepY = Math.abs(dy) < 1.5f && Math.abs(dy) <= policy.maxYawDegPerTick
                ? dy
                : clamp(dy * 0.65f, -policy.maxYawDegPerTick, policy.maxYawDegPerTick);
        float stepP = Math.abs(dp) < 1.5f && Math.abs(dp) <= policy.maxPitchDegPerTick
                ? dp
                : clamp(dp * 0.65f, -policy.maxPitchDegPerTick, policy.maxPitchDegPerTick);

        return new float[] {
                wrapDegrees(curYaw + stepY),
                clamp(curPitch + stepP, -90.0f, 90.0f)
        };
    }

    public static float[] anglesToTarget(WireTypes.Vec3d eye, WireTypes.Vec3d target) {
        double dx = target.x - eye.x;
        double dy = target.y - eye.y;
        double dz = target.z - eye.z;
        double horiz = Math.max(1e-6, Math.sqrt(dx * dx + dz * dz));
        float yaw = (float) Math.toDegrees(Math.atan2(-dx, dz));
        float pitch = (float) Math.toDegrees(-Math.atan2(dy, horiz));
        return new float[] { wrapDegrees(yaw), clamp(pitch, -90.0f, 90.0f) };
    }
}
