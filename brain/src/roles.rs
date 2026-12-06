use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SkillDomain {
    Mining,
    Building,
    Redstone,
    TechFactory,
    Farming,
    Courier,
    Combat,
    Scout,
}

impl SkillDomain {
    pub fn all() -> [SkillDomain; 8] {
        [
            Self::Mining,
            Self::Building,
            Self::Redstone,
            Self::TechFactory,
            Self::Farming,
            Self::Courier,
            Self::Combat,
            Self::Scout,
        ]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotRoleProfile {
    pub preset_name: String,
    pub weights: BTreeMap<SkillDomain, f32>,
    pub strict_specialist: bool,
    pub interruptible_threshold: u8,
    pub preferred_loadout: Vec<String>,
}

impl BotRoleProfile {
    pub fn weight_for(&self, domain: SkillDomain) -> f32 {
        *self.weights.get(&domain).unwrap_or(&0.25)
    }

    pub fn from_preset(preset: &str) -> Self {
        let mut w = BTreeMap::new();
        match preset.to_ascii_lowercase().as_str() {
            "miner" | "kyro" | "excavator" => {
                w.insert(SkillDomain::Mining, 1.0);
                w.insert(SkillDomain::Scout, 0.65);
                w.insert(SkillDomain::Combat, 0.45);
                w.insert(SkillDomain::Courier, 0.15);
                w.insert(SkillDomain::Building, 0.20);
                w.insert(SkillDomain::Redstone, 0.10);
                w.insert(SkillDomain::TechFactory, 0.20);
                w.insert(SkillDomain::Farming, 0.10);
                Self {
                    preset_name: "miner".to_string(),
                    weights: w,
                    strict_specialist: true,
                    interruptible_threshold: 8,
                    preferred_loadout: vec![
                        "minecraft:diamond_pickaxe".into(),
                        "minecraft:torch".into(),
                        "minecraft:water_bucket".into(),
                        "minecraft:cooked_beef".into(),
                    ],
                }
            }
            "builder" | "architect" => {
                for d in SkillDomain::all() {
                    w.insert(d, 0.35);
                }
                w.insert(SkillDomain::Building, 1.0);
                w.insert(SkillDomain::Redstone, 0.70);
                w.insert(SkillDomain::Courier, 0.55);
                Self {
                    preset_name: "builder".to_string(),
                    weights: w,
                    strict_specialist: false,
                    interruptible_threshold: 6,
                    preferred_loadout: vec!["minecraft:scaffolding".into(), "minecraft:diamond_axe".into()],
                }
            }
            "redstone" | "redstone_engineer" => {
                for d in SkillDomain::all() {
                    w.insert(d, 0.30);
                }
                w.insert(SkillDomain::Redstone, 1.0);
                w.insert(SkillDomain::Building, 0.75);
                w.insert(SkillDomain::TechFactory, 0.70);
                Self {
                    preset_name: "redstone".to_string(),
                    weights: w,
                    strict_specialist: false,
                    interruptible_threshold: 7,
                    preferred_loadout: vec![
                        "minecraft:redstone".into(),
                        "minecraft:repeater".into(),
                        "minecraft:comparator".into(),
                        "minecraft:observer".into(),
                    ],
                }
            }
            "factory" | "tech" | "tech_engineer" => {
                for d in SkillDomain::all() {
                    w.insert(d, 0.35);
                }
                w.insert(SkillDomain::TechFactory, 1.0);
                w.insert(SkillDomain::Redstone, 0.75);
                w.insert(SkillDomain::Courier, 0.60);
                Self {
                    preset_name: "factory".to_string(),
                    weights: w,
                    strict_specialist: false,
                    interruptible_threshold: 7,
                    preferred_loadout: vec!["gtceu:lv_wrench".into(), "minecraft:chest".into()],
                }
            }
            "courier" | "quartermaster" => {
                for d in SkillDomain::all() {
                    w.insert(d, 0.40);
                }
                w.insert(SkillDomain::Courier, 1.0);
                w.insert(SkillDomain::Scout, 0.80);
                Self {
                    preset_name: "courier".to_string(),
                    weights: w,
                    strict_specialist: false,
                    interruptible_threshold: 4,
                    preferred_loadout: vec!["minecraft:shulker_box".into(), "minecraft:ender_chest".into()],
                }
            }
            "farmer" | "rancher" => {
                for d in SkillDomain::all() {
                    w.insert(d, 0.35);
                }
                w.insert(SkillDomain::Farming, 1.0);
                w.insert(SkillDomain::Courier, 0.55);
                Self {
                    preset_name: "farmer".to_string(),
                    weights: w,
                    strict_specialist: false,
                    interruptible_threshold: 5,
                    preferred_loadout: vec!["minecraft:diamond_hoe".into(), "minecraft:bone_meal".into()],
                }
            }
            "guard" | "combat" | "vanguard" => {
                for d in SkillDomain::all() {
                    w.insert(d, 0.35);
                }
                w.insert(SkillDomain::Combat, 1.0);
                w.insert(SkillDomain::Scout, 0.85);
                Self {
                    preset_name: "guard".to_string(),
                    weights: w,
                    strict_specialist: false,
                    interruptible_threshold: 9,
                    preferred_loadout: vec![
                        "minecraft:diamond_sword".into(),
                        "minecraft:shield".into(),
                        "minecraft:totem_of_undying".into(),
                    ],
                }
            }
            _ => {
                // "all_in_one" / "kingo" generalist
                for d in SkillDomain::all() {
                    w.insert(d, 0.82);
                }
                w.insert(SkillDomain::Courier, 0.88);
                Self {
                    preset_name: "all_in_one".to_string(),
                    weights: w,
                    strict_specialist: false,
                    interruptible_threshold: 5,
                    preferred_loadout: vec![
                        "minecraft:diamond_pickaxe".into(),
                        "minecraft:shulker_box".into(),
                        "minecraft:cooked_beef".into(),
                    ],
                }
            }
        }
    }
}
