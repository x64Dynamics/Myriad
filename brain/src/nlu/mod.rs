pub mod procedural;
pub mod rules;

use crate::bridges::llm_client::ProceduralStepDto;
use crate::neural::NeuralIntentClass;
use myriad_wire::{BlockPos, Vec3d};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IntentKind {
    CollectPlayerLoot,
    BringItems { item: String, qty: u32 },
    SortStorage { mode: String },
    SplitFurnaces { item: String },
    MineResource { item: String, qty: u32 },
    QuarryArea { depth_y: i32 },
    BuildSchematic { name: String, origin: Option<BlockPos> },
    WireRedstone { circuit: String, count: u32 },
    DiagnoseRedstone { origin: Option<BlockPos> },
    CraftItem { item: String, qty: u32 },
    MaintainStock { item: String, qty: u32 },
    CompareStrategies { item: String },
    BalanceFactory,
    HarvestFarm { crop: Option<String> },
    RollVillager { enchantment: String, min_level: u16 },
    RescueTeammate { bot_name: String },
    FollowPlayer,
    GuardPlayer,
    ComeToPlayer,
    GoToCoords { pos: Vec3d, label: String },
    ExploreArea { radius: u32, direction: Option<String> },
    HuntHostiles { radius: u32 },
    DropItems { item: Option<String>, qty: Option<u32> },
    StopTask,
    PauseBot,
    ResumeBot,
    StatusReport,
    ApproveAction { approval_id: String, approved: bool },
    ChatConversation { message: String, kind: String },
    ProceduralPlan {
        summary: String,
        steps: Vec<ProceduralStepDto>,
        reply: String,
    },
    HelpOrUnknown { raw: String },
}

impl IntentKind {
    pub fn from_neural_class(
        cls: NeuralIntentClass,
        item: Option<String>,
        qty: Option<u32>,
        coords: Option<BlockPos>,
        raw: &str,
    ) -> Self {
        match cls {
            NeuralIntentClass::Stop => Self::StopTask,
            NeuralIntentClass::Help => Self::HelpOrUnknown { raw: raw.to_string() },
            NeuralIntentClass::ComeHere => Self::ComeToPlayer,
            NeuralIntentClass::Follow => Self::FollowPlayer,
            NeuralIntentClass::GatherWoodOrPlant => Self::MineResource {
                item: item.unwrap_or_else(|| "minecraft:oak_log".into()),
                qty: qty.unwrap_or(6),
            },
            NeuralIntentClass::MineOreOrStone => Self::MineResource {
                item: item.unwrap_or_else(|| "minecraft:iron_ore".into()),
                qty: qty.unwrap_or(8),
            },
            NeuralIntentClass::CraftItem => Self::CraftItem {
                item: item.unwrap_or_else(|| "minecraft:torch".into()),
                qty: qty.unwrap_or(4),
            },
            NeuralIntentClass::BringItems => Self::BringItems {
                item: item.unwrap_or_else(|| "minecraft:torch".into()),
                qty: qty.unwrap_or(32),
            },
            NeuralIntentClass::SortStorage => Self::SortStorage { mode: "by_category".into() },
            NeuralIntentClass::HarvestFarm => Self::HarvestFarm { crop: item },
            NeuralIntentClass::BuildSchematic => Self::BuildSchematic {
                name: "shelter.schem".into(),
                origin: coords,
            },
            NeuralIntentClass::DiagnoseRedstone => Self::DiagnoseRedstone { origin: coords },
            NeuralIntentClass::BalanceFactory => Self::BalanceFactory,
            NeuralIntentClass::RollVillager => Self::RollVillager {
                enchantment: "minecraft:mending".into(),
                min_level: 1,
            },
            NeuralIntentClass::RescueTeammate => Self::RescueTeammate {
                bot_name: "Kyro".into(),
            },
            NeuralIntentClass::GuardPlayer => Self::GuardPlayer,
            NeuralIntentClass::ClearArea => Self::QuarryArea { depth_y: -54 },
            NeuralIntentClass::ExploreArea => Self::ExploreArea {
                radius: qty.unwrap_or(18).clamp(6, 64),
                direction: None,
            },
            NeuralIntentClass::DropItems => Self::DropItems { item, qty },
            NeuralIntentClass::StatusReport => Self::StatusReport,
        }
    }

