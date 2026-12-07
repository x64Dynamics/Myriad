use crate::cost::{break_cost_ticks, NavCapabilities};
use crate::world_cache::VoxelWorldCache;
use myriad_wire::{block_traits, BlockFace, BlockPos, MovementKindWire};

#[derive(Debug, Clone)]
pub struct MovementEdge {
    pub to_dim: String,
    pub to_pos: BlockPos,
    pub kind: MovementKindWire,
    pub cost: f32,
    pub look_yaw: f32,
    pub look_pitch: f32,
    pub target_face: Option<BlockFace>,
    pub blocks_to_break: Vec<BlockPos>,
    pub blocks_to_place: Vec<(BlockPos, BlockFace)>,
}

const WALK_COST: f32 = 4.633;
const SPRINT_COST: f32 = 3.56;
const DIAG_COST: f32 = 5.03;
const PILLAR_COST: f32 = 8.5;
const PLACE_BLOCK_COST: f32 = 4.2;

pub fn generate_neighbors(
    world: &VoxelWorldCache,
    dim: &str,
    pos: BlockPos,
    caps: &NavCapabilities,
) -> Vec<MovementEdge> {
    let mut out = Vec::with_capacity(24);
    let step_cost = if caps.sprint_allowed { SPRINT_COST } else { WALK_COST };

    let dirs = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    for &(dx, dz) in &dirs {
        let yaw = yaw_for(dx, dz);

        // 1. Traverse (flat)
        let flat = pos.offset(dx, 0, dz);
        if let Some(edge) = try_enter_with_support(
            world,
            dim,
            pos,
            flat,
            MovementKindWire::Traverse,
            step_cost,
            yaw,
            0.0,
            caps,
        ) {
            out.push(edge);
        }

        // 2. Ascend (dx, +1, dz)
        let asc = pos.offset(dx, 1, dz);
        if clear_head_cost(world, dim, pos.offset(0, 2, 0), caps).is_some() {
            if let Some(mut edge) = try_enter_with_support(
                world,
                dim,
                pos,
                asc,
                MovementKindWire::Ascend,
                step_cost + 3.8,
                yaw,
                -15.0,
                caps,
            ) {
                if let Some(hc) = clear_head_cost(world, dim, pos.offset(0, 2, 0), caps) {
                    if hc > 0.0 {
                        edge.blocks_to_break.push(pos.offset(0, 2, 0));
                        edge.cost += hc;
                    }
                    out.push(edge);
                }
            }
        }

        // 3. Descend (dx, -1, dz) or Fall (dx, -2..-16, dz)
        let desc = pos.offset(dx, -1, dz);
        if let Some(mut edge) = try_enter_no_support(
            world,
            dim,
            desc,
            MovementKindWire::Descend,
            step_cost + 2.2,
            yaw,
            18.0,
            caps,
        ) {
            if can_stand_at(world, dim, desc) {
                edge.cost += world.reservation_penalty(dim, desc, &caps.bot_id, caps.now_ms);
                out.push(edge);
            } else {
                // Fall further down
                let max_fall = if caps.has_water_bucket { 18 } else { 3 + caps.feather_falling_level as i32 * 2 };
                for drop in 2..=max_fall {
                    let land = pos.offset(dx, -drop, dz);
                    let check = land.offset(0, -1, 0);
                    if world.is_hazard(dim, land) || world.is_hazard(dim, check) {
                        break;
                    }
                    if !world.is_passable(dim, land) && !world.is_water(dim, land) {
                        break;
                    }
                    if world.is_solid(dim, check) || world.is_water(dim, land) {
                        let fall_cost = step_cost + (drop as f32) * 1.4
                            + if drop > 3 && !world.is_water(dim, land) { 5.0 } else { 0.0 };
                        out.push(MovementEdge {
                            to_dim: dim.to_string(),
                            to_pos: land,
                            kind: MovementKindWire::Fall,
                            cost: fall_cost,
                            look_yaw: yaw,
                            look_pitch: 65.0,
                            target_face: None,
                            blocks_to_break: Vec::new(),
                            blocks_to_place: Vec::new(),
                        });
                        break;
                    }
                }
            }
        }

        // 4. Parkour (2..=3 block horizontal gap)
        if caps.parkour_allowed && world.is_passable(dim, pos.offset(0, 2, 0)) {
            for gap in 2..=3 {
                let target = pos.offset(dx * gap, 0, dz * gap);
                let mid_clear = (1..gap).all(|g| {
                    let m = pos.offset(dx * g, 0, dz * g);
                    world.is_passable(dim, m)
                        && world.is_passable(dim, m.offset(0, 1, 0))
                        && world.is_passable(dim, m.offset(0, 2, 0))
                        && !world.is_solid(dim, m.offset(0, -1, 0))
                });
                if mid_clear
                    && world.is_passable(dim, target)
                    && world.is_passable(dim, target.offset(0, 1, 0))
                    && can_stand_at(world, dim, target)
                {
                    out.push(MovementEdge {
                        to_dim: dim.to_string(),
                        to_pos: target,
                        kind: MovementKindWire::Parkour,
                        cost: step_cost * (gap as f32) + 4.5,
                        look_yaw: yaw,
                        look_pitch: 0.0,
                        target_face: None,
                        blocks_to_break: Vec::new(),
                        blocks_to_place: Vec::new(),
                    });
                }
            }
        }
    }

    // 5. Diagonal moves
    for &(dx, dz) in &[(1, 1), (1, -1), (-1, 1), (-1, -1)] {
        let dst = pos.offset(dx, 0, dz);
        let side_a = pos.offset(dx, 0, 0);
        let side_b = pos.offset(0, 0, dz);
        let sides_ok = world.is_passable(dim, side_a)
            && world.is_passable(dim, side_a.offset(0, 1, 0))
            && world.is_passable(dim, side_b)
            && world.is_passable(dim, side_b.offset(0, 1, 0));
        if sides_ok
            && world.is_passable(dim, dst)
            && world.is_passable(dim, dst.offset(0, 1, 0))
            && can_stand_at(world, dim, dst)
        {
            out.push(MovementEdge {
                to_dim: dim.to_string(),
                to_pos: dst,
                kind: MovementKindWire::Diagonal,
                cost: DIAG_COST + world.reservation_penalty(dim, dst, &caps.bot_id, caps.now_ms),
                look_yaw: yaw_for(dx, dz),
                look_pitch: 0.0,
                target_face: None,
                blocks_to_break: Vec::new(),
                blocks_to_place: Vec::new(),
            });
        }
    }

    // 6. Pillar Up (0, +1, 0)
    if caps.allow_place && caps.throwaway_blocks > 0 && !world.is_protected(dim, pos) {
        let up_feet = pos.offset(0, 1, 0);
        let up_head = pos.offset(0, 2, 0);
        let place_spot = pos;
        if let Some(head_break) = clear_head_cost(world, dim, up_head, caps) {
            if (world.is_passable(dim, up_feet) || clear_head_cost(world, dim, up_feet, caps).is_some())
                && world.is_solid(dim, pos.offset(0, -1, 0))
            {
                let mut to_break = Vec::new();
                if head_break > 0.0 {
                    to_break.push(up_head);
                }
                out.push(MovementEdge {
                    to_dim: dim.to_string(),
                    to_pos: up_feet,
                    kind: MovementKindWire::Pillar,
                    cost: PILLAR_COST + head_break,
                    look_yaw: 0.0,
                    look_pitch: 89.0,
                    target_face: Some(BlockFace::Up),
                    blocks_to_break: to_break,
                    blocks_to_place: vec![(place_spot, BlockFace::Up)],
                });
            }
        }
    }

    // 7. Downward dig (0, -1, 0)
    let down = pos.offset(0, -1, 0);
    let below_down = pos.offset(0, -2, 0);
    if !world.is_hazard(dim, down) && !world.is_hazard(dim, below_down) && !world.has_lava_adjacent(dim, down) {
        let down_prof = world.block_or_air(dim, down);
        if let Some(bc) = break_cost_ticks(world, dim, down, &down_prof, caps) {
            if world.is_solid(dim, below_down) || world.is_climbable_block(dim, down) {
                let mut to_break = Vec::new();
                if bc > 0.0 {
                    to_break.push(down);
                }
                out.push(MovementEdge {
                    to_dim: dim.to_string(),
                    to_pos: down,
                    kind: MovementKindWire::Downward,
                    cost: bc + 2.5,
                    look_yaw: 0.0,
                    look_pitch: 85.0,
                    target_face: Some(BlockFace::Up),
                    blocks_to_break: to_break,
                    blocks_to_place: Vec::new(),
                });
            }
        }
    }

    // 8. Climbable Ladder / Vine Up & Down
    if world.is_climbable_block(dim, pos) {
        let up = pos.offset(0, 1, 0);
        if world.is_passable(dim, up.offset(0, 1, 0)) && !world.is_hazard(dim, up) {
            out.push(MovementEdge {
                to_dim: dim.to_string(),
                to_pos: up,
                kind: MovementKindWire::Swim,
                cost: 4.5,
                look_yaw: 0.0,
                look_pitch: -30.0,
                target_face: None,
                blocks_to_break: Vec::new(),
                blocks_to_place: Vec::new(),
            });
        }
    }

    // 9. Modded: Elevator Hop (block underneath is ELEVATOR)
    let under = pos.offset(0, -1, 0);
    let under_prof = world.block_or_air(dim, under);
    if (under_prof.traits & block_traits::ELEVATOR) != 0 {
        for target_elev_y in world.elevator_targets(dim, pos.x, under.y, pos.z) {
            let stand_pos = BlockPos::new(pos.x, target_elev_y + 1, pos.z);
            if world.is_passable(dim, stand_pos) && world.is_passable(dim, stand_pos.offset(0, 1, 0)) {
                out.push(MovementEdge {
                    to_dim: dim.to_string(),
                    to_pos: stand_pos,
                    kind: MovementKindWire::ElevatorHop,
                    cost: 2.0,
                    look_yaw: 0.0,
                    look_pitch: if target_elev_y > under.y { -80.0 } else { 80.0 },
                    target_face: None,
                    blocks_to_break: Vec::new(),
                    blocks_to_place: Vec::new(),
                });
            }
        }
    }

    // 10. Modded: Waystones (adjacent to a known WaystoneNode)
    let all_waystones = world.waystones_in_dim(dim);
    if let Some(_near_ws) = all_waystones.iter().find(|w| w.pos.manhattan(pos) <= 2) {
        for dst in &all_waystones {
            if dst.pos.manhattan(pos) > 3 && caps.xp_levels >= 1 {
                let stand = dst.pos.offset(1, 0, 0);
                out.push(MovementEdge {
                    to_dim: dst.dim.clone(),
                    to_pos: stand,
                    kind: MovementKindWire::WaystoneJump,
                    cost: 8.0,
                    look_yaw: 0.0,
                    look_pitch: 0.0,
                    target_face: None,
                    blocks_to_break: Vec::new(),
                    blocks_to_place: Vec::new(),
                });
            }
        }
    }

    // 11. Nether/Modded Portal Cross
    for link in world.portals_from(dim, pos) {
        out.push(MovementEdge {
            to_dim: link.dst_dim,
            to_pos: link.dst_pos,
            kind: MovementKindWire::NetherPortalCross,
            cost: 10.0,
            look_yaw: 0.0,
            look_pitch: 0.0,
            target_face: None,
            blocks_to_break: Vec::new(),
            blocks_to_place: Vec::new(),
        });
    }

    // 12. Modded: Create Conveyor Belt Ride
    if let Some((bx, bz)) = under_prof.belt_dir {
        let belt_dst = pos.offset(bx as i32, 0, bz as i32);
        if world.is_passable(dim, belt_dst) && world.is_passable(dim, belt_dst.offset(0, 1, 0)) {
            out.push(MovementEdge {
                to_dim: dim.to_string(),
                to_pos: belt_dst,
                kind: MovementKindWire::CreateBeltRide,
                cost: 1.8,
                look_yaw: yaw_for(bx as i32, bz as i32),
                look_pitch: 0.0,
                target_face: None,
                blocks_to_break: Vec::new(),
                blocks_to_place: Vec::new(),
            });
        }
    }

    // 13. Modded: Jetpack Ascend
    if caps.has_jetpack_fuel {
        let up = pos.offset(0, 1, 0);
        if world.is_passable(dim, up) && world.is_passable(dim, up.offset(0, 1, 0)) {
            out.push(MovementEdge {
                to_dim: dim.to_string(),
                to_pos: up,
                kind: MovementKindWire::JetpackAscend,
                cost: 3.4,
                look_yaw: 0.0,
                look_pitch: 0.0,
                target_face: None,
                blocks_to_break: Vec::new(),
                blocks_to_place: Vec::new(),
            });
        }
    }

    // 14. Elytra 3D Aerial Takeoff / Glide / Descent
    if caps.has_elytra_rockets {
        let airborne = !can_stand_at(world, dim, pos);
        let head_clear = !world.is_solid(dim, pos.offset(0, 1, 0))
            && !world.is_solid(dim, pos.offset(0, 2, 0))
            && !world.is_hazard(dim, pos.offset(0, 1, 0))
            && !world.is_hazard(dim, pos.offset(0, 2, 0));
        if head_clear {
            let dirs8 = [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (1, -1),
                (-1, 1),
                (-1, -1),
            ];
            let profiles: &[(i32, i32, f32, f32, bool)] = &[
                // (step_xz, dy, cost_mult, pitch, require_airborne_or_open)
                (3, 2, 1.35, -28.0, false),  // Rocket climb / takeoff
                (4, 3, 1.35, -28.0, false),  // Extended rocket climb
                (4, 0, 1.05, -4.0, false),   // Level cruise / open launch
                (4, -1, 1.05, 8.0, false),   // Shallow glide
                (3, -2, 1.15, 22.0, airborne), // Steep descent / flare landing
            ];
            for &(dx, dz) in &dirs8 {
                let yaw = yaw_for(dx, dz);
                for &(step, dy, mult, pitch, need_air) in profiles {
                    if need_air && !airborne {
                        continue;
                    }
                    let mid = pos.offset((dx * step) / 2, dy / 2, (dz * step) / 2);
                    let dst = pos.offset(dx * step, dy, dz * step);
                    if dy >= 2
                        && (world.is_solid(dim, pos.offset(0, 3, 0))
                            || world.is_hazard(dim, pos.offset(0, 3, 0)))
                    {
                        continue;
                    }
                    let mid_ok = world.is_passable(dim, mid)
                        && world.is_passable(dim, mid.offset(0, 1, 0))
                        && !world.is_hazard(dim, mid);
                    let dst_ok = world.is_passable(dim, dst)
                        && world.is_passable(dim, dst.offset(0, 1, 0))
                        && !world.is_hazard(dim, dst)
                        && !world.is_hazard(dim, dst.offset(0, -1, 0));
                    if !mid_ok || !dst_ok {
                        continue;
                    }
                    // On ground, only allow level glide off a ledge or toward open drop/airspace
                    if !airborne && dy <= 0 && can_stand_at(world, dim, mid) && can_stand_at(world, dim, dst) {
                        continue;
                    }
                    let horiz = (((dx * step).pow(2) + (dz * step).pow(2)) as f32).sqrt();
                    let dist3d = (horiz * horiz + (dy as f32).powi(2)).sqrt();
                    out.push(MovementEdge {
                        to_dim: dim.to_string(),
                        to_pos: dst,
                        kind: MovementKindWire::ElytraGlide,
                        cost: dist3d * mult,
                        look_yaw: yaw,
                        look_pitch: pitch,
                        target_face: None,
                        blocks_to_break: Vec::new(),
                        blocks_to_place: Vec::new(),
                    });
                }
            }
        }
    }

    for edge in &mut out {
        if edge.to_dim == dim {
            edge.cost *= world.trail_cost_multiplier(dim, edge.to_pos);
            edge.cost += world.spatial_penalty(dim, edge.to_pos, caps.now_ms);
        }
    }

    out
}

