use super::HtnPlan;
use crate::domains::farming::{plan_farm_cycle, CropPlotCell};
use crate::domains::inventory_qol::plan_mouse_tweaks_bulk_move;
use crate::engine::ConnectedBotState;
use myriad_nav::VoxelWorldCache;
use myriad_wire::{BlockFace, KinematicsPolicy, MotorKind, WireMessage};

pub fn step_harvest_farm(
    plan: &mut HtnPlan,
    bot: &ConnectedBotState,
    world: &VoxelWorldCache,
    crop_filter: Option<String>,
    harvested: &mut u32,
    seq: &mut impl FnMut() -> u64,
    out: &mut Vec<WireMessage>,
) -> bool {
    let center = bot.pos.to_block_pos();
    let mut plots = Vec::new();
    for dy in -2..=2 {
        for dx in -8..=8 {
            for dz in -8..=8 {
                let p = center.offset(dx, dy, dz);
                let blk = world.block_or_air(&bot.dimension, p);
                let low = blk.block_id.to_ascii_lowercase();
                let is_crop = low.contains("wheat")
                    || low.contains("carrot")
                    || low.contains("potato")
                    || low.contains("beetroot")
                    || low.contains("nether_wart");
                if !is_crop {
                    continue;
                }
                if let Some(ref f) = crop_filter {
                    if !low.contains(&f.to_ascii_lowercase()) {
                        continue;
                    }
                }
                plots.push(CropPlotCell {
                    pos: p,
                    crop_id: blk.block_id,
                    growth_age: 7,
                    max_age: 7,
                });
            }
        }
    }

    let farm_plan = plan_farm_cycle(&plots, 0, 0);
    if let Some(&target_pos) = farm_plan.harvest_and_replant.first() {
        out.push(WireMessage::MotorCommand {
            action_id: seq(),
            kind: MotorKind::DigBlock,
            pos: Some(target_pos),
            face: Some(BlockFace::Up),
            block_state: None,
            entity_id: None,
            hotbar_slot: None,
            look_yaw: bot.yaw,
            look_pitch: bot.pitch,
        });
        world.set_block(&bot.dimension, target_pos, myriad_nav::BlockProfile::air());
        let seed_id = plots
            .iter()
            .find(|c| c.pos == target_pos)
            .map(|c| c.crop_id.clone())
            .unwrap_or_else(|| "minecraft:wheat".into());
        out.push(WireMessage::MotorCommand {
            action_id: seq(),
            kind: MotorKind::PlaceBlockState,
            pos: Some(target_pos),
            face: Some(BlockFace::Up),
            block_state: Some(seed_id),
            entity_id: None,
            hotbar_slot: None,
            look_yaw: bot.yaw,
            look_pitch: bot.pitch,
        });
        *harvested += 1;
        return *harvested >= 8;
    }

    if plan.step_ticks == 1 {
        let query = crop_filter.unwrap_or_else(|| "wheat".into());
        out.push(WireMessage::UniversalCommand {
            action_id: seq(),
            action_kind: "bot.gather_nearest".into(),
            payload_json: serde_json::json!({
                "query": query,
                "radius": 16,
                "mineIfInReach": true
            })
            .to_string(),
        });
    }
    plan.step_ticks >= 12 || *harvested > 0
}

pub fn step_roll_villager(
    plan: &HtnPlan,
    bot: &ConnectedBotState,
    enchantment: &str,
    min_level: u16,
    attempts: &mut u16,
    seq: &mut impl FnMut() -> u64,
    out: &mut Vec<WireMessage>,
) -> bool {
    if plan.step_ticks % 4 == 1 {
        let station = bot.pos.to_block_pos().offset(1, 0, 0);
        out.push(WireMessage::MotorCommand {
            action_id: seq(),
            kind: MotorKind::DigBlock,
            pos: Some(station),
            face: Some(BlockFace::Up),
            block_state: None,
            entity_id: None,
            hotbar_slot: None,
            look_yaw: bot.yaw,
            look_pitch: bot.pitch,
        });
        out.push(WireMessage::MotorCommand {
            action_id: seq(),
            kind: MotorKind::PlaceBlockState,
            pos: Some(station),
            face: Some(BlockFace::Up),
            block_state: Some("minecraft:lectern".into()),
            entity_id: None,
            hotbar_slot: None,
            look_yaw: bot.yaw,
            look_pitch: bot.pitch,
        });
        out.push(WireMessage::UniversalCommand {
            action_id: seq(),
            action_kind: "bot.look_at".into(),
            payload_json: serde_json::json!({
                "enchantment": enchantment,
                "min_level": min_level,
                "attempt": *attempts
            })
            .to_string(),
        });
        *attempts += 1;
    }
    *attempts >= 3 || plan.step_ticks >= 14
}

pub fn step_withdraw_chest(
    plan: &HtnPlan,
    bot: &ConnectedBotState,
    item_query: &str,
    qty: u32,
    seq: &mut impl FnMut() -> u64,
    out: &mut Vec<WireMessage>,
) -> bool {
    if plan.step_ticks == 1 {
        let ops = plan_mouse_tweaks_bulk_move(
            &bot.slots,
            item_query,
            &KinematicsPolicy::default(),
        );
        if !ops.is_empty() {
            out.push(WireMessage::ContainerClickBatch {
                action_id: seq(),
                container_id: 0,
                ops,
            });
        }
        out.push(WireMessage::UniversalCommand {
            action_id: seq(),
            action_kind: "bot.drop_to_player".into(),
            payload_json: serde_json::json!({
                "item": item_query,
                "qty": qty,
                "withdraw": true
            })
            .to_string(),
        });
    }
    plan.step_ticks >= 3
}

pub fn step_collect_drops(
    plan: &HtnPlan,
    radius: u32,
    seq: &mut impl FnMut() -> u64,
    out: &mut Vec<WireMessage>,
) -> bool {
    if plan.step_ticks == 1 {
        out.push(WireMessage::UniversalCommand {
            action_id: seq(),
            action_kind: "bot.gather_nearest".into(),
            payload_json: serde_json::json!({
                "query": "item_drop",
                "radius": radius,
                "mineIfInReach": false
            })
            .to_string(),
        });
    }
    plan.step_ticks >= 4
}
