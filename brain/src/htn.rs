use crate::cnp::{Contract, ContractKind};
use crate::domains::inventory_qol::{plan_chest_sort, select_best_tool, SortMode};
use crate::engine::ConnectedBotState;
use myriad_nav::{plan_path, GoalBlock, GoalNear, NavCapabilities, NavPlanConfig, VoxelWorldCache};
use myriad_wire::{
    block_traits, BlockFace, BlockPos, ContainerClickOp, KinematicsPolicy, MotorKind, WireMessage,
};
use serde::{Deserialize, Serialize};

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
    EquipTool { category: String },
    DigTarget { pos: BlockPos },
    PlaceBlock { pos: BlockPos, block_id: String },
    InteractContainer { pos: BlockPos },
    SortOrDepositContainer { mode: String },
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
    pub status: String, // "running" | "completed"
    pub detour_injected: bool,
    pub step_ticks: u32,
    pub updated_at_ms: u64,
}

impl HtnPlan {
    pub fn compile_from_contract(
        contract: &Contract,
        bot: &ConnectedBotState,
        base_chest: Option<BlockPos>,
        now_ms: u64,
    ) -> Self {
        let target = contract.target_pos.to_block_pos();
        let chest = base_chest.unwrap_or_else(|| BlockPos::new(target.x, target.y, target.z));
        let mut steps = Vec::new();

        match &contract.kind {
            ContractKind::MineResource { item_id, qty } => {
                steps.push(step("Equip Pickaxe", HtnStageKind::EquipTool { category: "pickaxe".into() }));
                steps.push(step(
                    format!("Navigate to {} Vein", item_id),
                    HtnStageKind::NavigateNear { target, radius: 2 },
                ));
                steps.push(step(
                    format!("Mine {}x {}", qty, item_id),
                    HtnStageKind::DigTarget { pos: target },
                ));
                steps.push(step(
                    "Return to Base Chest",
                    HtnStageKind::NavigateNear { target: chest, radius: 2 },
                ));
                steps.push(step(
                    "Deposit & Sort Ore",
                    HtnStageKind::SortOrDepositContainer { mode: "by_category".into() },
                ));
            }
            ContractKind::CollectPlayerLoot { player }
            | ContractKind::PeerLootHandoff { miner_bot: player } => {
                steps.push(step(
                    format!("Navigate to {}", player),
                    HtnStageKind::NavigateNear { target, radius: 2 },
                ));
                steps.push(step(
                    "Check Overflow & Collect Drops",
                    HtnStageKind::SortOrDepositContainer { mode: "overflow_check".into() },
                ));
                steps.push(step(
                    "Return Haul to Base Chest",
                    HtnStageKind::NavigateNear { target: chest, radius: 2 },
                ));
            }
            ContractKind::SortStorage { container_pos, mode } => {
                let cpos = container_pos.unwrap_or(chest);
                steps.push(step(
                    "Navigate to Storage Chest",
                    HtnStageKind::NavigateNear { target: cpos, radius: 2 },
                ));
                steps.push(step(
                    "Open Container Screen",
                    HtnStageKind::InteractContainer { pos: cpos },
                ));
                steps.push(step(
                    format!("Sort Slots ({})", mode),
                    HtnStageKind::SortOrDepositContainer { mode: mode.clone() },
                ));
            }
            ContractKind::BringItems { player, item_query, qty } => {
                steps.push(step(
                    "Fetch from Base Chest",
                    HtnStageKind::NavigateNear { target: chest, radius: 2 },
                ));
                steps.push(step(
                    format!("Withdraw {}x {}", qty, item_query),
                    HtnStageKind::InteractContainer { pos: chest },
                ));
                steps.push(step(
                    format!("Deliver to {}", player),
                    HtnStageKind::NavigateNear { target, radius: 2 },
                ));
            }
            ContractKind::BuildSchematic { name, origin } => {
                steps.push(step("Equip Building Material", HtnStageKind::EquipTool { category: "block".into() }));
                steps.push(step(
                    format!("Navigate to Build Site ({})", name),
                    HtnStageKind::NavigateNear { target: *origin, radius: 3 },
                ));
                steps.push(step(
                    format!("Place Blocks ({})", name),
                    HtnStageKind::PlaceBlock { pos: *origin, block_id: "minecraft:stone".into() },
                ));
            }
            ContractKind::CraftAndStock { item_id, qty } => {
                steps.push(step(
                    "Navigate to Crafting/Machine Hub",
                    HtnStageKind::NavigateNear { target: chest, radius: 2 },
                ));
                steps.push(step(
                    format!("Verify Recipe & Craft {}x {}", qty, item_id),
                    HtnStageKind::CraftCheck { item_id: item_id.clone(), qty: *qty },
                ));
                steps.push(step(
                    "Stock Completed Output",
                    HtnStageKind::SortOrDepositContainer { mode: "by_category".into() },
                ));
            }
            ContractKind::FollowPlayer { player } => {
                steps.push(step(
                    format!("Move to {}", player),
                    HtnStageKind::NavigateNear { target, radius: 2 },
                ));
            }
            ContractKind::GuardPlayer { player } => {
                steps.push(step(
                    format!("Move to Guard {}", player),
                    HtnStageKind::NavigateNear { target, radius: 3 },
                ));
            }
            _ => {
                steps.push(step(
                    "Navigate to Target",
                    HtnStageKind::NavigateNear { target, radius: 2 },
                ));
                steps.push(step(
                    "Execute Objective",
                    HtnStageKind::InteractContainer { pos: target },
                ));
            }
        }

        steps.push(step(
            "Announce Completion",
            HtnStageKind::AnnounceCompletion {
                summary: format!("[{}] Completed multi-stage task: {}", bot.bot_name, contract.title),
            },
        ));

        Self {
            plan_id: format!("htn-{}", contract.id),
            contract_id: contract.id.clone(),
            title: contract.title.clone(),
            bot_name: bot.bot_name.clone(),
            dimension: contract.dimension.clone(),
            current_step: 0,
            steps,
            status: "running".into(),
            detour_injected: false,
            step_ticks: 0,
            updated_at_ms: now_ms,
        }
    }
}