trait ClimbableExt {
    fn is_climbable_block(&self, dim: &str, pos: BlockPos) -> bool;
}

impl ClimbableExt for VoxelWorldCache {
    fn is_climbable_block(&self, dim: &str, pos: BlockPos) -> bool {
        self.get_block(dim, pos).map(|b| b.is_climbable()).unwrap_or(false)
    }
}

fn can_stand_at(world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> bool {
    let below = pos.offset(0, -1, 0);
    world.is_solid(dim, below) || world.is_water(dim, pos) || world.is_climbable_block(dim, pos)
}

fn clear_head_cost(world: &VoxelWorldCache, dim: &str, pos: BlockPos, caps: &NavCapabilities) -> Option<f32> {
    let prof = world.block_or_air(dim, pos);
    break_cost_ticks(world, dim, pos, &prof, caps)
}

#[allow(clippy::too_many_arguments)]
fn try_enter_with_support(
    world: &VoxelWorldCache,
    dim: &str,
    _from: BlockPos,
    to: BlockPos,
    kind: MovementKindWire,
    base_cost: f32,
    yaw: f32,
    pitch: f32,
    caps: &NavCapabilities,
) -> Option<MovementEdge> {
    let mut edge = try_enter_no_support(world, dim, to, kind, base_cost, yaw, pitch, caps)?;
    if can_stand_at(world, dim, to) {
        edge.cost += world.reservation_penalty(dim, to, &caps.bot_id, caps.now_ms);
        return Some(edge);
    }
    // Bridge / place block beneath if allowed and not in a protected zone
    let support = to.offset(0, -1, 0);
    if caps.allow_place
        && caps.throwaway_blocks > 0
        && !world.is_protected(dim, support)
        && world.is_passable(dim, support)
    {
        edge.cost += PLACE_BLOCK_COST + world.reservation_penalty(dim, to, &caps.bot_id, caps.now_ms);
        edge.blocks_to_place.push((support, BlockFace::Up));
        return Some(edge);
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn try_enter_no_support(
    world: &VoxelWorldCache,
    dim: &str,
    to: BlockPos,
    kind: MovementKindWire,
    base_cost: f32,
    yaw: f32,
    pitch: f32,
    caps: &NavCapabilities,
) -> Option<MovementEdge> {
    let feet = world.block_or_air(dim, to);
    let head = world.block_or_air(dim, to.offset(0, 1, 0));
    if feet.is_hazard() || head.is_hazard() || world.is_hazard(dim, to.offset(0, -1, 0)) {
        return None;
    }
    let c_feet = break_cost_ticks(world, dim, to, &feet, caps)?;
    let c_head = break_cost_ticks(world, dim, to.offset(0, 1, 0), &head, caps)?;
    let mut to_break = Vec::new();
    if c_feet > 0.0 {
        to_break.push(to);
    }
    if c_head > 0.0 {
        to_break.push(to.offset(0, 1, 0));
    }
    Some(MovementEdge {
        to_dim: dim.to_string(),
        to_pos: to,
        kind,
        cost: base_cost + c_feet + c_head,
        look_yaw: yaw,
        look_pitch: pitch,
        target_face: None,
        blocks_to_break: to_break,
        blocks_to_place: Vec::new(),
    })
}

fn yaw_for(dx: i32, dz: i32) -> f32 {
    // Minecraft yaw: 0 = South (+Z), -90 = East (+X), 180 = North (-Z), 90 = West (-X)
    let angle_rad = (-(dx as f64)).atan2(dz as f64);
    angle_rad.to_degrees() as f32
}
