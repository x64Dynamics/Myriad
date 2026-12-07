use super::HtnPlan;
use crate::domains::redstone::{
    diagnose_redstone_faults, generate_chest_full_shutoff, generate_hopper_clock,
    generate_impulse_item_sorter, generate_super_smelter, plan_blueprint_build, Blueprint3D,
    BlueprintBlock,
};
use crate::engine::ConnectedBotState;
use myriad_nav::VoxelWorldCache;
use myriad_wire::{BlockFace, BlockPos, MotorKind, WireMessage};

pub fn step_diagnose_redstone(
    plan: &HtnPlan,
    bot: &ConnectedBotState,
    world: &VoxelWorldCache,
    origin: BlockPos,
    out: &mut Vec<WireMessage>,
) -> bool {
    if plan.step_ticks == 1 {
        let mut blocks = Vec::new();
        let mut sources = Vec::new();
        for dy in -2..=2 {
            for dx in -4..=4 {
                for dz in -4..=4 {
                    let wp = origin.offset(dx, dy, dz);
                    let blk = world.block_or_air(&bot.dimension, wp);
                    let low = blk.block_id.to_ascii_lowercase();
                    if low.contains("redstone")
                        || low.contains("repeater")
                        || low.contains("comparator")
                        || low.contains("lever")
                        || low.contains("piston")
                    {
                        let rel = BlockPos::new(dx, dy, dz);
                        if low.contains("redstone_block")
                            || low.contains("redstone_torch")
                            || low.contains("lever")
                        {
                            sources.push(rel);
                        }
                        blocks.push(BlueprintBlock {
                            rel_pos: rel,
                            block_id: blk.block_id,
                            facing: Some(BlockFace::North),
                            delay: 1,
                            subtract_mode: false,
                        });
                    }
                }
            }
        }
        let bp = Blueprint3D {
            name: "local_circuit".into(),
            size: BlockPos::new(9, 5, 9),
            blocks,
        };
        let faults = diagnose_redstone_faults(&bp, &sources);
        let msg = if faults.is_empty() {
            format!(
                "[{}] Scanned {} redstone blocks around ({},{},{}) - signal path looks healthy.",
                bot.bot_name, bp.blocks.len(), origin.x, origin.y, origin.z
            )
        } else {
            format!(
                "[{}] Detected {} redstone issue(s) near ({},{},{}): {} at ({},{},{}).",
                bot.bot_name,
                faults.len(),
                origin.x,
                origin.y,
                origin.z,
                faults[0].detail,
                origin.x + faults[0].pos.x,
                origin.y + faults[0].pos.y,
                origin.z + faults[0].pos.z
            )
        };
        out.push(WireMessage::SendChatOut { message: msg });
    }
    plan.step_ticks >= 2
}

pub fn step_build_multiblock(
    plan: &HtnPlan,
    bot: &ConnectedBotState,
    scheme_name: &str,
    origin: BlockPos,
    placed_idx: &mut u32,
    seq: &mut impl FnMut() -> u64,
    out: &mut Vec<WireMessage>,
) -> bool {
    let bp = build_blueprint_for_name(scheme_name);
    let ordered = plan_blueprint_build(&bp, origin);
    if ordered.is_empty() {
        return true;
    }
    let idx = *placed_idx as usize;
    if idx < ordered.len() && plan.step_ticks % 2 == 1 {
        let step_op = &ordered[idx];
        out.push(WireMessage::MotorCommand {
            action_id: seq(),
            kind: MotorKind::PlaceBlockState,
            pos: Some(step_op.world_pos),
            face: Some(step_op.click_face),
            block_state: Some(step_op.block_id.clone()),
            entity_id: None,
            hotbar_slot: None,
            look_yaw: bot.yaw,
            look_pitch: bot.pitch,
        });
        *placed_idx += 1;
    }
    *placed_idx as usize >= ordered.len() || plan.step_ticks >= 60
}

pub fn step_clear_volume(
    plan: &HtnPlan,
    bot: &ConnectedBotState,
    world: &VoxelWorldCache,
    origin: BlockPos,
    cleared: &mut u32,
    seq: &mut impl FnMut() -> u64,
    out: &mut Vec<WireMessage>,
) -> bool {
    if plan.step_ticks % 2 == 1 {
        let mut dug = false;
        'outer: for dy in (0..=2).rev() {
            for dx in -1..=1 {
                for dz in -1..=1 {
                    let wp = origin.offset(dx, dy, dz);
                    let blk = world.block_or_air(&bot.dimension, wp);
                    if blk.is_solid() && (blk.traits & myriad_wire::block_traits::UNBREAKABLE) == 0 {
                        out.push(WireMessage::MotorCommand {
                            action_id: seq(),
                            kind: MotorKind::DigBlock,
                            pos: Some(wp),
                            face: Some(BlockFace::Up),
                            block_state: None,
                            entity_id: None,
                            hotbar_slot: None,
                            look_yaw: bot.yaw,
                            look_pitch: bot.pitch,
                        });
                        world.set_block(&bot.dimension, wp, myriad_nav::BlockProfile::air());
                        *cleared += 1;
                        dug = true;
                        break 'outer;
                    }
                }
            }
        }
        if !dug {
            return true;
        }
    }
    *cleared >= 18 || plan.step_ticks >= 48
}

fn build_blueprint_for_name(name: &str) -> Blueprint3D {
    let low = name.to_ascii_lowercase();
    if low.contains("sorter") {
        return generate_impulse_item_sorter(3);
    }
    if low.contains("smelter") {
        return generate_super_smelter(3);
    }
    if low.contains("clock") {
        return generate_hopper_clock(8);
    }
    if low.contains("shutoff") {
        return generate_chest_full_shutoff();
    }
    let mut blocks = Vec::new();
    for x in 0..=2 {
        for z in 0..=2 {
            blocks.push(BlueprintBlock {
                rel_pos: BlockPos::new(x, 0, z),
                block_id: "minecraft:cobblestone".into(),
                facing: None,
                delay: 1,
                subtract_mode: false,
            });
            if (x == 0 || x == 2 || z == 0 || z == 2) && !(x == 1 && z == 0) {
                blocks.push(BlueprintBlock {
                    rel_pos: BlockPos::new(x, 1, z),
                    block_id: "minecraft:oak_planks".into(),
                    facing: None,
                    delay: 1,
                    subtract_mode: false,
                });
            }
        }
    }
    Blueprint3D {
        name: name.to_string(),
        size: BlockPos::new(3, 2, 3),
        blocks,
    }
}
