use super::navigator::{
    compute_resilient_waypoints_with_caps, find_surface_y_near, resolve_live_player_pos,
};
use super::{make_step, HtnPlan, HtnStageKind, HtnStepContext};
use crate::engine::ConnectedBotState;
use myriad_nav::{NavCapabilities, VoxelWorldCache};
use myriad_wire::{BlockFace, BlockPos, MotorKind, Vec3d, WireMessage};

pub fn maybe_inject_overflow_detour(
    plan: &mut HtnPlan,
    bot: &ConnectedBotState,
    base_chest: Option<BlockPos>,
    out: &mut Vec<WireMessage>,
) {
    let occupied_main = bot
        .slots
        .iter()
        .filter(|s| s.count > 0 && s.slot >= 0 && s.slot < 36)
        .count();
    if occupied_main >= 34 && !plan.detour_injected {
        let is_nav = matches!(
            plan.steps.get(plan.current_step).map(|s| &s.kind),
            Some(
                HtnStageKind::NavigateNear { .. }
                    | HtnStageKind::DigTarget { .. }
                    | HtnStageKind::GatherBlockLoop { .. }
            )
        );
        if is_nav {
            plan.detour_injected = true;
            let chest = base_chest.unwrap_or_else(|| bot.pos.to_block_pos());
            let detour = vec![
                make_step("Detour: Inventory Full -> Base Chest", HtnStageKind::NavigateNear { target: chest, radius: 2 }),
                make_step("Detour: Open Deposit Chest", HtnStageKind::InteractContainer { pos: chest }),
                make_step("Detour: Deposit & Sort Overflow", HtnStageKind::SortOrDepositContainer { mode: "deposit_overflow".into() }),
            ];
            let insert_idx = plan.current_step;
            for (i, dstep) in detour.into_iter().enumerate() {
                plan.steps.insert(insert_idx + i, dstep);
            }
            plan.step_ticks = 0;
            out.push(WireMessage::SendChatOut {
                message: format!(
                    "[{}] Pack is getting full ({}/36) - dropping spare gear off at ({},{},{})",
                    bot.bot_name, occupied_main, chest.x, chest.y, chest.z
                ),
            });
        }
    }
}

pub fn step_navigate_near(
    plan: &HtnPlan,
    bot: &ConnectedBotState,
    world: &VoxelWorldCache,
    caps: &NavCapabilities,
    target: BlockPos,
    radius: u32,
    first_tick: bool,
    seq: &mut impl FnMut() -> u64,
    out: &mut Vec<WireMessage>,
) -> bool {
    let eff_y = find_surface_y_near(world, &bot.dimension, target.x, target.y, target.z).unwrap_or(target.y);
    let eff_target = BlockPos::new(target.x, eff_y, target.z);
    let dx = bot.pos.x - (eff_target.x as f64 + 0.5);
    let dy = bot.pos.y - eff_target.y as f64;
    let dz = bot.pos.z - (eff_target.z as f64 + 0.5);
    let horiz = (dx * dx + dz * dz).sqrt();
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    let max_ticks = (dist * 10.0 + 180.0).clamp(180.0, 600.0) as u32;

    if first_tick || (plan.step_ticks % 10 == 0 && horiz > radius as f64 + 0.8) {
        let waypoints = compute_resilient_waypoints_with_caps(
            world, &bot.dimension, bot.pos, eff_target, radius as i32, caps,
        );
        if !waypoints.is_empty() {
            out.push(WireMessage::SetWaypointPath {
                path_id: seq(),
                dimension: plan.dimension.clone(),
                nodes: waypoints,
            });
        }
    }
    let arrived = horiz <= (radius as f64 + 1.1) && dy.abs() <= 3.0;
    let timed_out = plan.step_ticks >= max_ticks;
    if arrived || timed_out {
        if timed_out && !arrived && horiz > (radius as f64 + 3.0) {
            out.push(WireMessage::SendChatOut {
                message: format!(
                    "[{}] Couldn't reach ({},{},{}) cleanly (stopped {:.0}m away) - logged obstacle for rerouting.",
                    bot.bot_name, eff_target.x, eff_target.y, eff_target.z, horiz
                ),
            });
        }
        out.push(WireMessage::SetWaypointPath {
            path_id: seq(),
            dimension: plan.dimension.clone(),
            nodes: vec![],
        });
        return true;
    }
    false
}

