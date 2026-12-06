use myriad_wire::{BlockPos, KinematicsPolicy, Vec3d};

#[derive(Debug, Clone)]
pub struct SmoothLookController {
    pub policy: KinematicsPolicy,
    pub yaw: f32,
    pub pitch: f32,
}

impl SmoothLookController {
    pub fn new(policy: KinematicsPolicy, yaw: f32, pitch: f32) -> Self {
        Self { policy, yaw, pitch }
    }

    pub fn wrap_deg(mut angle: f32) -> f32 {
        angle %= 360.0;
        if angle >= 180.0 {
            angle -= 360.0;
        }
        if angle < -180.0 {
            angle += 360.0;
        }
        angle
    }

    /// Advances yaw and pitch toward target angles obeying default legit per-tick human limits.
    pub fn step_toward(&mut self, target_yaw: f32, target_pitch: f32) -> (f32, f32) {
        let dy = Self::wrap_deg(target_yaw - self.yaw);
        let dp = target_pitch.clamp(-90.0, 90.0) - self.pitch;

        // Subtle ease-out curve capped strictly by max_deg_per_tick
        let step_y = (dy * 0.65).clamp(
            -self.policy.max_yaw_deg_per_tick,
            self.policy.max_yaw_deg_per_tick,
        );
        let step_p = (dp * 0.65).clamp(
            -self.policy.max_pitch_deg_per_tick,
            self.policy.max_pitch_deg_per_tick,
        );

        let final_dy = if dy.abs() <= self.policy.max_yaw_deg_per_tick && dy.abs() < 1.5 {
            dy
        } else {
            step_y
        };
        let final_dp = if dp.abs() <= self.policy.max_pitch_deg_per_tick && dp.abs() < 1.5 {
            dp
        } else {
            step_p
        };

        self.yaw = Self::wrap_deg(self.yaw + final_dy);
        self.pitch = (self.pitch + final_dp).clamp(-90.0, 90.0);
        (self.yaw, self.pitch)
    }

    pub fn look_angles_to(eye: Vec3d, target: Vec3d) -> (f32, f32) {
        let dx = target.x - eye.x;
        let dy = target.y - eye.y;
        let dz = target.z - eye.z;
        let horiz = (dx * dx + dz * dz).sqrt().max(1e-6);
        let yaw = ((-dx).atan2(dz)).to_degrees() as f32;
        let pitch = (-(dy.atan2(horiz))).to_degrees() as f32;
        (Self::wrap_deg(yaw), pitch.clamp(-90.0, 90.0))
    }

    pub fn within_reach(&self, eye: Vec3d, block: BlockPos) -> bool {
        let center = Vec3d::new(block.x as f64 + 0.5, block.y as f64 + 0.5, block.z as f64 + 0.5);
        eye.distance(center) <= self.policy.max_reach as f64
    }
}
