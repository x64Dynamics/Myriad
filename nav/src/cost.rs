use crate::world_cache::{BlockProfile, VoxelWorldCache};
use myriad_wire::{block_traits, BlockPos};

pub const INF_COST: f32 = 1_000_000.0;

#[derive(Debug, Clone)]
pub struct NavCapabilities {
    pub bot_id: String,
    pub now_ms: u64,
    pub tool_speed: f32,
    pub efficiency_level: u8,
    pub haste_level: u8,
    pub has_fortune: bool,
    pub has_silk_touch: bool,
    pub require_fortune_on_ores: bool,
    pub throwaway_blocks: u32,
    pub has_water_bucket: bool,
    pub feather_falling_level: u8,
    pub has_jetpack_fuel: bool,
    pub has_elytra_rockets: bool,
    pub xp_levels: u32,
    pub allow_break: bool,
    pub allow_place: bool,
    pub sprint_allowed: bool,
    pub parkour_allowed: bool,
    pub avoid_flooding: bool,
}

impl Default for NavCapabilities {
    fn default() -> Self {
        Self {
            bot_id: "bot".to_string(),
            now_ms: 0,
            tool_speed: 6.0,
            efficiency_level: 0,
            haste_level: 0,
            has_fortune: false,
            has_silk_touch: false,
            require_fortune_on_ores: true,
            throwaway_blocks: 64,
            has_water_bucket: true,
            feather_falling_level: 0,
            has_jetpack_fuel: false,
            has_elytra_rockets: false,
            xp_levels: 10,
            allow_break: true,
            allow_place: true,
            sprint_allowed: true,
            parkour_allowed: true,
            avoid_flooding: true,
        }
    }
}

pub fn break_cost_ticks(
    world: &VoxelWorldCache,
    dim: &str,
    pos: BlockPos,
    profile: &BlockProfile,
    caps: &NavCapabilities,
) -> Option<f32> {
    if profile.is_passable() {
        return Some(0.0);
    }
    if !caps.allow_break || profile.is_unbreakable() || world.is_protected(dim, pos) {
        return None;
    }
    if profile.is_hazard() || profile.is_water() {
        return None;
    }
    if world.has_lava_adjacent(dim, pos) {
        return None;
    }
    if caps.avoid_flooding && has_water_adjacent(world, dim, pos) {
        return None;
    }
    if world.has_falling_block_above(dim, pos) {
        return None;
    }
    if caps.require_fortune_on_ores
        && (profile.traits & block_traits::ORE_FORTUNE) != 0
        && !caps.has_fortune
        && !caps.has_silk_touch
    {
        return None;
    }

    let hardness = (profile.hardness_millis as f32) / 1000.0;
    if hardness <= 0.05 {
        return Some(1.0);
    }
    let eff_bonus = if caps.efficiency_level > 0 {
        (caps.efficiency_level as f32).powi(2) + 1.0
    } else {
        0.0
    };
    let haste_mult = 1.0 + 0.2 * (caps.haste_level as f32);
    let speed = (caps.tool_speed + eff_bonus) * haste_mult;
    let ticks = (hardness * 30.0 / speed.max(1.0)).max(1.0);
    Some(ticks + world.reservation_penalty(dim, pos, &caps.bot_id, caps.now_ms))
}

fn has_water_adjacent(world: &VoxelWorldCache, dim: &str, pos: BlockPos) -> bool {
    [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, 0, 1), (0, 0, -1)]
        .iter()
        .any(|&(dx, dy, dz)| world.is_water(dim, pos.offset(dx, dy, dz)))
}
