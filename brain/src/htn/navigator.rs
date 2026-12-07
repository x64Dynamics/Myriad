use super::HtnStepContext;
use crate::engine::ConnectedBotState;
use myriad_nav::{plan_path, GoalNear, NavCapabilities, NavPlanConfig, VoxelWorldCache};
use myriad_wire::{BlockPos, MovementKindWire, Vec3d, WaypointNode};

pub fn build_bot_nav_capabilities(bot: &ConnectedBotState, now_ms: u64) -> NavCapabilities {
    let mut has_elytra = false;
    let mut has_rockets = false;
    let mut has_jetpack_fuel = false;
    let mut has_water_bucket = false;
    let mut throwaway_blocks: u32 = 0;
    let mut tool_speed: f32 = 4.0;

    for s in &bot.slots {
        if s.count == 0 {
            continue;
        }
        let id = s.item_id.to_ascii_lowercase();
        if id.contains("elytra") {
            has_elytra = true;
        } else if id.contains("firework_rocket") {
            has_rockets = true;
        } else if id.contains("jetpack") {
            has_jetpack_fuel = true;
        } else if id.contains("water_bucket") {
            has_water_bucket = true;
        } else if matches!(
            id.as_str(),
            "minecraft:cobblestone"
                | "minecraft:dirt"
                | "minecraft:netherrack"
                | "minecraft:cobbled_deepslate"
                | "minecraft:oak_planks"
                | "minecraft:stone"
        ) {
            throwaway_blocks = throwaway_blocks.saturating_add(s.count as u32).min(512);
        }
        if id.contains("netherite_pickaxe") || id.contains("diamond_pickaxe") {
            tool_speed = tool_speed.max(8.0);
        } else if id.contains("iron_pickaxe") {
            tool_speed = tool_speed.max(6.0);
        }
    }

    let task_low = bot
        .active_task
        .as_deref()
        .unwrap_or("")
        .to_ascii_lowercase();
    let breaking_task = task_low.contains("mine")
        || task_low.contains("gather")
        || task_low.contains("clear")
        || task_low.contains("quarry")
        || task_low.contains("dig")
        || task_low.contains("excavat")
        || bot.pos.y < 58.0;

    NavCapabilities {
        bot_id: bot.bot_id.clone(),
        now_ms,
        tool_speed,
        has_water_bucket,
        throwaway_blocks,
        has_jetpack_fuel,
        has_elytra_rockets: has_elytra && has_rockets,
        allow_break: breaking_task,
        allow_place: false,
        ..Default::default()
    }
}

