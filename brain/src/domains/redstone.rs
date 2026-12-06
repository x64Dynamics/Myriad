use anyhow::{bail, Result};
use flate2::read::{GzDecoder, ZlibDecoder};
use myriad_wire::{BlockFace, BlockPos};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io::{Cursor, Read};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlueprintBlock {
    pub rel_pos: BlockPos,
    pub block_id: String,
    pub facing: Option<BlockFace>,
    pub delay: u8,
    pub subtract_mode: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Blueprint3D {
    pub name: String,
    pub size: BlockPos,
    pub blocks: Vec<BlueprintBlock>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderedBuildStep {
    pub world_pos: BlockPos,
    pub block_id: String,
    pub facing: Option<BlockFace>,
    pub click_against: BlockPos,
    pub click_face: BlockFace,
    pub needs_temporary_scaffold: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedstoneFault {
    pub pos: BlockPos,
    pub fault_kind: String,
    pub detail: String,
}

impl Blueprint3D {
    /// Parses a Sponge `.schem` binary NBT file (raw or GZip/Zlib compressed).
    pub fn from_sponge_schem_bytes(name: &str, raw: &[u8]) -> Result<Self> {
        let decompressed: Vec<u8>;
        let data: &[u8] = if raw.len() >= 2 && raw[0] == 0x1F && raw[1] == 0x8B {
            let mut gz = GzDecoder::new(raw);
            let mut out = Vec::new();
            gz.read_to_end(&mut out)?;
            decompressed = out;
            &decompressed
        } else if raw.len() >= 2 && raw[0] == 0x78 {
            let mut zl = ZlibDecoder::new(raw);
            let mut out = Vec::new();
            zl.read_to_end(&mut out)?;
            decompressed = out;
            &decompressed
        } else {
            raw
        };

        let mut c = Cursor::new(data);
        let root_id = nbt_u8(&mut c)?;
        if root_id != 10 {
            bail!("Sponge schematic root must be TAG_Compound");
        }
        let _root_name = nbt_str(&mut c)?;
        let root_map = nbt_compound(&mut c)?;

        let width = nbt_get_int(&root_map, "Width").unwrap_or(1);
        let height = nbt_get_int(&root_map, "Height").unwrap_or(1);
        let length = nbt_get_int(&root_map, "Length").unwrap_or(1);

        let mut palette_rev: HashMap<i32, String> = HashMap::new();
        if let Some(MiniNbt::Compound(pal)) = root_map.get("Palette") {
            for (state_str, v) in pal {
                if let Some(id) = v.as_int() {
                    palette_rev.insert(id, state_str.clone());
                }
            }
        }

        let block_data: Vec<u8> = match root_map.get("BlockData") {
            Some(MiniNbt::ByteArray(arr)) => arr.iter().map(|&b| b as u8).collect(),
            _ => Vec::new(),
        };

        let mut blocks = Vec::new();
        let mut idx = 0usize;
        for y in 0..height {
            for z in 0..length {
                for x in 0..width {
                    if idx >= block_data.len() {
                        break;
                    }
                    // VarInt decode from BlockData
                    let mut val = 0i32;
                    let mut shift = 0u32;
                    loop {
                        if idx >= block_data.len() {
                            break;
                        }
                        let b = block_data[idx];
                        idx += 1;
                        val |= ((b & 0x7F) as i32) << shift;
                        if (b & 0x80) == 0 {
                            break;
                        }
                        shift += 7;
                    }
                    if let Some(state) = palette_rev.get(&val) {
                        if !state.starts_with("minecraft:air") {
                            let (base_id, facing, delay, subtract) = parse_blockstate_props(state);
                            blocks.push(BlueprintBlock {
                                rel_pos: BlockPos::new(x, y, z),
                                block_id: base_id,
                                facing,
                                delay,
                                subtract_mode: subtract,
                            });
                        }
                    }
                }
            }
        }

        Ok(Self {
            name: name.to_string(),
            size: BlockPos::new(width, height, length),
            blocks,
        })
    }
}

fn parse_blockstate_props(state: &str) -> (String, Option<BlockFace>, u8, bool) {
    let base = state.split('[').next().unwrap_or(state).to_string();
    let mut facing = None;
    let mut delay = 1u8;
    let mut subtract = false;
    if let Some(props) = state.split('[').nth(1).map(|s| s.trim_end_matches(']')) {
        for kv in props.split(',') {
            let mut it = kv.split('=');
            let k = it.next().unwrap_or("");
            let v = it.next().unwrap_or("");
            match k {
                "facing" => {
                    facing = match v {
                        "north" => Some(BlockFace::North),
                        "south" => Some(BlockFace::South),
                        "east" => Some(BlockFace::East),
                        "west" => Some(BlockFace::West),
                        "up" => Some(BlockFace::Up),
                        "down" => Some(BlockFace::Down),
                        _ => None,
                    };
                }
                "delay" => delay = v.parse().unwrap_or(1),
                "mode" => subtract = v == "subtract",
                _ => {}
            }
        }
    }
    (base, facing, delay, subtract)
}

fn needs_floor_support(block_id: &str) -> bool {
    block_id.contains("redstone_wire")
        || block_id == "minecraft:redstone"
        || block_id.contains("repeater")
        || block_id.contains("comparator")
        || block_id.contains("torch")
        || block_id.contains("sand")
        || block_id.contains("gravel")
        || block_id.contains("rail")
}

/// Orders blueprint blocks bottom-up so solid supports always precede attached redstone / gravity blocks.
pub fn plan_blueprint_build(bp: &Blueprint3D, origin: BlockPos) -> Vec<OrderedBuildStep> {
    let mut sorted = bp.blocks.clone();
    sorted.sort_by_key(|b| {
        let attach_tier = if needs_floor_support(&b.block_id) { 1 } else { 0 };
        (b.rel_pos.y, attach_tier, b.rel_pos.z, b.rel_pos.x)
    });

    let occupied: HashSet<BlockPos> = sorted.iter().map(|b| b.rel_pos).collect();
    let mut steps = Vec::with_capacity(sorted.len());
    for b in sorted {
        let world_pos = origin.offset(b.rel_pos.x, b.rel_pos.y, b.rel_pos.z);
        let below = b.rel_pos.offset(0, -1, 0);
        let has_support = b.rel_pos.y == 0 || occupied.contains(&below);
        steps.push(OrderedBuildStep {
            world_pos,
            block_id: b.block_id,
            facing: b.facing,
            click_against: world_pos.offset(0, -1, 0),
            click_face: BlockFace::Up,
            needs_temporary_scaffold: !has_support,
        });
    }
    steps
}

/// Simulates 0-15 redstone signal propagation across wires, repeaters, comparators, torches, and blocks.
pub fn simulate_redstone_network(
    bp: &Blueprint3D,
    active_sources: &[BlockPos],
) -> HashMap<BlockPos, u8> {
    let map: HashMap<BlockPos, &BlueprintBlock> =
        bp.blocks.iter().map(|b| (b.rel_pos, b)).collect();
    let mut power: HashMap<BlockPos, u8> = HashMap::new();
    let mut queue: VecDeque<(BlockPos, u8)> = VecDeque::new();

    for &src in active_sources {
        power.insert(src, 15);
        queue.push_back((src, 15));
    }
    // Redstone torches act as default emitters unless powered from behind/below
    for b in &bp.blocks {
        if b.block_id.contains("redstone_torch") {
            let below_powered = active_sources.contains(&b.rel_pos.offset(0, -1, 0));
            if !below_powered {
                power.insert(b.rel_pos, 15);
                queue.push_back((b.rel_pos, 15));
            }
        }
    }

    while let Some((pos, lvl)) = queue.pop_front() {
        if lvl == 0 {
            continue;
        }
        let cur_block = map.get(&pos).copied();

        for face in [
            BlockFace::North,
            BlockFace::South,
            BlockFace::East,
            BlockFace::West,
            BlockFace::Up,
            BlockFace::Down,
        ] {
            let (dx, dy, dz) = face.normal();
            let next_pos = pos.offset(dx, dy, dz);
            let Some(nb) = map.get(&next_pos) else {
                continue;
            };

            let next_lvl = if nb.block_id.contains("repeater") {
                // Repeater only accepts input into its back face and outputs 15 forward
                if nb.facing == Some(face) {
                    15
                } else {
                    0
                }
            } else if nb.block_id.contains("comparator") {
                if nb.facing == Some(face) {
                    if nb.subtract_mode {
                        lvl.saturating_sub(2)
                    } else {
                        lvl
                    }
                } else {
                    0
                }
            } else if nb.block_id.contains("redstone_torch") {
                // Torch inverts incoming signal from support block
                if dy == 1 {
                    0
                } else {
                    *power.get(&next_pos).unwrap_or(&15)
                }
            } else if nb.block_id.contains("redstone") {
                // If coming out of a repeater/comparator, only emit along its facing direction at full boosted strength
                if let Some(cb) = cur_block {
                    if cb.block_id.contains("repeater") {
                        if cb.facing != Some(face) {
                            continue;
                        }
                        15
                    } else if cb.block_id.contains("comparator") {
                        if cb.facing != Some(face) {
                            continue;
                        }
                        lvl
                    } else {
                        lvl.saturating_sub(1)
                    }
                } else {
                    lvl.saturating_sub(1)
                }
            } else {
                // Solid block weakly powered
                lvl.saturating_sub(1)
            };

            if next_lvl > *power.get(&next_pos).unwrap_or(&0) {
                power.insert(next_pos, next_lvl);
                queue.push_back((next_pos, next_lvl));
            }
        }
    }

    power
}

pub fn diagnose_redstone_faults(
    bp: &Blueprint3D,
    active_sources: &[BlockPos],
) -> Vec<RedstoneFault> {
    let power = simulate_redstone_network(bp, active_sources);
    let mut faults = Vec::new();
    for b in &bp.blocks {
        if (b.block_id.contains("redstone_wire") || b.block_id == "minecraft:redstone")
            && !active_sources.is_empty()
            && *power.get(&b.rel_pos).unwrap_or(&0) == 0
        {
            faults.push(RedstoneFault {
                pos: b.rel_pos,
                fault_kind: "unpowered_wire_or_excess_decay".into(),
                detail: "Redstone line has 0 signal; check for missing repeater after 15 blocks or severed link.".into(),
            });
        }
        if b.block_id.contains("repeater") {
            if let Some(f) = b.facing {
                let (dx, dy, dz) = f.normal();
                let behind = b.rel_pos.offset(-dx, -dy, -dz);
                let ahead = b.rel_pos.offset(dx, dy, dz);
                let p_behind = *power.get(&behind).unwrap_or(&0);
                let p_ahead = *power.get(&ahead).unwrap_or(&0);
                if p_behind == 0 && p_ahead > 0 {
                    faults.push(RedstoneFault {
                        pos: b.rel_pos,
                        fault_kind: "reversed_repeater".into(),
                        detail: "Repeater appears backwards relative to powered output side.".into(),
                    });
                }
            }
        }
    }
    faults
}

pub fn generate_impulse_item_sorter(slices: u32) -> Blueprint3D {
    let mut blocks = Vec::new();
    for x in 0..slices as i32 {
        blocks.push(BlueprintBlock { rel_pos: BlockPos::new(x, 0, 0), block_id: "minecraft:chest".into(), facing: Some(BlockFace::South), delay: 1, subtract_mode: false });
        blocks.push(BlueprintBlock { rel_pos: BlockPos::new(x, 1, 1), block_id: "minecraft:stone".into(), facing: None, delay: 1, subtract_mode: false });
        blocks.push(BlueprintBlock { rel_pos: BlockPos::new(x, 0, 1), block_id: "minecraft:redstone_torch".into(), facing: Some(BlockFace::North), delay: 1, subtract_mode: false });
        blocks.push(BlueprintBlock { rel_pos: BlockPos::new(x, 1, 2), block_id: "minecraft:repeater".into(), facing: Some(BlockFace::North), delay: 1, subtract_mode: false });
        blocks.push(BlueprintBlock { rel_pos: BlockPos::new(x, 2, 2), block_id: "minecraft:redstone_wire".into(), facing: None, delay: 1, subtract_mode: false });
        blocks.push(BlueprintBlock { rel_pos: BlockPos::new(x, 2, 1), block_id: "minecraft:comparator".into(), facing: Some(BlockFace::South), delay: 1, subtract_mode: false });
        blocks.push(BlueprintBlock { rel_pos: BlockPos::new(x, 2, 0), block_id: "minecraft:hopper".into(), facing: Some(BlockFace::South), delay: 1, subtract_mode: false });
        blocks.push(BlueprintBlock { rel_pos: BlockPos::new(x, 3, 0), block_id: "minecraft:hopper".into(), facing: Some(BlockFace::East), delay: 1, subtract_mode: false });
    }
    Blueprint3D {
        name: format!("impulse_item_sorter_x{}", slices),
        size: BlockPos::new(slices as i32, 4, 3),
        blocks,
    }
}

pub fn generate_super_smelter(furnaces: u32) -> Blueprint3D {
    let mut blocks = Vec::new();
    for x in 0..furnaces as i32 {
        blocks.push(BlueprintBlock { rel_pos: BlockPos::new(x, 0, 0), block_id: "minecraft:hopper".into(), facing: Some(BlockFace::Down), delay: 1, subtract_mode: false });
        blocks.push(BlueprintBlock { rel_pos: BlockPos::new(x, 1, 0), block_id: "minecraft:furnace".into(), facing: Some(BlockFace::South), delay: 1, subtract_mode: false });
        blocks.push(BlueprintBlock { rel_pos: BlockPos::new(x, 1, 1), block_id: "minecraft:hopper".into(), facing: Some(BlockFace::North), delay: 1, subtract_mode: false });
        blocks.push(BlueprintBlock { rel_pos: BlockPos::new(x, 2, 0), block_id: "minecraft:hopper".into(), facing: Some(BlockFace::Down), delay: 1, subtract_mode: false });
    }
    Blueprint3D {
        name: format!("super_smelter_x{}", furnaces),
        size: BlockPos::new(furnaces as i32, 3, 2),
        blocks,
    }
}

pub fn generate_chest_full_shutoff() -> Blueprint3D {
    Blueprint3D {
        name: "chest_full_shutoff".into(),
        size: BlockPos::new(1, 2, 3),
        blocks: vec![
            BlueprintBlock { rel_pos: BlockPos::new(0, 0, 0), block_id: "minecraft:chest".into(), facing: None, delay: 1, subtract_mode: false },
            BlueprintBlock { rel_pos: BlockPos::new(0, 0, 1), block_id: "minecraft:comparator".into(), facing: Some(BlockFace::South), delay: 1, subtract_mode: true },
            BlueprintBlock { rel_pos: BlockPos::new(0, 0, 2), block_id: "minecraft:redstone_wire".into(), facing: None, delay: 1, subtract_mode: false },
        ],
    }
}

pub fn generate_hopper_clock(period_items: u32) -> Blueprint3D {
    let _ = period_items;
    Blueprint3D {
        name: "etho_hopper_clock".into(),
        size: BlockPos::new(4, 2, 1),
        blocks: vec![
            BlueprintBlock { rel_pos: BlockPos::new(0, 0, 0), block_id: "minecraft:sticky_piston".into(), facing: Some(BlockFace::East), delay: 1, subtract_mode: false },
            BlueprintBlock { rel_pos: BlockPos::new(1, 0, 0), block_id: "minecraft:redstone_block".into(), facing: None, delay: 1, subtract_mode: false },
            BlueprintBlock { rel_pos: BlockPos::new(1, 1, 0), block_id: "minecraft:hopper".into(), facing: Some(BlockFace::East), delay: 1, subtract_mode: false },
            BlueprintBlock { rel_pos: BlockPos::new(2, 1, 0), block_id: "minecraft:hopper".into(), facing: Some(BlockFace::West), delay: 1, subtract_mode: false },
            BlueprintBlock { rel_pos: BlockPos::new(3, 0, 0), block_id: "minecraft:sticky_piston".into(), facing: Some(BlockFace::West), delay: 1, subtract_mode: false },
        ],
    }
}

// Minimal NBT helper strictly for Sponge .schem parsing in brain
enum MiniNbt {
    Byte(i8),
    Short(i16),
    Int(i32),
    ByteArray(Vec<i8>),
    List,
    Compound(BTreeMap<String, MiniNbt>),
    Skip,
}
impl MiniNbt {
    fn as_int(&self) -> Option<i32> {
        match self {
            Self::Int(v) => Some(*v),
            Self::Short(v) => Some(*v as i32),
            Self::Byte(v) => Some(*v as i32),
            _ => None,
        }
    }
}
fn nbt_get_int(m: &BTreeMap<String, MiniNbt>, k: &str) -> Option<i32> {
    m.get(k).and_then(|v| v.as_int())
}
fn nbt_u8(c: &mut Cursor<&[u8]>) -> Result<u8> {
    let mut b = [0u8; 1];
    c.read_exact(&mut b)?;
    Ok(b[0])
}
fn nbt_i16(c: &mut Cursor<&[u8]>) -> Result<i16> {
    let mut b = [0u8; 2];
    c.read_exact(&mut b)?;
    Ok(i16::from_be_bytes(b))
}
fn nbt_i32(c: &mut Cursor<&[u8]>) -> Result<i32> {
    let mut b = [0u8; 4];
    c.read_exact(&mut b)?;
    Ok(i32::from_be_bytes(b))
}
fn nbt_str(c: &mut Cursor<&[u8]>) -> Result<String> {
    let l = nbt_i16(c)? as u16 as usize;
    let mut b = vec![0u8; l];
    c.read_exact(&mut b)?;
    Ok(String::from_utf8_lossy(&b).into_owned())
}
fn nbt_compound(c: &mut Cursor<&[u8]>) -> Result<BTreeMap<String, MiniNbt>> {
    let mut m = BTreeMap::new();
    loop {
        let id = nbt_u8(c)?;
        if id == 0 {
            break;
        }
        let k = nbt_str(c)?;
        let v = nbt_val(c, id)?;
        m.insert(k, v);
    }
    Ok(m)
}
fn nbt_val(c: &mut Cursor<&[u8]>, id: u8) -> Result<MiniNbt> {
    Ok(match id {
        1 => MiniNbt::Byte(nbt_u8(c)? as i8),
        2 => MiniNbt::Short(nbt_i16(c)?),
        3 => MiniNbt::Int(nbt_i32(c)?),
        4 | 6 => {
            let mut b = [0u8; 8];
            c.read_exact(&mut b)?;
            MiniNbt::Skip
        }
        5 => {
            let _ = nbt_i32(c)?;
            MiniNbt::Skip
        }
        7 => {
            let l = nbt_i32(c)?.max(0) as usize;
            let mut v = vec![0u8; l];
            c.read_exact(&mut v)?;
            MiniNbt::ByteArray(v.into_iter().map(|x| x as i8).collect())
        }
        8 => {
            let _ = nbt_str(c)?;
            MiniNbt::Skip
        }
        9 => {
            let elem = nbt_u8(c)?;
            let l = nbt_i32(c)?.max(0) as usize;
            for _ in 0..l {
                let _ = nbt_val(c, elem)?;
            }
            MiniNbt::List
        }
        10 => MiniNbt::Compound(nbt_compound(c)?),
        11 => {
            let l = nbt_i32(c)?.max(0) as usize;
            for _ in 0..l {
                let _ = nbt_i32(c)?;
            }
            MiniNbt::Skip
        }
        12 => {
            let l = nbt_i32(c)?.max(0) as usize;
            for _ in 0..l {
                let mut b = [0u8; 8];
                c.read_exact(&mut b)?;
            }
            MiniNbt::Skip
        }
        _ => MiniNbt::Skip,
    })
}
