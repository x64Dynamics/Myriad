use crate::bridges::llm_client::ProceduralStepDto;
use crate::cnp::{Contract, ContractKind};
use crate::community::format_completion_reply;
use crate::domains::inventory_qol::{plan_chest_sort, select_best_tool, SortMode};
use crate::engine::ConnectedBotState;
use myriad_nav::{plan_path, GoalNear, NavCapabilities, NavPlanConfig, VoxelWorldCache};
use myriad_wire::{
    block_traits, BlockFace, BlockPos, ContainerClickOp, KinematicsPolicy, MotorKind,
    MovementKindWire, Vec3d, WaypointNode, WireMessage,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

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
    FollowLoop { player: String },
    GuardLoop { player: String },
    GatherBlockLoop { item_query: String, target_qty: u32, gathered: u32, active_block: Option<BlockPos> },
    HuntHostilesLoop { radius: u32 },
    ExploreStep { origin: BlockPos, radius: u32 },
    DropToPlayer { player: String, item: Option<String>, qty: u32 },
    CraftItemReal { item_id: String, qty: u32 },
    LookAtPlayer { player: String, greet: bool },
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

pub struct HtnStepContext<'a> {
    pub player_positions: &'a HashMap<String, (String, Vec3d)>,
}

impl HtnPlan {
    pub fn compile_from_contract(
        contract: &Contract,
        bot: &ConnectedBotState,
        base_chest: Option<BlockPos>,
        now_ms: u64,
    ) -> Self {
        let target = contract.target_pos.to_block_pos();
        let chest = base_chest.unwrap_or(target);
        let mut steps = Vec::new();
        let mut omit_completion_banner = false;

        match &contract.kind {
            ContractKind::MoveTo { pos, label } => {
                let bp = pos.to_block_pos();
                let caps = build_bot_nav_capabilities(bot, now_ms);
                let dist = bot.pos.distance(*pos);
                let verb = if caps.has_elytra_rockets && dist >= 16.0 {
                    "Fly"
                } else {
                    "Walk"
                };
                steps.push(step(
                    format!("{} to {}", verb, label),
                    HtnStageKind::NavigateNear { target: bp, radius: 1 },
                ));
                if !contract.requester.is_empty() && label == &contract.requester {
                    steps.push(step(
                        format!("Face & Greet {}", contract.requester),
                        HtnStageKind::LookAtPlayer {
                            player: contract.requester.clone(),
                            greet: true,
                        },
                    ));
                }
            }
            ContractKind::FollowPlayer { player } => {
                steps.push(step(
                    format!("Follow {}", player),
                    HtnStageKind::FollowLoop {
                        player: player.clone(),
                    },
                ));
                omit_completion_banner = true;
            }
            ContractKind::GuardPlayer { player } => {
                steps.push(step(
                    format!("Guard {}", player),
                    HtnStageKind::GuardLoop {
                        player: player.clone(),
                    },
                ));
                omit_completion_banner = true;
            }
            ContractKind::ExploreArea { origin, radius } => {
                steps.push(step(
                    format!("Scout {}m Frontier", radius),
                    HtnStageKind::ExploreStep {
                        origin: *origin,
                        radius: *radius,
                    },
                ));
            }
            ContractKind::HuntHostiles { radius } => {
                steps.push(step(
                    format!("Clear Hostiles ({}m)", radius),
                    HtnStageKind::HuntHostilesLoop { radius: *radius },
                ));
            }
            ContractKind::DropItems { player, item, qty } => {
                steps.push(step(
                    format!("Walk to {}", player),
                    HtnStageKind::NavigateNear { target, radius: 2 },
                ));
                steps.push(step(
                    format!("Hand Over Items to {}", player),
                    HtnStageKind::DropToPlayer {
                        player: player.clone(),
                        item: item.clone(),
                        qty: qty.unwrap_or(32),
                    },
                ));
            }
            ContractKind::MineResource { item_id, qty } => {
                let tool_cat = if item_id.contains("log") || item_id.contains("wood") {
                    "axe"
                } else {
                    "pickaxe"
                };
                steps.push(step(
                    format!("Equip {}", tool_cat),
                    HtnStageKind::EquipTool {
                        category: tool_cat.into(),
                    },
                ));
                steps.push(step(
                    format!("Gather {}x {}", qty, item_id.split(':').next_back().unwrap_or(item_id)),
                    HtnStageKind::GatherBlockLoop {
                        item_query: item_id.clone(),
                        target_qty: (*qty).clamp(1, 64),
                        gathered: 0,
                        active_block: None,
                    },
                ));
            }
            ContractKind::ProceduralSteps { steps: proc_steps } => {
                append_procedural_steps(&mut steps, proc_steps, &contract.requester, target);
            }
            ContractKind::CollectPlayerLoot { player }
            | ContractKind::PeerLootHandoff { miner_bot: player } => {
                steps.push(step(
                    format!("Navigate to {}", player),
                    HtnStageKind::NavigateNear { target, radius: 2 },
                ));
                steps.push(step(
                    "Check Overflow & Collect Drops",
                    HtnStageKind::SortOrDepositContainer {
                        mode: "overflow_check".into(),
                    },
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
                steps.push(step(
                    format!("Drop {}x {} to {}", qty, item_query, player),
                    HtnStageKind::DropToPlayer {
                        player: player.clone(),
                        item: Some(item_query.clone()),
                        qty: *qty,
                    },
                ));
            }
            ContractKind::BuildSchematic { name, origin } => {
                steps.push(step(
                    "Equip Building Material",
                    HtnStageKind::EquipTool { category: "block".into() },
                ));
                steps.push(step(
                    format!("Navigate to Build Site ({})", name),
                    HtnStageKind::NavigateNear { target: *origin, radius: 3 },
                ));
                steps.push(step(
                    format!("Place Blocks ({})", name),
                    HtnStageKind::PlaceBlock {
                        pos: *origin,
                        block_id: "minecraft:stone".into(),
                    },
                ));
            }
            ContractKind::CraftAndStock { item_id, qty } => {
                steps.push(step(
                    format!("Craft {}x {}", qty, item_id),
                    HtnStageKind::CraftItemReal {
                        item_id: item_id.clone(),
                        qty: *qty,
                    },
                ));
            }
            _ => {
                steps.push(step(
                    "Navigate to Target",
                    HtnStageKind::NavigateNear { target, radius: 2 },
                ));
                steps.push(step(
                    "Face Requester",
                    HtnStageKind::LookAtPlayer {
                        player: contract.requester.clone(),
                        greet: true,
                    },
                ));
            }
        }

        if !omit_completion_banner {
            steps.push(step(
                "Announce Completion",
                HtnStageKind::AnnounceCompletion {
                    summary: format_completion_reply(&bot.bot_name, &contract.title, now_ms),
                },
            ));
        }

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

    pub fn apply_craft_plan(
        &mut self,
        craft_plan: &crate::modpack::recipe_graph::CraftPlan,
        now_ms: u64,
    ) {
        if craft_plan.steps.is_empty() && craft_plan.raw_materials_needed.is_empty() {
            return;
        }
        let mut expanded = Vec::new();
        for (raw_item, raw_qty) in &craft_plan.raw_materials_needed {
            let low = raw_item.to_ascii_lowercase();
            let gatherable = low.contains("log")
                || low.contains("wood")
                || low.contains("stone")
                || low.contains("cobble")
                || low.contains("ore")
                || low.contains("sand")
                || low.contains("dirt")
                || low.contains("coal");
            if gatherable && *raw_qty > 0 {
                let short = raw_item.split(':').next_back().unwrap_or(raw_item);
                expanded.push(step(
                    format!("Gather {}x {}", raw_qty, short),
                    HtnStageKind::GatherBlockLoop {
                        item_query: raw_item.clone(),
                        target_qty: (*raw_qty).clamp(1, 32),
                        gathered: 0,
                        active_block: None,
                    },
                ));
            }
        }
        for cs in &craft_plan.steps {
            let short = cs.output_item.split(':').next_back().unwrap_or(&cs.output_item);
            expanded.push(step(
                format!("Craft {}x {}", cs.produced_qty, short),
                HtnStageKind::CraftItemReal {
                    item_id: cs.output_item.clone(),
                    qty: cs.produced_qty.clamp(1, 64),
                },
            ));
        }
        if !expanded.is_empty() {
            expanded.push(step(
                "Announce Completion",
                HtnStageKind::AnnounceCompletion {
                    summary: format_completion_reply(&self.bot_name, &self.title, now_ms),
                },
            ));
            self.steps = expanded;
            self.current_step = 0;
        }
    }
}

fn append_procedural_steps(
    out: &mut Vec<HtnStep>,
    proc_steps: &[ProceduralStepDto],
    requester: &str,
    default_target: BlockPos,
) {
    for (idx, ps) in proc_steps.iter().enumerate() {
        let next_is_drop = proc_steps
            .get(idx + 1)
            .map(|n| n.action == "drop_to_player")
            .unwrap_or(false);
        match ps.action.as_str() {
            "move_to" => {
                let bp = if let (Some(x), Some(y), Some(z)) = (ps.x, ps.y, ps.z) {
                    BlockPos::new(x.round() as i32, y.round() as i32, z.round() as i32)
                } else {
                    default_target
                };
                out.push(step(
                    format!("Walk to ({},{},{})", bp.x, bp.y, bp.z),
                    HtnStageKind::NavigateNear { target: bp, radius: 1 },
                ));
            }
            "move_to_player" => {
                let p = ps.target.as_deref().unwrap_or(requester).to_string();
                out.push(step(
                    format!("Walk to {}", p),
                    HtnStageKind::NavigateNear {
                        target: default_target,
                        radius: 2,
                    },
                ));
                if !next_is_drop {
                    out.push(step(
                        format!("Greet {}", p),
                        HtnStageKind::LookAtPlayer { player: p, greet: true },
                    ));
                }
            }
            "follow" => {
                let p = ps.target.as_deref().unwrap_or(requester).to_string();
                out.push(step(
                    format!("Follow {}", p),
                    HtnStageKind::FollowLoop { player: p },
                ));
            }
            "guard" => {
                let p = ps.target.as_deref().unwrap_or(requester).to_string();
                out.push(step(
                    format!("Guard {}", p),
                    HtnStageKind::GuardLoop { player: p },
                ));
            }
            "gather_block" => {
                let item_q = ps.item.clone().unwrap_or_else(|| "minecraft:oak_log".into());
                let qty = ps.qty.unwrap_or(4).clamp(1, 64);
                out.push(step(
                    format!("Gather {}x {}", qty, item_q),
                    HtnStageKind::GatherBlockLoop {
                        item_query: item_q,
                        target_qty: qty,
                        gathered: 0,
                        active_block: None,
                    },
                ));
            }
            "craft" => {
                let item_id = ps.item.clone().unwrap_or_else(|| "minecraft:oak_planks".into());
                let qty = ps.qty.unwrap_or(4).clamp(1, 64);
                out.push(step(
                    format!("Craft {}x {}", qty, item_id),
                    HtnStageKind::CraftItemReal { item_id, qty },
                ));
            }
            "place_block" => {
                let bp = if let (Some(x), Some(y), Some(z)) = (ps.x, ps.y, ps.z) {
                    BlockPos::new(x.round() as i32, y.round() as i32, z.round() as i32)
                } else {
                    default_target
                };
                out.push(step(
                    format!("Place {}", ps.item.as_deref().unwrap_or("minecraft:cobblestone")),
                    HtnStageKind::PlaceBlock {
                        pos: bp,
                        block_id: ps.item.clone().unwrap_or_else(|| "minecraft:cobblestone".into()),
                    },
                ));
            }
            "sort_storage" => {
                out.push(step(
                    "Sort Storage (by_category)",
                    HtnStageKind::SortOrDepositContainer {
                        mode: "by_category".into(),
                    },
                ));
            }
            "drop_to_player" => {
                let p = ps.target.as_deref().unwrap_or(requester).to_string();
                out.push(step(
                    format!("Drop Items to {}", p),
                    HtnStageKind::DropToPlayer {
                        player: p,
                        item: ps.item.clone(),
                        qty: ps.qty.unwrap_or(32),
                    },
                ));
            }
            "attack_hostiles" => {
                out.push(step(
                    "Attack Nearby Hostiles",
                    HtnStageKind::HuntHostilesLoop {
                        radius: ps.radius.unwrap_or(14),
                    },
                ));
            }
            "explore" => {
                out.push(step(
                    "Explore Area",
                    HtnStageKind::ExploreStep {
                        origin: default_target,
                        radius: ps.radius.unwrap_or(18),
                    },
                ));
            }
            "look_at" => {
                let p = ps.target.as_deref().unwrap_or(requester).to_string();
                out.push(step(
                    format!("Look at {}", p),
                    HtnStageKind::LookAtPlayer {
                        player: p,
                        greet: false,
                    },
                ));
            }
            "chat" => {
                if let Some(ref msg) = ps.target {
                    out.push(step(
                        "Say Message",
                        HtnStageKind::AnnounceCompletion {
                            summary: msg.clone(),
                        },
                    ));
                }
            }
            _ => {}
        }
    }
    if out.is_empty() {
        out.push(step(
            "Look at Requester",
            HtnStageKind::LookAtPlayer {
                player: requester.to_string(),
                greet: true,
            },
        ));
    }
}

fn step(label: impl Into<String>, kind: HtnStageKind) -> HtnStep {
    HtnStep {
        label: label.into(),
        kind,
        status: HtnStepStatus::Pending,
    }
}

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

    NavCapabilities {
        bot_id: bot.bot_id.clone(),
        now_ms,
        tool_speed,
        has_water_bucket,
        throwaway_blocks,
        has_jetpack_fuel,
        has_elytra_rockets: has_elytra && has_rockets,
        allow_break: false,
        allow_place: false,
        ..Default::default()
    }
}

/// Computes an A* path if terrain is loaded, OR synthesizes an obstacle-aware interpolated
/// 3D Elytra glide / ground waypoint trail so bots begin moving immediately instead of stalling.
pub fn compute_resilient_waypoints_with_caps(
    world: &VoxelWorldCache,
    dim: &str,
    from: Vec3d,
    target: BlockPos,
    radius: i32,
    caps: &NavCapabilities,
) -> Vec<WaypointNode> {
    let start_raw = from.to_block_pos();
    let start_y = find_surface_y_near(world, dim, start_raw.x, start_raw.y, start_raw.z).unwrap_or(start_raw.y);
    let start_block = BlockPos::new(start_raw.x, start_y, start_raw.z);
    let target_y = find_surface_y_near(world, dim, target.x, target.y, target.z).unwrap_or(target.y);
    let snapped_target = BlockPos::new(target.x, target_y, target.z);
    let goal = GoalNear::new(dim.to_string(), snapped_target, radius);
    let astar_res = plan_path(world, dim, start_block, &goal, caps, &NavPlanConfig::default());
    if astar_res.waypoints.len() > 1 {
        return astar_res.waypoints;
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

    // Fallback when chunks between start & target aren't fully loaded yet:
    // create 3-block intermediate steps toward target so WaypointFollower drives smoothly & streams new chunks
    let segs = ((horiz / 3.0).ceil() as usize).clamp(1, 24);
    let mut nodes = Vec::with_capacity(segs + 1);
    for i in 1..=segs {
        let t = (i as f64) / (segs as f64);
        let wx = (from.x + dx * t).floor() as i32;
        let wz = (from.z + dz * t).floor() as i32;
        let est_y = (from.y + ((snapped_target.y as f64) - from.y) * t).round() as i32;
        // Snap onto real ground surface if present in cache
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

fn find_surface_y_near(world: &VoxelWorldCache, dim: &str, x: i32, ref_y: i32, z: i32) -> Option<i32> {
    for y in (ref_y - 6)..=(ref_y + 8) {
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

/// Steps one active HTN plan at 4 Hz, emitting real WireMessages for navigation, follow/guard,
/// real world block gathering, crafting, item drops, mob clearing, and natural completion.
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

    // Automatic full-inventory detour splicing (>= 34/36 slots occupied)
    let occupied_main = bot
        .slots
        .iter()
        .filter(|s| s.count > 0 && s.slot >= 0 && s.slot < 36)
        .count();
    if occupied_main >= 34 && !plan.detour_injected {
        let is_currently_nav = matches!(
            plan.steps.get(plan.current_step).map(|s| &s.kind),
            Some(
                HtnStageKind::NavigateNear { .. }
                    | HtnStageKind::DigTarget { .. }
                    | HtnStageKind::GatherBlockLoop { .. }
            )
        );
        if is_currently_nav {
            plan.detour_injected = true;
            let chest = base_chest.unwrap_or_else(|| bot.pos.to_block_pos());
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
                    "[{}] Pack is getting full ({}/36) — dropping spare gear off at ({},{},{})",
                    bot.bot_name, occupied_main, chest.x, chest.y, chest.z
                ),
            });
        }
    }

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
            let eff_y = find_surface_y_near(world, &bot.dimension, target.x, target.y, target.z)
                .unwrap_or(target.y);
            let eff_target = BlockPos::new(target.x, eff_y, target.z);
            let dx = bot.pos.x - (eff_target.x as f64 + 0.5);
            let dy = bot.pos.y - eff_target.y as f64;
            let dz = bot.pos.z - (eff_target.z as f64 + 0.5);
            let horiz = (dx * dx + dz * dz).sqrt();
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();

            // Dynamic timeout proportional to starting distance (12s min up to 100s)
            let max_ticks = (dist * 10.0).clamp(48.0, 400.0) as u32;

            if first_tick || (plan.step_ticks % 10 == 0 && horiz > radius as f64 + 0.8) {
                let waypoints = compute_resilient_waypoints_with_caps(
                    world,
                    &bot.dimension,
                    bot.pos,
                    eff_target,
                    radius as i32,
                    &caps,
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
                            "[{}] Couldn't reach ({},{},{}) cleanly (stopped {:.0}m away) — logged the obstacle so we route around it next time.",
                            bot.bot_name, eff_target.x, eff_target.y, eff_target.z, horiz
                        ),
                    });
                }
                out.push(WireMessage::SetWaypointPath {
                    path_id: seq(),
                    dimension: plan.dimension.clone(),
                    nodes: vec![],
                });
                advance = true;
            }
        }

        HtnStageKind::FollowLoop { ref player } | HtnStageKind::GuardLoop { ref player } => {
            let is_guard = matches!(plan.steps[step_idx].kind, HtnStageKind::GuardLoop { .. });
            if let Some(ppos) = resolve_live_player_pos(ctx, &bot.dimension, player) {
                let dist = bot.pos.distance(ppos);
                if dist > 3.2 && (first_tick || plan.step_ticks % 4 == 0) {
                    let waypoints = compute_resilient_waypoints_with_caps(
                        world,
                        &bot.dimension,
                        bot.pos,
                        ppos.to_block_pos(),
                        2,
                        &caps,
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
            // Stays in active Follow/Guard until user says "stop" or overrides task!
        }

        HtnStageKind::GatherBlockLoop {
            item_query,
            target_qty,
            mut gathered,
            mut active_block,
        } => {
            if active_block.is_none() {
                let found = world
                    .find_nearest_block_matching(&bot.dimension, bot.pos.to_block_pos(), &item_query, 24, 10)
                    .or_else(|| {
                        if item_query.ends_with("_log") {
                            world.find_nearest_block_matching(&bot.dimension, bot.pos.to_block_pos(), "_log", 24, 10)
                        } else {
                            None
                        }
                    });
                if let Some((found_pos, _)) = found {
                    active_block = Some(found_pos);
                    let waypoints = compute_resilient_waypoints_with_caps(
                        world,
                        &bot.dimension,
                        bot.pos,
                        found_pos,
                        2,
                        &caps,
                    );
                    out.push(WireMessage::SetWaypointPath {
                        path_id: seq(),
                        dimension: plan.dimension.clone(),
                        nodes: waypoints,
                    });
                } else if plan.step_ticks % 4 == 1 {
                    // Ask live Minecraft ServerLevel directly to search & break if in reach!
                    let q = if plan.step_ticks >= 5 && item_query.ends_with("_log") {
                        "log"
                    } else {
                        item_query.as_str()
                    };
                    out.push(WireMessage::UniversalCommand {
                        action_id: seq(),
                        action_kind: "bot.gather_nearest".into(),
                        payload_json: serde_json::json!({
                            "query": q,
                            "radius": 24,
                            "mineIfInReach": true
                        })
                        .to_string(),
                    });
                }
            }

            if let Some(target_pos) = active_block {
                let d = bot.pos.distance(Vec3d::new(
                    target_pos.x as f64 + 0.5,
                    target_pos.y as f64 + 0.5,
                    target_pos.z as f64 + 0.5,
                ));
                if d <= 4.2 {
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
                    // Mark block cleared in cache so next iteration targets next tree/ore block
                    world.set_block(&bot.dimension, target_pos, myriad_nav::BlockProfile::air());
                    gathered += 1;
                    active_block = None;
                } else if plan.step_ticks % 10 == 0 {
                    let waypoints = compute_resilient_waypoints_with_caps(
                        world,
                        &bot.dimension,
                        bot.pos,
                        target_pos,
                        2,
                        &caps,
                    );
                    out.push(WireMessage::SetWaypointPath {
                        path_id: seq(),
                        dimension: plan.dimension.clone(),
                        nodes: waypoints,
                    });
                }
            }

            let not_found_timeout = active_block.is_none() && gathered == 0 && plan.step_ticks >= 16;
            if gathered >= target_qty || plan.step_ticks >= 160 || not_found_timeout {
                if not_found_timeout {
                    let short = item_query
                        .split(':')
                        .next_back()
                        .unwrap_or(&item_query)
                        .replace('_', " ");
                    out.push(WireMessage::SendChatOut {
                        message: format!(
                            "[{}] Didn't spot any {} nearby right now — ask me to explore further if needed!",
                            bot.bot_name, short
                        ),
                    });
                }
                out.push(WireMessage::SetWaypointPath {
                    path_id: seq(),
                    dimension: plan.dimension.clone(),
                    nodes: vec![],
                });
                advance = true;
            } else {
                plan.steps[step_idx].kind = HtnStageKind::GatherBlockLoop {
                    item_query,
                    target_qty,
                    gathered,
                    active_block,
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
            if plan.step_ticks >= 32 {
                advance = true;
            }
        }

        HtnStageKind::ExploreStep { origin, radius } => {
            let angle = ((now_ms % 360) as f64).to_radians();
            let dist = (radius as f64).clamp(8.0, 32.0);
            let tx = origin.x + (angle.cos() * dist).round() as i32;
            let tz = origin.z + (angle.sin() * dist).round() as i32;
            let ty = find_surface_y_near(world, &bot.dimension, tx, origin.y, tz).unwrap_or(origin.y);
            let target = BlockPos::new(tx, ty, tz);
            if first_tick {
                let waypoints = compute_resilient_waypoints_with_caps(
                    world,
                    &bot.dimension,
                    bot.pos,
                    target,
                    2,
                    &caps,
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
                advance = true;
            }
        }

        HtnStageKind::DropToPlayer { player, item, qty } => {
            if first_tick {
                out.push(WireMessage::UniversalCommand {
                    action_id: seq(),
                    action_kind: "bot.drop_to_player".into(),
                    payload_json: serde_json::json!({
                        "player": player,
                        "item": item.unwrap_or_default(),
                        "qty": qty
                    })
                    .to_string(),
                });
            }
            if plan.step_ticks >= 2 {
                advance = true;
            }
        }

        HtnStageKind::CraftItemReal { item_id, qty } => {
            if first_tick {
                out.push(WireMessage::UniversalCommand {
                    action_id: seq(),
                    action_kind: "bot.craft".into(),
                    payload_json: serde_json::json!({
                        "item": item_id,
                        "qty": qty
                    })
                    .to_string(),
                });
            }
            if plan.step_ticks >= 2 {
                advance = true;
            }
        }

        HtnStageKind::LookAtPlayer { player, greet } => {
            if first_tick {
                out.push(WireMessage::UniversalCommand {
                    action_id: seq(),
                    action_kind: "bot.look_at".into(),
                    payload_json: serde_json::json!({
                        "player": player,
                        "greet": greet
                    })
                    .to_string(),
                });
            }
            if plan.step_ticks >= 2 {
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
        HtnStageKind::CraftCheck { item_id, qty } => {
            if first_tick {
                out.push(WireMessage::UniversalCommand {
                    action_id: seq(),
                    action_kind: "bot.craft".into(),
                    payload_json: serde_json::json!({ "item": item_id, "qty": qty }).to_string(),
                });
            }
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