pub fn step_follow_or_guard(
    plan: &HtnPlan,
    bot: &ConnectedBotState,
    world: &VoxelWorldCache,
    caps: &NavCapabilities,
    ctx: &HtnStepContext<'_>,
    player: &str,
    step_idx: usize,
    first_tick: bool,
    seq: &mut impl FnMut() -> u64,
    out: &mut Vec<WireMessage>,
) {
    let is_guard = matches!(plan.steps[step_idx].kind, HtnStageKind::GuardLoop { .. });
    if let Some(ppos) = resolve_live_player_pos(ctx, &bot.dimension, player) {
        let dist = bot.pos.distance(ppos);
        if dist > 3.2 && (first_tick || plan.step_ticks % 4 == 0) {
            let waypoints = compute_resilient_waypoints_with_caps(
                world, &bot.dimension, bot.pos, ppos.to_block_pos(), 2, caps,
            );
            if !waypoints.is_empty() {
                out.push(WireMessage::SetWaypointPath {
                    path_id: seq(),
                    dimension: plan.dimension.clone(),
                    nodes: waypoints,
                });
            }
        } else if dist <= 3.2 && plan.step_ticks % 6 == 0 {
            out.push(WireMessage::SetWaypointPath {
                path_id: seq(),
                dimension: plan.dimension.clone(),
                nodes: vec![],
            });
            out.push(WireMessage::UniversalCommand {
                action_id: seq(),
                action_kind: "bot.look_at".into(),
                payload_json: serde_json::json!({ "player": player }).to_string(),
            });
        }
    }
    if is_guard && plan.step_ticks % 4 == 0 {
        out.push(WireMessage::UniversalCommand {
            action_id: seq(),
            action_kind: "bot.attack_nearest_hostile".into(),
            payload_json: serde_json::json!({ "radius": 10.0 }).to_string(),
        });
    }
}

pub struct GatherStepOut {
    pub done: bool,
    pub aborted_not_found: bool,
    pub gathered: u32,
    pub active_block: Option<BlockPos>,
    pub dig_ticks_left: u8,
    pub pickup_target: Option<BlockPos>,
}