    pub fn to_neural_class(&self) -> Option<NeuralIntentClass> {
        match self {
            Self::StopTask => Some(NeuralIntentClass::Stop),
            Self::ComeToPlayer => Some(NeuralIntentClass::ComeHere),
            Self::FollowPlayer => Some(NeuralIntentClass::Follow),
            Self::MineResource { item, .. } => {
                if item.contains("log") || item.contains("wood") {
                    Some(NeuralIntentClass::GatherWoodOrPlant)
                } else {
                    Some(NeuralIntentClass::MineOreOrStone)
                }
            }
            Self::CraftItem { .. } => Some(NeuralIntentClass::CraftItem),
            Self::BringItems { .. } => Some(NeuralIntentClass::BringItems),
            Self::SortStorage { .. } => Some(NeuralIntentClass::SortStorage),
            Self::HarvestFarm { .. } => Some(NeuralIntentClass::HarvestFarm),
            Self::BuildSchematic { .. } => Some(NeuralIntentClass::BuildSchematic),
            Self::DiagnoseRedstone { .. } => Some(NeuralIntentClass::DiagnoseRedstone),
            Self::BalanceFactory => Some(NeuralIntentClass::BalanceFactory),
            Self::RollVillager { .. } => Some(NeuralIntentClass::RollVillager),
            Self::RescueTeammate { .. } => Some(NeuralIntentClass::RescueTeammate),
            Self::GuardPlayer => Some(NeuralIntentClass::GuardPlayer),
            Self::QuarryArea { .. } => Some(NeuralIntentClass::ClearArea),
            Self::ExploreArea { .. } => Some(NeuralIntentClass::ExploreArea),
            Self::DropItems { .. } => Some(NeuralIntentClass::DropItems),
            Self::StatusReport => Some(NeuralIntentClass::StatusReport),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedIntent {
    pub intent: IntentKind,
    pub confidence: f32,
    pub target_bot: Option<String>,
    pub raw_text: String,
    pub trace_tags: Vec<String>,
}

pub struct OfflineNlu {
    pub(crate) known_bots: Vec<String>,
    pub(crate) known_items: Vec<(String, Vec<String>)>,
}

impl Default for OfflineNlu {
    fn default() -> Self {
        Self::new(&["Kyro".into(), "Kingo".into(), "ScoutProto".into()])
    }
}

impl OfflineNlu {
    pub fn new(bot_names: &[String]) -> Self {
        let items = vec![
            ("minecraft:torch".into(), vec!["torch", "torches"].into_iter().map(String::from).collect()),
            ("minecraft:diamond".into(), vec!["diamond", "diamonds"].into_iter().map(String::from).collect()),
            ("minecraft:diamond_ore".into(), vec!["diamond ore", "diamonds ore"].into_iter().map(String::from).collect()),
            ("minecraft:nether_star".into(), vec!["nether star", "nether stars"].into_iter().map(String::from).collect()),
            ("minecraft:beacon".into(), vec!["beacon", "beacons"].into_iter().map(String::from).collect()),
            ("minecraft:netherite_ingot".into(), vec!["netherite", "netherite ingot", "netherite ingots"].into_iter().map(String::from).collect()),
            ("minecraft:iron_ingot".into(), vec!["iron", "iron ingot", "iron ingots", "iron ore"].into_iter().map(String::from).collect()),
            ("minecraft:gold_ingot".into(), vec!["gold", "gold ore", "gold ingot"].into_iter().map(String::from).collect()),
            ("minecraft:coal".into(), vec!["coal", "coal ore", "fuel"].into_iter().map(String::from).collect()),
            ("minecraft:cobblestone".into(), vec!["cobble", "cobblestone", "stone"].into_iter().map(String::from).collect()),
            ("minecraft:oak_log".into(), vec!["wood", "logs", "log", "oak log", "oak logs", "oak tree", "oak trees", "tree", "trees"].into_iter().map(String::from).collect()),
            ("minecraft:oak_planks".into(), vec!["planks", "oak planks"].into_iter().map(String::from).collect()),
            ("minecraft:stick".into(), vec!["stick", "sticks"].into_iter().map(String::from).collect()),
            ("minecraft:firework_rocket".into(), vec!["rocket", "rockets", "firework"].into_iter().map(String::from).collect()),
            ("minecraft:cooked_beef".into(), vec!["steak", "food", "beef"].into_iter().map(String::from).collect()),
            ("minecraft:redstone".into(), vec!["redstone", "redstone dust"].into_iter().map(String::from).collect()),
            ("minecraft:wheat".into(), vec!["wheat", "crops", "farm"].into_iter().map(String::from).collect()),
            ("gt:steel_ingot".into(), vec!["steel", "steel ingot", "steel ingots"].into_iter().map(String::from).collect()),
            ("gt:lv_circuit".into(), vec!["lv circuit", "lv circuits", "electronic circuit", "electronic circuits", "circuits"].into_iter().map(String::from).collect()),
        ];
        Self {
            known_bots: bot_names.to_vec(),
            known_items: items,
        }
    }

    pub fn register_bot_name(&mut self, name: &str) {
        if !self.known_bots.iter().any(|b| b.eq_ignore_ascii_case(name)) {
            self.known_bots.push(name.to_string());
        }
    }

    pub fn register_registry_items(&mut self, entries: &[(String, String)]) {
        for (id, display) in entries {
            let short = id.split(':').nth(1).unwrap_or(id).replace(['_', '.'], " ");
            let disp_low = display.trim().to_ascii_lowercase();
            let mut aliases = vec![short, id.to_ascii_lowercase()];
            if !disp_low.is_empty() && !aliases.contains(&disp_low) {
                aliases.push(disp_low);
            }
            if let Some(existing) = self.known_items.iter_mut().find(|(k, _)| k == id) {
                for a in aliases {
                    if !existing.1.contains(&a) {
                        existing.1.push(a);
                    }
                }
            } else {
                self.known_items.push((id.clone(), aliases));
            }
        }
    }

    pub fn parse(&self, raw: &str) -> ParsedIntent {
        rules::parse_rules(self, raw)
    }
}