/// Computes an A* path if terrain is loaded, or synthesizes an obstacle-aware 3D Elytra glide
/// or ground waypoint trail so bots begin moving cleanly without stalling.
pub fn compute_resilient_waypoints_with_caps(
    world: &VoxelWorldCache,
    dim: &str,
    from: Vec3d,
    target: BlockPos,
    radius: i32,
    caps: &NavCapabilities,
) -> Vec<WaypointNode> {
    let start_raw = from.to_block_pos();
    let start_y = find_surface_y_near(world, dim, start_raw.x, start_raw.y, start_raw.z)
        .unwrap_or(start_raw.y);
    let start_block = BlockPos::new(start_raw.x, start_y, start_raw.z);
    let target_y = find_surface_y_near(world, dim, target.x, target.y, target.z)
        .unwrap_or(target.y);
    let snapped_target = BlockPos::new(target.x, target_y, target.z);
    let goal = GoalNear::new(dim.to_string(), snapped_target, radius);
    let astar_res = plan_path(world, dim, start_block, &goal, caps, &NavPlanConfig::default());
    if astar_res.waypoints.len() > 1 {
        let mut wps = astar_res.waypoints;
        if ((wps[0].pos.x as f64 + 0.5 - from.x).hypot(wps[0].pos.z as f64 + 0.5 - from.z)) < 0.85
            && (wps[0].pos.y as f64 - from.y).abs() <= 1.5
        {
            wps.remove(0);
        }
        return wps;
    }

    let dx = (snapped_target.x as f64 + 0.5) - from.x;
    let dz = (snapped_target.z as f64 + 0.5) - from.z;
    let horiz = (dx * dx + dz * dz).sqrt();

    if horiz >= 16.0 && caps.has_elytra_rockets {
        let ux = dx / horiz.max(1e-4);
        let uz = dz / horiz.max(1e-4);
        let cruise_y = start_y.max(snapped_target.y) + 10;
        let mut nodes = Vec::new();
        nodes.push(WaypointNode {
            pos: BlockPos::new(
                (from.x + ux * 3.0).round() as i32,
                start_y + 4,
                (from.z + uz * 3.0).round() as i32,
            ),
            movement_kind: MovementKindWire::ElytraGlide,
            look_yaw: 0.0,
            look_pitch: -30.0,
            target_face: None,
        });
        let cruise_segs = ((horiz / 6.0).ceil() as usize).clamp(1, 20);
        for i in 1..cruise_segs {
            let t = (i as f64) / (cruise_segs as f64);
            nodes.push(WaypointNode {
                pos: BlockPos::new(
                    (from.x + dx * t).round() as i32,
                    cruise_y,
                    (from.z + dz * t).round() as i32,
                ),
                movement_kind: MovementKindWire::ElytraGlide,
                look_yaw: 0.0,
                look_pitch: -3.0,
                target_face: None,
            });
        }
        nodes.push(WaypointNode {
            pos: snapped_target,
            movement_kind: MovementKindWire::ElytraGlide,
            look_yaw: 0.0,
            look_pitch: 15.0,
            target_face: None,
        });
        return nodes;
    }

    let segs = ((horiz / 3.0).ceil() as usize).clamp(1, 24);
    let mut nodes = Vec::with_capacity(segs + 1);
    for i in 1..=segs {
        let t = (i as f64) / (segs as f64);
        let wx = (from.x + dx * t).floor() as i32;
        let wz = (from.z + dz * t).floor() as i32;
        let est_y = (from.y + ((snapped_target.y as f64) - from.y) * t).round() as i32;
        let wy = find_surface_y_near(world, dim, wx, est_y, wz).unwrap_or(est_y);
        nodes.push(WaypointNode {
            pos: BlockPos::new(wx, wy, wz),
            movement_kind: MovementKindWire::Traverse,
            look_yaw: 0.0,
            look_pitch: 0.0,
            target_face: None,
        });
    }
    nodes
}

pub fn compute_resilient_waypoints(
    world: &VoxelWorldCache,
    dim: &str,
    bot_id: &str,
    from: Vec3d,
    target: BlockPos,
    radius: i32,
    now_ms: u64,
) -> Vec<WaypointNode> {
    let caps = NavCapabilities {
        bot_id: bot_id.to_string(),
        now_ms,
        allow_break: false,
        allow_place: false,
        ..Default::default()
    };
    compute_resilient_waypoints_with_caps(world, dim, from, target, radius, &caps)
}

pub fn find_surface_y_near(
    world: &VoxelWorldCache,
    dim: &str,
    x: i32,
    ref_y: i32,
    z: i32,
) -> Option<i32> {
    for dy in [0, 1, -1, 2, -2, 3, -3, 4, -4, 5, -5, 6, -6, 7, 8] {
        let y = ref_y + dy;
        let ground = world.get_block(dim, BlockPos::new(x, y - 1, z))?;
        let feet = world.get_block(dim, BlockPos::new(x, y, z))?;
        let head = world.get_block(dim, BlockPos::new(x, y + 1, z))?;
        if ground.is_solid() && feet.is_passable() && head.is_passable() {
            return Some(y);
        }
    }
    None
}

pub fn resolve_live_player_pos(
    ctx: &HtnStepContext<'_>,
    dim: &str,
    preferred_player: &str,
) -> Option<Vec3d> {
    if let Some((pdim, ppos)) = ctx.player_positions.get(preferred_player) {
        if pdim == dim {
            return Some(*ppos);
        }
    }
    for (pdim, ppos) in ctx.player_positions.values() {
        if pdim == dim {
            return Some(*ppos);
        }
    }
    None
}
