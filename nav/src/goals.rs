use crate::world_cache::VoxelWorldCache;
use myriad_wire::{BlockFace, BlockPos, Vec3d};

pub trait Goal: Send + Sync {
    fn is_in_goal(&self, world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> bool;
    fn heuristic(&self, world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> f32;
    fn describe(&self) -> String;
}

#[derive(Debug, Clone)]
pub struct GoalBlock {
    pub dim: String,
    pub target: BlockPos,
}

impl GoalBlock {
    pub fn new(dim: impl Into<String>, target: BlockPos) -> Self {
        Self {
            dim: dim.into(),
            target,
        }
    }
}

impl Goal for GoalBlock {
    fn is_in_goal(&self, _world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> bool {
        self.dim == dim && self.target == pos
    }

    fn heuristic(&self, _world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> f32 {
        if self.dim != dim {
            return 128.0;
        }
        let dx = (self.target.x - pos.x) as f32;
        let dy = (self.target.y - pos.y) as f32;
        let dz = (self.target.z - pos.z) as f32;
        (dx * dx + dz * dz).sqrt() + dy.abs() * 1.15
    }

    fn describe(&self) -> String {
        format!("GoalBlock({}@{},{},{})", self.dim, self.target.x, self.target.y, self.target.z)
    }
}

#[derive(Debug, Clone)]
pub struct GoalNear {
    pub dim: String,
    pub target: BlockPos,
    pub radius_sq: i32,
}

impl GoalNear {
    pub fn new(dim: impl Into<String>, target: BlockPos, radius: i32) -> Self {
        Self {
            dim: dim.into(),
            target,
            radius_sq: radius * radius,
        }
    }
}

impl Goal for GoalNear {
    fn is_in_goal(&self, _world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> bool {
        if self.dim != dim {
            return false;
        }
        let dx = pos.x - self.target.x;
        let dy = pos.y - self.target.y;
        let dz = pos.z - self.target.z;
        dx * dx + dy * dy + dz * dz <= self.radius_sq
    }

    fn heuristic(&self, _world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> f32 {
        if self.dim != dim {
            return 128.0;
        }
        let dist = (pos.dist_sq(self.target)).sqrt() as f32;
        let r = (self.radius_sq as f32).sqrt();
        (dist - r).max(0.0)
    }

    fn describe(&self) -> String {
        format!("GoalNear({},{},{})", self.target.x, self.target.y, self.target.z)
    }
}

#[derive(Debug, Clone)]
pub struct GoalXZ {
    pub dim: String,
    pub x: i32,
    pub z: i32,
}

impl Goal for GoalXZ {
    fn is_in_goal(&self, _world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> bool {
        self.dim == dim && pos.x == self.x && pos.z == self.z
    }

    fn heuristic(&self, _world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> f32 {
        if self.dim != dim {
            return 128.0;
        }
        let dx = (self.x - pos.x) as f32;
        let dz = (self.z - pos.z) as f32;
        (dx * dx + dz * dz).sqrt()
    }

    fn describe(&self) -> String {
        format!("GoalXZ({},{})", self.x, self.z)
    }
}

#[derive(Debug, Clone)]
pub struct GoalYLevel {
    pub dim: String,
    pub y: i32,
}

impl Goal for GoalYLevel {
    fn is_in_goal(&self, _world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> bool {
        self.dim == dim && pos.y == self.y
    }

    fn heuristic(&self, _world: &VoxelWorldCache, _dim: &str, pos: BlockPos) -> f32 {
        (self.y - pos.y).abs() as f32 * 1.15
    }

    fn describe(&self) -> String {
        format!("GoalYLevel({})", self.y)
    }
}

#[derive(Debug, Clone)]
pub struct GoalGetToBlock {
    pub dim: String,
    pub block: BlockPos,
}

impl Goal for GoalGetToBlock {
    fn is_in_goal(&self, _world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> bool {
        if self.dim != dim {
            return false;
        }
        let dx = (pos.x - self.block.x).abs();
        let dy = pos.y - self.block.y;
        let dz = (pos.z - self.block.z).abs();
        (dx + dz <= 1 && dy >= -1 && dy <= 1) || (pos == self.block.offset(0, 1, 0))
    }

    fn heuristic(&self, _world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> f32 {
        if self.dim != dim {
            return 128.0;
        }
        (pos.dist_sq(self.block).sqrt() as f32 - 1.5).max(0.0)
    }

    fn describe(&self) -> String {
        format!("GoalGetToBlock({},{},{})", self.block.x, self.block.y, self.block.z)
    }
}

#[derive(Debug, Clone)]
pub struct GoalTwoBlocks {
    pub dim: String,
    pub feet: BlockPos,
}

impl Goal for GoalTwoBlocks {
    fn is_in_goal(&self, _world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> bool {
        self.dim == dim && (pos == self.feet || pos == self.feet.offset(0, -1, 0))
    }

    fn heuristic(&self, _world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> f32 {
        GoalBlock::new(self.dim.clone(), self.feet).heuristic(_world, dim, pos)
    }

    fn describe(&self) -> String {
        format!("GoalTwoBlocks({},{},{})", self.feet.x, self.feet.y, self.feet.z)
    }
}

#[derive(Debug, Clone)]
pub struct GoalRunAway {
    pub dim: String,
    pub hazards: Vec<BlockPos>,
    pub min_distance: f32,
}

impl Goal for GoalRunAway {
    fn is_in_goal(&self, _world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> bool {
        if self.dim != dim {
            return true;
        }
        let min_sq = (self.min_distance * self.min_distance) as f64;
        self.hazards.iter().all(|&h| pos.dist_sq(h) >= min_sq)
    }

    fn heuristic(&self, _world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> f32 {
        if self.dim != dim {
            return 0.0;
        }
        let nearest = self
            .hazards
            .iter()
            .map(|&h| pos.dist_sq(h).sqrt() as f32)
            .fold(f32::INFINITY, f32::min);
        (self.min_distance - nearest).max(0.0)
    }

    fn describe(&self) -> String {
        format!("GoalRunAway(dist={})", self.min_distance)
    }
}

pub struct GoalInverted(pub Box<dyn Goal>);

impl Goal for GoalInverted {
    fn is_in_goal(&self, world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> bool {
        !self.0.is_in_goal(world, dim, pos)
    }

    fn heuristic(&self, world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> f32 {
        if self.0.is_in_goal(world, dim, pos) {
            2.0
        } else {
            0.0
        }
    }

    fn describe(&self) -> String {
        format!("GoalInverted({})", self.0.describe())
    }
}

pub struct GoalComposite(pub Vec<Box<dyn Goal>>);

impl Goal for GoalComposite {
    fn is_in_goal(&self, world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> bool {
        self.0.iter().any(|g| g.is_in_goal(world, dim, pos))
    }

    fn heuristic(&self, world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> f32 {
        self.0
            .iter()
            .map(|g| g.heuristic(world, dim, pos))
            .fold(f32::INFINITY, f32::min)
    }

    fn describe(&self) -> String {
        "GoalComposite".to_string()
    }
}

#[derive(Debug, Clone)]
pub struct GoalStrictDirection {
    pub dim: String,
    pub origin: BlockPos,
    pub dx: i32,
    pub dy: i32,
    pub dz: i32,
}

impl Goal for GoalStrictDirection {
    fn is_in_goal(&self, _world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> bool {
        if self.dim != dim {
            return false;
        }
        let vx = pos.x - self.origin.x;
        let vy = pos.y - self.origin.y;
        let vz = pos.z - self.origin.z;
        let dot = vx * self.dx + vy * self.dy + vz * self.dz;
        dot > 0 && (vx * self.dz - vz * self.dx) == 0 && (dy_match(self.dy, vy))
    }

    fn heuristic(&self, _world: &VoxelWorldCache, _dim: &str, pos: BlockPos) -> f32 {
        let perp_x = (pos.x - self.origin.x) * self.dz - (pos.z - self.origin.z) * self.dx;
        perp_x.abs() as f32
    }

    fn describe(&self) -> String {
        format!("GoalStrictDirection({},{},{})", self.dx, self.dy, self.dz)
    }
}

fn dy_match(dir_y: i32, vy: i32) -> bool {
    if dir_y == 0 {
        vy == 0
    } else {
        vy * dir_y >= 0
    }
}

#[derive(Debug, Clone)]
pub struct GoalInteractFace {
    pub dim: String,
    pub target: BlockPos,
    pub face: BlockFace,
    pub max_reach: f32,
    pub require_los: bool,
}

impl Goal for GoalInteractFace {
    fn is_in_goal(&self, world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> bool {
        if self.dim != dim {
            return false;
        }
        // Cannot stand inside the block itself if placing at target
        if pos == self.target || pos.offset(0, 1, 0) == self.target {
            return false;
        }
        let eye = Vec3d::new(pos.x as f64 + 0.5, pos.y as f64 + 1.62, pos.z as f64 + 0.5);
        let (nx, ny, nz) = self.face.normal();
        let face_pt = Vec3d::new(
            self.target.x as f64 + 0.5 + nx as f64 * 0.5,
            self.target.y as f64 + 0.5 + ny as f64 * 0.5,
            self.target.z as f64 + 0.5 + nz as f64 * 0.5,
        );
        if eye.distance(face_pt) > self.max_reach as f64 {
            return false;
        }
        // Check bot is on the correct side of the face normal
        let to_eye_dot = (eye.x - face_pt.x) * nx as f64
            + (eye.y - face_pt.y) * ny as f64
            + (eye.z - face_pt.z) * nz as f64;
        if to_eye_dot < -0.15 {
            return false;
        }
        if self.require_los {
            world.raycast_los(dim, eye, self.target, Some(self.face))
        } else {
            true
        }
    }

    fn heuristic(&self, _world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> f32 {
        if self.dim != dim {
            return 128.0;
        }
        let (nx, ny, nz) = self.face.normal();
        let ideal = self.target.offset(nx * 2, ny, nz * 2);
        let dist = pos.dist_sq(ideal).sqrt() as f32;
        (dist - 1.5).max(0.0)
    }

    fn describe(&self) -> String {
        format!(
            "GoalInteractFace({},{},{} face={:?})",
            self.target.x, self.target.y, self.target.z, self.face
        )
    }
}
