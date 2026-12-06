use myriad_nav::VoxelWorldCache;
use myriad_wire::{BlockPos, FaceCapabilityWire, ItemStackWire};
use serde::{Deserialize, Serialize};
use std::collections::{BinaryHeap, HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MachineSlotRole {
    Input,
    Fuel,
    Catalyst,
    Output,
    Upgrade,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LearnedMachineSchema {
    pub block_id: String,
    pub slot_roles: HashMap<i16, MachineSlotRole>,
    pub face_ports: Vec<FaceCapabilityWire>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultiblockRequirement {
    pub offset: BlockPos,
    pub allowed_blocks: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultiblockSpec {
    pub name: String,
    pub hazard_level: u8, // 0 safe, 1+ requires confirmation / safety interlock
    pub blocks: Vec<MultiblockRequirement>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultiblockCheckResult {
    pub complete: bool,
    pub missing_blocks: Vec<(BlockPos, String)>,
    pub mismatched_blocks: Vec<(BlockPos, String, String)>,
}

pub fn gtnh_electric_blast_furnace_spec() -> MultiblockSpec {
    let mut blocks = Vec::new();
    // 3x4x3 simplified EBF structure: bottom/top invar casings, 2 middle coil rings
    for y in 0..4 {
        for x in -1..=1 {
            for z in -1..=1 {
                if y == 1 || y == 2 {
                    if x == 0 && z == 0 {
                        continue; // hollow inside
                    }
                    blocks.push(MultiblockRequirement {
                        offset: BlockPos::new(x, y, z),
                        allowed_blocks: vec!["gtceu:cupronickel_coil_block".into()],
                    });
                } else {
                    blocks.push(MultiblockRequirement {
                        offset: BlockPos::new(x, y, z),
                        allowed_blocks: vec![
                            "gtceu:heatproof_machine_casing".into(),
                            "gtceu:electric_blast_furnace".into(),
                        ],
                    });
                }
            }
        }
    }
    MultiblockSpec {
        name: "Electric Blast Furnace".into(),
        hazard_level: 0,
        blocks,
    }
}

pub fn verify_multiblock(
    spec: &MultiblockSpec,
    controller_pos: BlockPos,
    world: &VoxelWorldCache,
    dim: &str,
) -> MultiblockCheckResult {
    let mut missing_blocks = Vec::new();
    let mut mismatched_blocks = Vec::new();
    for req in &spec.blocks {
        let wp = controller_pos.offset(req.offset.x, req.offset.y, req.offset.z);
        let actual = world.block_or_air(dim, wp);
        if actual.block_id == "minecraft:air" {
            missing_blocks.push((wp, req.allowed_blocks[0].clone()));
        } else if !req.allowed_blocks.iter().any(|a| a == &actual.block_id) {
            mismatched_blocks.push((wp, actual.block_id, req.allowed_blocks[0].clone()));
        }
    }
    MultiblockCheckResult {
        complete: missing_blocks.is_empty() && mismatched_blocks.is_empty(),
        missing_blocks,
        mismatched_blocks,
    }
}

/// Infers unknown modded machine GUI slot semantics without hardcoding every modpack GUI.
pub fn infer_machine_slots(
    block_id: &str,
    container_slots: &[ItemStackWire],
    face_ports: Vec<FaceCapabilityWire>,
) -> LearnedMachineSchema {
    let mut slot_roles = HashMap::new();
    let n = container_slots.len();
    for (idx, item) in container_slots.iter().enumerate() {
        let role = if item.item_id.contains("speed_upgrade") || item.item_id.contains("muffler") || item.item_id.contains("upgrade") {
            MachineSlotRole::Upgrade
        } else if item.item_id.contains("mold") || item.item_id.contains("circuit") || item.item_id.contains("lens") {
            MachineSlotRole::Catalyst
        } else if item.item_id.contains("coal") || item.item_id.contains("charcoal") || item.item_id.contains("lava") {
            MachineSlotRole::Fuel
        } else if idx + 1 == n && n >= 2 {
            MachineSlotRole::Output
        } else if idx == 0 {
            MachineSlotRole::Input
        } else {
            MachineSlotRole::Unknown
        };
        slot_roles.insert(item.slot, role);
    }
    LearnedMachineSchema {
        block_id: block_id.to_string(),
        slot_roles,
        face_ports,
    }
}

/// Routes a 3D pipe / cable / Create shaft line through air/passable blocks avoiding protected zones.
pub fn route_conduit_3d(
    world: &VoxelWorldCache,
    dim: &str,
    start: BlockPos,
    goal: BlockPos,
    occupied_conduits: &HashSet<BlockPos>,
) -> Option<Vec<BlockPos>> {
    #[derive(Clone, Eq, PartialEq)]
    struct Node {
        f: i32,
        g: i32,
        pos: BlockPos,
    }
    impl Ord for Node {
        fn cmp(&self, other: &Self) -> std::cmp::Ordering {
            other.f.cmp(&self.f)
        }
    }
    impl PartialOrd for Node {
        fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
            Some(self.cmp(other))
        }
    }

    let mut open = BinaryHeap::new();
    let mut g_map: HashMap<BlockPos, i32> = HashMap::new();
    let mut parent: HashMap<BlockPos, BlockPos> = HashMap::new();
    g_map.insert(start, 0);
    open.push(Node {
        f: start.manhattan(goal),
        g: 0,
        pos: start,
    });

    let dirs = [
        (1, 0, 0),
        (-1, 0, 0),
        (0, 1, 0),
        (0, -1, 0),
        (0, 0, 1),
        (0, 0, -1),
    ];
    let mut steps = 0usize;
    while let Some(cur) = open.pop() {
        steps += 1;
        if steps > 10_000 {
            break;
        }
        if cur.pos == goal {
            let mut path = vec![goal];
            let mut c = goal;
            while let Some(&p) = parent.get(&c) {
                path.push(p);
                if p == start {
                    break;
                }
                c = p;
            }
            path.reverse();
            return Some(path);
        }
        for &(dx, dy, dz) in &dirs {
            let np = cur.pos.offset(dx, dy, dz);
            if np != goal && (world.is_solid(dim, np) || world.is_protected(dim, np) || occupied_conduits.contains(&np)) {
                continue;
            }
            let ng = cur.g + 1;
            if ng < *g_map.get(&np).unwrap_or(&i32::MAX) {
                g_map.insert(np, ng);
                parent.insert(np, cur.pos);
                open.push(Node {
                    f: ng + np.manhattan(goal),
                    g: ng,
                    pos: np,
                });
            }
        }
    }
    None
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReactorTelemetry {
    pub machine_id: String,
    pub heat_percent: f32,
    pub coolant_percent: f32,
    pub radiation_alert: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MachineSafetyAction {
    Nominal,
    TriggerEmergencyScram { reason: String },
    RequireOperatorApproval { reason: String },
}

pub fn evaluate_reactor_safety(t: &ReactorTelemetry) -> MachineSafetyAction {
    if t.radiation_alert || t.heat_percent >= 85.0 || t.coolant_percent <= 20.0 {
        return MachineSafetyAction::TriggerEmergencyScram {
            reason: format!(
                "SCRAM {} (heat={:.1}%, coolant={:.1}%, rad={})",
                t.machine_id, t.heat_percent, t.coolant_percent, t.radiation_alert
            ),
        };
    }
    MachineSafetyAction::Nominal
}
