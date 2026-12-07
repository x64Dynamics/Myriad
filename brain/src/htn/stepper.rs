use super::blueprint_steps::{step_build_multiblock, step_clear_volume, step_diagnose_redstone};
use super::domain_steps::{
    step_collect_drops, step_harvest_farm, step_roll_villager, step_withdraw_chest,
};
use super::navigator::build_bot_nav_capabilities;
use super::stepper_helpers::{
    maybe_inject_overflow_detour, step_explore, step_follow_or_guard, step_gather_loop,
    step_navigate_near,
};
use super::{HtnPlan, HtnStageKind, HtnStepContext, HtnStepStatus};
use crate::domains::inventory_qol::{plan_chest_sort, select_best_tool, SortMode};
use crate::engine::ConnectedBotState;
use myriad_nav::VoxelWorldCache;
use myriad_wire::{
    block_traits, BlockFace, BlockPos, ContainerClickOp, KinematicsPolicy, MotorKind, WireMessage,
};

pub fn step_htn_plan(
    plan: &mut HtnPlan,
    bot: &ConnectedBotState,
    world: &VoxelWorldCache,
    base_chest: Option<BlockPos>,
    ctx: &HtnStepContext<'_>,
    seq: &mut impl FnMut() -> u64,
    now_ms: u64,
) -> (Vec<WireMessage>, bool) {
    let mut out = Vec::new();
    if plan.status != "running" || plan.current_step >= plan.steps.len() {
        plan.status = "completed".into();
        return (out, true);
    }

    maybe_inject_overflow_detour(plan, bot, base_chest, &mut out);

    plan.updated_at_ms = now_ms;
    plan.step_ticks += 1;

    let caps = build_bot_nav_capabilities(bot, now_ms);
    let step_idx = plan.current_step;
    let first_tick = plan.steps[step_idx].status == HtnStepStatus::Pending;
    plan.steps[step_idx].status = HtnStepStatus::Running;

    let stage_kind = plan.steps[step_idx].kind.clone();
    let mut advance = false;

    match stage_kind {
        HtnStageKind::NavigateNear { target, radius } => {
            advance = step_navigate_near(plan, bot, world, &caps, target, radius, first_tick, seq, &mut out);
        }
        HtnStageKind::FollowLoop { ref player } | HtnStageKind::GuardLoop { ref player } => {
            step_follow_or_guard(plan, bot, world, &caps, ctx, player, step_idx, first_tick, seq, &mut out);
        }
        HtnStageKind::GatherBlockLoop { item_query, target_qty, gathered, active_block, dig_ticks_left, pickup_target } => {
            let g_out = step_gather_loop(
                plan, bot, world, &caps, &item_query, target_qty, gathered, active_block, dig_ticks_left, pickup_target, seq, &mut out,
            );
            if g_out.aborted_not_found {
                plan.steps[step_idx].status = HtnStepStatus::Skipped;
                plan.current_step = plan.steps.len();
                plan.status = "completed".into();
                return (out, true);
            } else if g_out.done {
                advance = true;
            } else {
                plan.steps[step_idx].kind = HtnStageKind::GatherBlockLoop {
                    item_query,
                    target_qty,
                    gathered: g_out.gathered,
                    active_block: g_out.active_block,
                    dig_ticks_left: g_out.dig_ticks_left,
                    pickup_target: g_out.pickup_target,
                };
            }
        }
        HtnStageKind::HuntHostilesLoop { radius } => {
            if plan.step_ticks % 3 == 1 {
                out.push(WireMessage::UniversalCommand {
                    action_id: seq(),
                    action_kind: "bot.attack_nearest_hostile".into(),
                    payload_json: serde_json::json!({ "radius": radius as f64 }).to_string(),
                });
            }
            advance = plan.step_ticks >= 32;
        }
        HtnStageKind::ExploreStep { origin, radius } => {
            advance = step_explore(plan, bot, world, &caps, origin, radius, first_tick, now_ms, seq, &mut out);
        }
        HtnStageKind::DropToPlayer { player, item, qty } => {
            if first_tick {
                out.push(WireMessage::UniversalCommand {
                    action_id: seq(),
                    action_kind: "bot.drop_to_player".into(),
                    payload_json: serde_json::json!({
                        "player": player, "item": item.unwrap_or_default(), "qty": qty
                    }).to_string(),
                });
            }
            advance = plan.step_ticks >= 2;
        }
        HtnStageKind::CraftItemReal { item_id, qty } | HtnStageKind::CraftCheck { item_id, qty } => {
            if first_tick {
                out.push(WireMessage::UniversalCommand {
                    action_id: seq(),
                    action_kind: "bot.craft".into(),
                    payload_json: serde_json::json!({ "item": item_id, "qty": qty }).to_string(),
                });
            }
            advance = plan.step_ticks >= 2;
        }
        HtnStageKind::LookAtPlayer { player, greet } => {
            if first_tick {
                out.push(WireMessage::UniversalCommand {
                    action_id: seq(),
                    action_kind: "bot.look_at".into(),
                    payload_json: serde_json::json!({ "player": player, "greet": greet }).to_string(),
                });
            }
            advance = plan.step_ticks >= 2;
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
            advance = plan.step_ticks >= 2;
        }
        HtnStageKind::DigTarget { pos } => {
            if first_tick {
                out.push(motor_block(seq(), MotorKind::DigBlock, pos, None, bot));
            }
            advance = plan.step_ticks >= 3;
        }
        HtnStageKind::PlaceBlock { pos, block_id } => {
            if first_tick {
                out.push(motor_block(seq(), MotorKind::PlaceBlockState, pos, Some(block_id), bot));
            }
            advance = plan.step_ticks >= 2;
        }
        HtnStageKind::InteractContainer { pos } => {
            if first_tick {
                out.push(motor_block(seq(), MotorKind::InteractBlockFace, pos, None, bot));
            }
            advance = plan.step_ticks >= 2;
        }
        HtnStageKind::SortOrDepositContainer { mode } => {
            if first_tick {
                let sm = match mode.as_str() {
                    "alphabetical" => SortMode::Alphabetical,
                    "by_mod" => SortMode::ByMod,
                    "by_count" => SortMode::ByCount,
                    _ => SortMode::ByCategory,
                };
                let ops: Vec<ContainerClickOp> = plan_chest_sort(&bot.slots, sm, &KinematicsPolicy::default()).ops;
                if !ops.is_empty() {
                    out.push(WireMessage::ContainerClickBatch { action_id: seq(), container_id: 0, ops });
                }
            }
            advance = plan.step_ticks >= 2;
        }
        HtnStageKind::WithdrawFromChest { item_query, qty } => {
            advance = step_withdraw_chest(plan, bot, &item_query, qty, seq, &mut out);
        }
        HtnStageKind::HarvestFarmLoop { crop_filter, mut harvested } => {
            advance = step_harvest_farm(plan, bot, world, crop_filter.clone(), &mut harvested, seq, &mut out);
            if !advance {
                plan.steps[step_idx].kind = HtnStageKind::HarvestFarmLoop { crop_filter, harvested };
            }
        }
        HtnStageKind::DiagnoseRedstoneCheck { origin } => {
            advance = step_diagnose_redstone(plan, bot, world, origin, &mut out);
        }
        HtnStageKind::BuildMultiBlockLoop { scheme_name, origin, step_idx: mut b_idx } => {
            advance = step_build_multiblock(plan, bot, &scheme_name, origin, &mut b_idx, seq, &mut out);
            if !advance {
                plan.steps[step_idx].kind = HtnStageKind::BuildMultiBlockLoop { scheme_name, origin, step_idx: b_idx };
            }
        }
        HtnStageKind::ClearVolumeLoop { origin, mut cleared } => {
            advance = step_clear_volume(plan, bot, world, origin, &mut cleared, seq, &mut out);
            if !advance {
                plan.steps[step_idx].kind = HtnStageKind::ClearVolumeLoop { origin, cleared };
            }
        }
        HtnStageKind::RollVillagerLoop { enchantment, min_level, mut attempts } => {
            advance = step_roll_villager(plan, bot, &enchantment, min_level, &mut attempts, seq, &mut out);
            if !advance {
                plan.steps[step_idx].kind = HtnStageKind::RollVillagerLoop { enchantment, min_level, attempts };
            }
        }
        HtnStageKind::CollectDropsLoop { radius } => {
            advance = step_collect_drops(plan, radius, seq, &mut out);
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

fn motor_block(
    action_id: u64,
    kind: MotorKind,
    pos: BlockPos,
    block_state: Option<String>,
    bot: &ConnectedBotState,
) -> WireMessage {
    WireMessage::MotorCommand {
        action_id,
        kind,
        pos: Some(pos),
        face: Some(BlockFace::Up),
        block_state,
        entity_id: None,
        hotbar_slot: None,
        look_yaw: bot.yaw,
        look_pitch: bot.pitch,
    }
}