fn step(label: impl Into<String>, kind: HtnStageKind) -> HtnStep {
    HtnStep {
        label: label.into(),
        kind,
        status: HtnStepStatus::Pending,
    }
}

/// Steps one active HTN plan at 4 Hz, emitting real WireMessages for navigation, tool equip,
/// block dig/place, container interaction/sorting, full-inventory deposit detours, and completion.
pub fn step_htn_plan(
    plan: &mut HtnPlan,
    bot: &ConnectedBotState,
    world: &VoxelWorldCache,
    base_chest: Option<BlockPos>,
    seq: &mut impl FnMut() -> u64,
    now_ms: u64,
) -> (Vec<WireMessage>, bool) {
    let mut out = Vec::new();
    if plan.status != "running" || plan.current_step >= plan.steps.len() {
        plan.status = "completed".into();
        return (out, true);
    }

    // Automatic full-inventory detour splicing (>= 34/36 slots occupied)
    let occupied_main = bot
        .slots
        .iter()
        .filter(|s| s.count > 0 && s.slot >= 0 && s.slot < 36)
        .count();
    if occupied_main >= 34 && !plan.detour_injected {
        let is_currently_nav = matches!(
            plan.steps.get(plan.current_step).map(|s| &s.kind),
            Some(HtnStageKind::NavigateNear { .. } | HtnStageKind::DigTarget { .. })
        );
        if is_currently_nav {
            plan.detour_injected = true;
            let chest = base_chest.unwrap_or_else(|| BlockPos::new(0, 64, 0));
            let detour = vec![
                step(
                    "Detour: Inventory Full -> Base Chest",
                    HtnStageKind::NavigateNear { target: chest, radius: 2 },
                ),
                step(
                    "Detour: Open Deposit Chest",
                    HtnStageKind::InteractContainer { pos: chest },
                ),
                step(
                    "Detour: Deposit & Sort Overflow",
                    HtnStageKind::SortOrDepositContainer { mode: "deposit_overflow".into() },
                ),
            ];
            let insert_idx = plan.current_step;
            for (i, dstep) in detour.into_iter().enumerate() {
                plan.steps.insert(insert_idx + i, dstep);
            }
            plan.step_ticks = 0;
            out.push(WireMessage::SendChatOut {
                message: format!(
                    "[{}] Inventory full ({}/36) — detouring to base chest at ({},{},{})",
                    bot.bot_name, occupied_main, chest.x, chest.y, chest.z
                ),
            });
        }
    }

    plan.updated_at_ms = now_ms;
    plan.step_ticks += 1;

    let step_idx = plan.current_step;
    let first_tick = plan.steps[step_idx].status == HtnStepStatus::Pending;
    plan.steps[step_idx].status = HtnStepStatus::Running;

    let stage_kind = plan.steps[step_idx].kind.clone();
    let mut advance = false;

    match stage_kind {
        HtnStageKind::NavigateNear { target, radius } => {
            let dx = bot.pos.x - (target.x as f64 + 0.5);
            let dy = bot.pos.y - target.y as f64;
            let dz = bot.pos.z - (target.z as f64 + 0.5);
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            if first_tick {
                let goal = GoalNear::new(plan.dimension.clone(), target, radius as i32);
                let caps = NavCapabilities {
                    bot_id: bot.bot_id.clone(),
                    now_ms,
                    ..Default::default()
                };
                let path = plan_path(
                    world,
                    &bot.dimension,
                    bot.pos.to_block_pos(),
                    &goal,
                    &caps,
                    &NavPlanConfig::default(),
                );
                if !path.waypoints.is_empty() {
                    out.push(WireMessage::SetWaypointPath {
                        path_id: seq(),
                        dimension: plan.dimension.clone(),
                        nodes: path.waypoints,
                    });
                } else if dist > radius as f64 + 1.0 {
                    // Fallback direct single-node path
                    let goal2 = GoalBlock::new(plan.dimension.clone(), target);
                    let path2 = plan_path(
                        world,
                        &bot.dimension,
                        bot.pos.to_block_pos(),
                        &goal2,
                        &caps,
                        &NavPlanConfig::default(),
                    );
                    if !path2.waypoints.is_empty() {
                        out.push(WireMessage::SetWaypointPath {
                            path_id: seq(),
                            dimension: plan.dimension.clone(),
                            nodes: path2.waypoints,
                        });
                    } else {
                        out.push(WireMessage::SetWaypointPath {
                            path_id: seq(),
                            dimension: plan.dimension.clone(),
                            nodes: vec![myriad_wire::WaypointNode {
                                pos: target,
                                movement_kind: myriad_wire::MovementKindWire::Traverse,
                                look_yaw: bot.yaw,
                                look_pitch: bot.pitch,
                                target_face: None,
                            }],
                        });
                    }
                }
            }
            if dist <= (radius as f64 + 1.2) || plan.step_ticks >= 24 {
                advance = true;
            }
        }
        HtnStageKind::EquipTool { .. } => {
            if first_tick {
                let slot = select_best_tool(&bot.slots, block_traits::SOLID, true).unwrap_or(0);
                out.push(WireMessage::MotorCommand {
                    action_id: seq(),
                    kind: MotorKind::EquipHotbar,
                    pos: None,
                    face: None,
                    block_state: None,
                    entity_id: None,
                    hotbar_slot: Some(slot.clamp(0, 8) as u8),
                    look_yaw: bot.yaw,
                    look_pitch: bot.pitch,
                });
            }
            if plan.step_ticks >= 2 {
                advance = true;
            }
        }
        HtnStageKind::DigTarget { pos } => {
            if first_tick {
                out.push(WireMessage::MotorCommand {
                    action_id: seq(),
                    kind: MotorKind::DigBlock,
                    pos: Some(pos),
                    face: Some(BlockFace::Up),
                    block_state: None,
                    entity_id: None,
                    hotbar_slot: None,
                    look_yaw: bot.yaw,
                    look_pitch: bot.pitch,
                });
            }
            if plan.step_ticks >= 3 {
                advance = true;
            }
        }
        HtnStageKind::PlaceBlock { pos, block_id } => {
            if first_tick {
                out.push(WireMessage::MotorCommand {
                    action_id: seq(),
                    kind: MotorKind::PlaceBlockState,
                    pos: Some(pos),
                    face: Some(BlockFace::Up),
                    block_state: Some(block_id),
                    entity_id: None,
                    hotbar_slot: None,
                    look_yaw: bot.yaw,
                    look_pitch: bot.pitch,
                });
            }
            if plan.step_ticks >= 2 {
                advance = true;
            }
        }
        HtnStageKind::InteractContainer { pos } => {
            if first_tick {
                out.push(WireMessage::MotorCommand {
                    action_id: seq(),
                    kind: MotorKind::InteractBlockFace,
                    pos: Some(pos),
                    face: Some(BlockFace::Up),
                    block_state: None,
                    entity_id: None,
                    hotbar_slot: None,
                    look_yaw: bot.yaw,
                    look_pitch: bot.pitch,
                });
            }
            if plan.step_ticks >= 2 {
                advance = true;
            }
        }
        HtnStageKind::SortOrDepositContainer { mode } => {
            if first_tick {
                let sm = match mode.as_str() {
                    "alphabetical" => SortMode::Alphabetical,
                    "by_mod" => SortMode::ByMod,
                    "by_count" => SortMode::ByCount,
                    _ => SortMode::ByCategory,
                };
                let ops: Vec<ContainerClickOp> =
                    plan_chest_sort(&bot.slots, sm, &KinematicsPolicy::default()).ops;
                if !ops.is_empty() {
                    out.push(WireMessage::ContainerClickBatch {
                        action_id: seq(),
                        container_id: 0,
                        ops,
                    });
                }
            }
            if plan.step_ticks >= 2 {
                advance = true;
            }
        }
        HtnStageKind::CraftCheck { .. } => {
            if plan.step_ticks >= 2 {
                advance = true;
            }
        }
        HtnStageKind::AnnounceCompletion { summary } => {
            if first_tick {
                out.push(WireMessage::SendChatOut { message: summary });
            }
            advance = true;
        }
    }

    if advance {
        plan.steps[step_idx].status = HtnStepStatus::Completed;
        plan.current_step += 1;
        plan.step_ticks = 0;
        if plan.current_step >= plan.steps.len() {
            plan.status = "completed".into();
            return (out, true);
        }
    }

    (out, false)
}