#[allow(clippy::too_many_arguments)]
pub fn step_gather_loop(
    plan: &HtnPlan,
    bot: &ConnectedBotState,
    world: &VoxelWorldCache,
    caps: &NavCapabilities,
    item_query: &str,
    target_qty: u32,
    mut gathered: u32,
    mut active_block: Option<BlockPos>,
    mut dig_ticks_left: u8,
    mut pickup_target: Option<BlockPos>,
    seq: &mut impl FnMut() -> u64,
    out: &mut Vec<WireMessage>,
) -> GatherStepOut {
    let is_protocol = bot.body_kind == myriad_wire::BodyKind::Protocol;

    if let Some(ppos) = pickup_target {
        let dx = bot.pos.x - (ppos.x as f64 + 0.5);
        let dz = bot.pos.z - (ppos.z as f64 + 0.5);
        let h_dist = (dx * dx + dz * dz).sqrt();
        if (h_dist <= 1.35 && (bot.pos.y - ppos.y as f64).abs() <= 1.8) || dig_ticks_left == 0 {
            pickup_target = None;
            dig_ticks_left = 0;
            gathered += 1;
            if gathered >= target_qty {
                out.push(WireMessage::SetWaypointPath {
                    path_id: seq(),
                    dimension: plan.dimension.clone(),
                    nodes: vec![],
                });
                return GatherStepOut {
                    done: true,
                    aborted_not_found: false,
                    gathered,
                    active_block,
                    dig_ticks_left,
                    pickup_target,
                };
            }
        } else {
            dig_ticks_left -= 1;
            if dig_ticks_left % 3 == 2 {
                let waypoints = compute_resilient_waypoints_with_caps(
                    world, &bot.dimension, bot.pos, ppos, 0, caps,
                );
                if !waypoints.is_empty() {
                    out.push(WireMessage::SetWaypointPath {
                        path_id: seq(),
                        dimension: plan.dimension.clone(),
                        nodes: waypoints,
                    });
                }
            }
            return GatherStepOut {
                done: false,
                aborted_not_found: false,
                gathered,
                active_block,
                dig_ticks_left,
                pickup_target,
            };
        }
    }

    if active_block.is_none() {
        let found = world
            .find_nearest_block_matching(&bot.dimension, bot.pos.to_block_pos(), item_query, 64, 28)
            .or_else(|| {
                if item_query.contains("log") || item_query.contains("wood") {
                    world.find_nearest_block_matching(&bot.dimension, bot.pos.to_block_pos(), "_log", 64, 28)
                } else {
                    None
                }
            });
        if let Some((found_pos, _)) = found {
            let mut dig_target = found_pos;
            if bot.pos.y > found_pos.y as f64 + 0.8 {
                let top_y = (bot.pos.y.floor() as i32 + 1).min(found_pos.y + 5);
                for cy in (found_pos.y + 1..=top_y).rev() {
                    let cand = BlockPos::new(found_pos.x, cy, found_pos.z);
                    if let Some(prof) = world.get_block(&bot.dimension, cand) {
                        if prof.is_solid() && prof.block_id.contains("leaves") {
                            dig_target = cand;
                            break;
                        }
                    }
                }
            }
            active_block = Some(dig_target);
            dig_ticks_left = 0;
            let waypoints = compute_resilient_waypoints_with_caps(
                world, &bot.dimension, bot.pos, dig_target, 2, caps,
            );
            if !waypoints.is_empty() {
                out.push(WireMessage::SetWaypointPath {
                    path_id: seq(),
                    dimension: plan.dimension.clone(),
                    nodes: waypoints,
                });
            }
        } else if plan.step_ticks == 4 {
            let explore_pos = BlockPos::new(bot.pos.x.round() as i32 + 20, bot.pos.y.round() as i32, bot.pos.z.round() as i32 + 20);
            let waypoints = compute_resilient_waypoints_with_caps(
                world, &bot.dimension, bot.pos, explore_pos, 2, caps,
            );
            if !waypoints.is_empty() {
                out.push(WireMessage::SetWaypointPath {
                    path_id: seq(),
                    dimension: plan.dimension.clone(),
                    nodes: waypoints,
                });
            }
        } else if plan.step_ticks % 6 == 1 {
            let q = if plan.step_ticks >= 7 && (item_query.contains("log") || item_query.contains("wood")) {
                "log"
            } else {
                item_query
            };
            out.push(WireMessage::UniversalCommand {
                action_id: seq(),
                action_kind: "bot.gather_nearest".into(),
                payload_json: serde_json::json!({
                    "query": q, "radius": 32, "mineIfInReach": true
                })
                .to_string(),
            });
        }
    }

    if let Some(target_pos) = active_block {
        let eye = Vec3d::new(bot.pos.x, bot.pos.y + 1.62, bot.pos.z);
        let d = eye.distance(Vec3d::new(
            target_pos.x as f64 + 0.5,
            target_pos.y as f64 + 0.5,
            target_pos.z as f64 + 0.5,
        ));
        if d <= 4.3 {
            if dig_ticks_left == 0 {
                out.push(WireMessage::SetWaypointPath {
                    path_id: seq(),
                    dimension: plan.dimension.clone(),
                    nodes: vec![],
                });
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
                dig_ticks_left = if is_protocol { 18 } else { 1 };
            } else {
                dig_ticks_left -= 1;
                let server_broken = world
                    .get_block(&bot.dimension, target_pos)
                    .map(|b| !b.is_solid())
                    .unwrap_or(false);
                if server_broken || dig_ticks_left == 0 {
                    let was_target_material = world
                        .get_block(&bot.dimension, target_pos)
                        .map(|p| {
                            let bid = p.block_id.to_ascii_lowercase();
                            let ql = item_query.to_ascii_lowercase();
                            bid.contains(&ql) || ((ql.contains("log") || ql.contains("wood")) && bid.contains("log"))
                        })
                        .unwrap_or(true);
                    world.set_block(&bot.dimension, target_pos, myriad_nav::BlockProfile::air());
                    active_block = None;
                    if !was_target_material {
                        dig_ticks_left = 0;
                    } else if is_protocol {
                        pickup_target = Some(target_pos);
                        dig_ticks_left = 12;
                        let waypoints = compute_resilient_waypoints_with_caps(
                            world, &bot.dimension, bot.pos, target_pos, 0, caps,
                        );
                        if !waypoints.is_empty() {
                            out.push(WireMessage::SetWaypointPath {
                                path_id: seq(),
                                dimension: plan.dimension.clone(),
                                nodes: waypoints,
                            });
                        }
                    } else {
                        gathered += 1;
                        dig_ticks_left = 0;
                    }
                }
            }
        } else {
            dig_ticks_left = 0;
            if plan.step_ticks % 8 == 0 {
                let waypoints = compute_resilient_waypoints_with_caps(
                    world, &bot.dimension, bot.pos, target_pos, 2, caps,
                );
                if !waypoints.is_empty() {
                    out.push(WireMessage::SetWaypointPath {
                        path_id: seq(),
                        dimension: plan.dimension.clone(),
                        nodes: waypoints,
                    });
                }
            }
        }
    }

    let not_found_timeout = active_block.is_none() && pickup_target.is_none() && gathered == 0 && plan.step_ticks >= 32;
    if gathered >= target_qty || plan.step_ticks >= 480 || not_found_timeout {
        if not_found_timeout {
            let short = item_query.split(':').next_back().unwrap_or(item_query).replace('_', " ");
            out.push(WireMessage::SendChatOut {
                message: format!(
                    "[{}] Didn't spot any {} within 64 blocks right now - guide me near trees or ask me to explore.",
                    bot.bot_name, short
                ),
            });
        }
        out.push(WireMessage::SetWaypointPath {
            path_id: seq(),
            dimension: plan.dimension.clone(),
            nodes: vec![],
        });
        return GatherStepOut {
            done: true,
            aborted_not_found: not_found_timeout,
            gathered,
            active_block,
            dig_ticks_left,
            pickup_target,
        };
    }
    GatherStepOut {
        done: false,
        aborted_not_found: false,
        gathered,
        active_block,
        dig_ticks_left,
        pickup_target,
    }
}

