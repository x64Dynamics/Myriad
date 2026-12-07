pub mod blueprint_steps;
pub mod compiler;
pub mod domain_steps;
pub mod navigator;
pub mod procedural_compiler;
pub mod stepper;
pub mod stepper_helpers;

use crate::cnp::Contract;
use crate::engine::ConnectedBotState;
use myriad_wire::{BlockPos, Vec3d};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub use navigator::{
    build_bot_nav_capabilities, compute_resilient_waypoints,
    compute_resilient_waypoints_with_caps, find_surface_y_near, resolve_live_player_pos,
};
pub use stepper::step_htn_plan;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HtnStepStatus {
    Pending,
    Running,
    Completed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HtnStageKind {
    NavigateNear { target: BlockPos, radius: u32 },
    FollowLoop { player: String },
    GuardLoop { player: String },
    GatherBlockLoop {
        item_query: String,
        target_qty: u32,
        gathered: u32,
        active_block: Option<BlockPos>,
        #[serde(default)]
        dig_ticks_left: u8,
        #[serde(default)]
        pickup_target: Option<BlockPos>,
    },
    HuntHostilesLoop { radius: u32 },
    ExploreStep { origin: BlockPos, radius: u32 },
    DropToPlayer { player: String, item: Option<String>, qty: u32 },
    CraftItemReal { item_id: String, qty: u32 },
    LookAtPlayer { player: String, greet: bool },
    EquipTool { category: String },
    DigTarget { pos: BlockPos },
    PlaceBlock { pos: BlockPos, block_id: String },
    InteractContainer { pos: BlockPos },
    SortOrDepositContainer { mode: String },
    WithdrawFromChest { item_query: String, qty: u32 },
    HarvestFarmLoop { crop_filter: Option<String>, harvested: u32 },
    DiagnoseRedstoneCheck { origin: BlockPos },
    BuildMultiBlockLoop { scheme_name: String, origin: BlockPos, step_idx: u32 },
    ClearVolumeLoop { origin: BlockPos, cleared: u32 },
    RollVillagerLoop { enchantment: String, min_level: u16, attempts: u16 },
    CollectDropsLoop { radius: u32 },
    CraftCheck { item_id: String, qty: u32 },
    AnnounceCompletion { summary: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HtnStep {
    pub label: String,
    pub kind: HtnStageKind,
    pub status: HtnStepStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HtnPlan {
    pub plan_id: String,
    pub contract_id: String,
    pub title: String,
    pub bot_name: String,
    pub dimension: String,
    pub current_step: usize,
    pub steps: Vec<HtnStep>,
    pub status: String,
    pub detour_injected: bool,
    pub step_ticks: u32,
    pub updated_at_ms: u64,
}

pub struct HtnStepContext<'a> {
    pub player_positions: &'a HashMap<String, (String, Vec3d)>,
}

impl HtnPlan {
    pub fn compile_from_contract(
        contract: &Contract,
        bot: &ConnectedBotState,
        base_chest: Option<BlockPos>,
        now_ms: u64,
    ) -> Self {
        compiler::compile_from_contract(contract, bot, base_chest, now_ms)
    }

    pub fn apply_craft_plan(
        &mut self,
        craft_plan: &crate::modpack::recipe_graph::CraftPlan,
        now_ms: u64,
    ) {
        compiler::apply_craft_plan(self, craft_plan, now_ms);
    }
}

pub(crate) fn make_step(label: impl Into<String>, kind: HtnStageKind) -> HtnStep {
    HtnStep {
        label: label.into(),
        kind,
        status: HtnStepStatus::Pending,
    }
}
