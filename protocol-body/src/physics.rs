use myriad_wire::{block_traits, BlockPos, Vec3d};
use std::collections::HashMap;

#[derive(Debug, Clone, Default)]
pub struct LocalBlockGrid {
    pub blocks: HashMap<BlockPos, u32>,
    pub hardness: HashMap<BlockPos, u32>,
}

impl LocalBlockGrid {
    pub fn set_solid(&mut self, pos: BlockPos) {
        self.blocks.insert(pos, block_traits::SOLID);
        self.hardness.insert(pos, 1500);
    }

    pub fn set_traits(&mut self, pos: BlockPos, traits: u32) {
        self.blocks.insert(pos, traits);
    }

    pub fn set_block(&mut self, pos: BlockPos, traits: u32, hardness_millis: u32) {
        if (traits & block_traits::AIR) != 0 {
            self.blocks.remove(&pos);
            self.hardness.remove(&pos);
        } else {
            self.blocks.insert(pos, traits);
            self.hardness.insert(pos, hardness_millis);
        }
    }

    pub fn remove_block(&mut self, pos: BlockPos) {
        self.blocks.remove(&pos);
        self.hardness.remove(&pos);
    }

    pub fn hardness_at(&self, pos: BlockPos) -> Option<u32> {
        self.hardness.get(&pos).copied()
    }

    pub fn fill_ground(&mut self, min_x: i32, max_x: i32, y: i32, min_z: i32, max_z: i32) {
        for x in min_x..=max_x {
            for z in min_z..=max_z {
                self.set_solid(BlockPos::new(x, y, z));
            }
        }
    }

    pub fn is_solid(&self, pos: BlockPos) -> bool {
        self.blocks
            .get(&pos)
            .map(|&t| (t & block_traits::SOLID) != 0 && (t & block_traits::PASSABLE) == 0)
            .unwrap_or(false)
    }

    pub fn is_water(&self, pos: BlockPos) -> bool {
        self.blocks
            .get(&pos)
            .map(|&t| (t & block_traits::LIQUID_WATER) != 0)
            .unwrap_or(false)
    }
}

#[derive(Debug, Clone)]
pub struct PhysicsBodyState {
    pub pos: Vec3d,
    pub vel: Vec3d,
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
    pub in_water: bool,
    pub collided_horiz: bool,
    pub health: f32,
    pub food: u16,
}

impl Default for PhysicsBodyState {
    fn default() -> Self {
        Self {
            pos: Vec3d::new(0.5, 64.0, 0.5),
            vel: Vec3d::new(0.0, 0.0, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            on_ground: true,
            in_water: false,
            collided_horiz: false,
            health: 20.0,
            food: 20,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MoveInput {
    pub forward: f32,
    pub strafe: f32,
    pub jump: bool,
    pub sprint: bool,
    pub sneak: bool,
    pub glide: bool,
}

const HALF_W: f64 = 0.3;
const HEIGHT: f64 = 1.8;

pub fn step_physics_tick(state: &mut PhysicsBodyState, input: &MoveInput, grid: &LocalBlockGrid) {
    let feet = state.pos.to_block_pos();
    state.in_water = grid.is_water(feet);
    state.collided_horiz = false;

    let yaw_rad = (state.yaw as f64).to_radians();
    let sin_y = yaw_rad.sin();
    let cos_y = yaw_rad.cos();

    if input.glide {
        let pitch_rad = (state.pitch as f64).to_radians();
        let cos_p = pitch_rad.cos();
        let lx = -sin_y * cos_p;
        let ly = -pitch_rad.sin();
        let lz = cos_y * cos_p;
        let speed = if input.sprint { 0.78 } else { 0.56 };
        state.vel.x = state.vel.x * 0.35 + lx * speed * 0.65;
        state.vel.y = state.vel.y * 0.35 + ly * speed * 0.65;
        state.vel.z = state.vel.z * 0.35 + lz * speed * 0.65;
    } else {
        let base_accel = if state.on_ground {
            if input.sprint {
                0.13
            } else if input.sneak {
                0.03
            } else {
                0.10
            }
        } else if input.forward.abs() > 0.01 {
            0.036
        } else {
            0.02
        };

        let move_x = (-sin_y * input.forward as f64 + cos_y * input.strafe as f64) * base_accel;
        let move_z = (cos_y * input.forward as f64 + sin_y * input.strafe as f64) * base_accel;
        state.vel.x += move_x;
        state.vel.z += move_z;

        if input.jump {
            if state.on_ground {
                state.vel.y = 0.42;
                state.on_ground = false;
                if input.sprint && input.forward > 0.5 {
                    state.vel.x += -sin_y * 0.06;
                    state.vel.z += cos_y * 0.06;
                }
            } else if state.in_water {
                state.vel.y += 0.04;
            }
        }
    }

    // Swept axis-separated AABB resolution BEFORE gravity & drag (matches vanilla travel() so jumps clear 1.25 blocks).
    if state.vel.y > 0.0 {
        let next_y = state.pos.y + state.vel.y;
        if !aabb_collides(state.pos.x, next_y, state.pos.z, grid) {
            state.pos.y = next_y;
            state.on_ground = false;
        } else {
            state.vel.y = 0.0;
        }
        resolve_horizontal(state, grid);
    } else {
        resolve_horizontal(state, grid);
        let next_y = state.pos.y + state.vel.y;
        if !aabb_collides(state.pos.x, next_y, state.pos.z, grid) {
            state.pos.y = next_y;
            state.on_ground = false;
        } else {
            if state.vel.y < 0.0 {
                state.pos.y = next_y.floor() + 1.0;
                state.on_ground = true;
            }
            state.vel.y = 0.0;
        }
    }

    if !input.glide {
        if state.in_water {
            state.vel.y = (state.vel.y - 0.02).max(-0.15);
        } else {
            state.vel.y -= 0.08;
        }
    }

    let horiz_drag = if state.in_water {
        0.8
    } else if state.on_ground {
        0.546
    } else {
        0.91
    };
    state.vel.x *= horiz_drag;
    state.vel.z *= horiz_drag;
    state.vel.y *= if state.in_water { 0.8 } else { 0.98 };
}

fn resolve_horizontal(state: &mut PhysicsBodyState, grid: &LocalBlockGrid) {
    let next_x = state.pos.x + state.vel.x;
    if !aabb_collides(next_x, state.pos.y, state.pos.z, grid) {
        state.pos.x = next_x;
    } else {
        if state.vel.x.abs() > 1e-4 {
            state.collided_horiz = true;
        }
        state.vel.x = 0.0;
    }

    let next_z = state.pos.z + state.vel.z;
    if !aabb_collides(state.pos.x, state.pos.y, next_z, grid) {
        state.pos.z = next_z;
    } else {
        if state.vel.z.abs() > 1e-4 {
            state.collided_horiz = true;
        }
        state.vel.z = 0.0;
    }
}

fn aabb_collides(x: f64, y: f64, z: f64, grid: &LocalBlockGrid) -> bool {
    let min_bx = (x - HALF_W).floor() as i32;
    let max_bx = (x + HALF_W).floor() as i32;
    let min_by = (y + 0.001).floor() as i32;
    let max_by = (y + HEIGHT - 0.001).floor() as i32;
    let min_bz = (z - HALF_W).floor() as i32;
    let max_bz = (z + HALF_W).floor() as i32;

    for bx in min_bx..=max_bx {
        for by in min_by..=max_by {
            for bz in min_bz..=max_bz {
                if grid.is_solid(BlockPos::new(bx, by, bz)) {
                    return true;
                }
            }
        }
    }
    false
}