pub fn step_explore(
    plan: &HtnPlan,
    bot: &ConnectedBotState,
    world: &VoxelWorldCache,
    caps: &NavCapabilities,
    origin: BlockPos,
    radius: u32,
    first_tick: bool,
    now_ms: u64,
    seq: &mut impl FnMut() -> u64,
    out: &mut Vec<WireMessage>,
) -> bool {
    let angle = ((now_ms % 360) as f64).to_radians();
    let dist = (radius as f64).clamp(8.0, 32.0);
    let tx = origin.x + (angle.cos() * dist).round() as i32;
    let tz = origin.z + (angle.sin() * dist).round() as i32;
    let ty = find_surface_y_near(world, &bot.dimension, tx, origin.y, tz).unwrap_or(origin.y);
    let target = BlockPos::new(tx, ty, tz);
    if first_tick {
        let waypoints = compute_resilient_waypoints_with_caps(
            world, &bot.dimension, bot.pos, target, 2, caps,
        );
        out.push(WireMessage::SetWaypointPath {
            path_id: seq(),
            dimension: plan.dimension.clone(),
            nodes: waypoints,
        });
    }
    let d = bot.pos.distance(Vec3d::new(target.x as f64 + 0.5, target.y as f64, target.z as f64 + 0.5));
    if d <= 3.0 || plan.step_ticks >= 60 {
        out.push(WireMessage::SetWaypointPath {
            path_id: seq(),
            dimension: plan.dimension.clone(),
            nodes: vec![],
        });
        return true;
    }
    false
}
