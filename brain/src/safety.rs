use crate::memory::ZoneRecord;
use myriad_wire::{BlockPos, KinematicsPolicy};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AutonomyProfile {
    PersonalProactive,
    CoopSupervised,
    ThirdPartyLegit,
}

impl AutonomyProfile {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PersonalProactive => "personal_proactive",
            Self::CoopSupervised => "coop_supervised",
            Self::ThirdPartyLegit => "third_party_legit",
        }
    }

    pub fn allows_idle_autopilot(&self) -> bool {
        matches!(self, Self::PersonalProactive)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SafetyConfig {
    pub profile: AutonomyProfile,
    pub kinematics: KinematicsPolicy,
    pub protected_rare_items: HashSet<String>,
    pub rare_spend_confirm_limit: u32,
}

impl Default for SafetyConfig {
    fn default() -> Self {
        let mut rare = HashSet::new();
        for item in [
            "minecraft:netherite_ingot",
            "minecraft:nether_star",
            "minecraft:dragon_egg",
            "minecraft:beacon",
            "minecraft:enchanted_golden_apple",
            "gtnh:stargate_part",
        ] {
            rare.insert(item.to_string());
        }
        Self {
            profile: AutonomyProfile::PersonalProactive,
            kinematics: KinematicsPolicy::default(),
            protected_rare_items: rare,
            rare_spend_confirm_limit: 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SafetyVerdict {
    Allowed,
    RequiresPlayerApproval(String),
    Denied(String),
}

impl SafetyConfig {
    pub fn check_block_modify(&self, dim: &str, pos: BlockPos, zones: &[ZoneRecord]) -> SafetyVerdict {
        for z in zones {
            if z.kind == "protected" && z.dimension == dim {
                let min_x = z.min.x.min(z.max.x);
                let max_x = z.min.x.max(z.max.x);
                let min_y = z.min.y.min(z.max.y);
                let max_y = z.min.y.max(z.max.y);
                let min_z = z.min.z.min(z.max.z);
                let max_z = z.min.z.max(z.max.z);
                if pos.x >= min_x
                    && pos.x <= max_x
                    && pos.y >= min_y
                    && pos.y <= max_y
                    && pos.z >= min_z
                    && pos.z <= max_z
                {
                    return SafetyVerdict::Denied(format!(
                        "Block ({},{},{}) is inside protected zone '{}'",
                        pos.x, pos.y, pos.z, z.name
                    ));
                }
            }
        }
        SafetyVerdict::Allowed
    }

    pub fn check_material_spend(&self, item_id: &str, qty: u32, player_approved: bool) -> SafetyVerdict {
        if player_approved {
            return SafetyVerdict::Allowed;
        }
        if self.protected_rare_items.contains(item_id) || (qty > self.rare_spend_confirm_limit && item_id.contains("diamond_block")) {
            return SafetyVerdict::RequiresPlayerApproval(format!(
                "Spending {}x rare resource '{}' requires player confirmation",
                qty, item_id
            ));
        }
        if self.profile == AutonomyProfile::CoopSupervised && qty > 32 && item_id.contains("diamond") {
            return SafetyVerdict::RequiresPlayerApproval(format!(
                "Supervised mode requires confirmation to spend {}x '{}'",
                qty, item_id
            ));
        }
        SafetyVerdict::Allowed
    }

    pub fn clamp_kinematics_step(&self, delta_yaw: f32, delta_pitch: f32) -> (f32, f32) {
        (
            delta_yaw.clamp(
                -self.kinematics.max_yaw_deg_per_tick,
                self.kinematics.max_yaw_deg_per_tick,
            ),
            delta_pitch.clamp(
                -self.kinematics.max_pitch_deg_per_tick,
                self.kinematics.max_pitch_deg_per_tick,
            ),
        )
    }
}
