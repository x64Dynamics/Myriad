use crate::codec::{WireCodecError, WireReader, WireResult, WireWriter};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum BodyKind {
    Protocol = 1,
    HeadlessModdedClient = 2,
    ServerFakePlayer = 3,
    HumanClient = 4,
    ServerPlugin = 5,
}

impl BodyKind {
    pub fn from_u8(v: u8) -> WireResult<Self> {
        match v {
            1 => Ok(Self::Protocol),
            2 => Ok(Self::HeadlessModdedClient),
            3 => Ok(Self::ServerFakePlayer),
            4 => Ok(Self::HumanClient),
            5 => Ok(Self::ServerPlugin),
            _ => Err(WireCodecError::InvalidEnum(v as u32, "BodyKind")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BlockPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl BlockPos {
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    pub fn offset(self, dx: i32, dy: i32, dz: i32) -> Self {
        Self { x: self.x + dx, y: self.y + dy, z: self.z + dz }
    }

    pub fn manhattan(self, other: Self) -> i32 {
        (self.x - other.x).abs() + (self.y - other.y).abs() + (self.z - other.z).abs()
    }

    pub fn dist_sq(self, other: Self) -> f64 {
        let dx = (self.x - other.x) as f64;
        let dy = (self.y - other.y) as f64;
        let dz = (self.z - other.z) as f64;
        dx * dx + dy * dy + dz * dz
    }

    pub fn write(&self, w: &mut WireWriter) {
        w.write_i32(self.x);
        w.write_i32(self.y);
        w.write_i32(self.z);
    }

    pub fn read(r: &mut WireReader<'_>) -> WireResult<Self> {
        Ok(Self {
            x: r.read_i32()?,
            y: r.read_i32()?,
            z: r.read_i32()?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Vec3d {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3d {
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub fn to_block_pos(self) -> BlockPos {
        BlockPos::new(
            self.x.floor() as i32,
            self.y.floor() as i32,
            self.z.floor() as i32,
        )
    }

    pub fn distance(self, other: Self) -> f64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        let dz = self.z - other.z;
        (dx * dx + dy * dy + dz * dz).sqrt()
    }

    pub fn write(&self, w: &mut WireWriter) {
        w.write_f64(self.x);
        w.write_f64(self.y);
        w.write_f64(self.z);
    }

    pub fn read(r: &mut WireReader<'_>) -> WireResult<Self> {
        Ok(Self {
            x: r.read_f64()?,
            y: r.read_f64()?,
            z: r.read_f64()?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum BlockFace {
    Down = 0,
    Up = 1,
    North = 2,
    South = 3,
    West = 4,
    East = 5,
}

impl BlockFace {
    pub fn from_u8(v: u8) -> WireResult<Self> {
        match v {
            0 => Ok(Self::Down),
            1 => Ok(Self::Up),
            2 => Ok(Self::North),
            3 => Ok(Self::South),
            4 => Ok(Self::West),
            5 => Ok(Self::East),
            _ => Err(WireCodecError::InvalidEnum(v as u32, "BlockFace")),
        }
    }

    pub fn normal(self) -> (i32, i32, i32) {
        match self {
            Self::Down => (0, -1, 0),
            Self::Up => (0, 1, 0),
            Self::North => (0, 0, -1),
            Self::South => (0, 0, 1),
            Self::West => (-1, 0, 0),
            Self::East => (1, 0, 0),
        }
    }
}

pub mod block_traits {
    pub const AIR: u32 = 1 << 0;
    pub const SOLID: u32 = 1 << 1;
    pub const PASSABLE: u32 = 1 << 2;
    pub const LIQUID_WATER: u32 = 1 << 3;
    pub const HAZARD_LAVA: u32 = 1 << 4;
    pub const HAZARD_FIRE: u32 = 1 << 5;
    pub const CLIMBABLE: u32 = 1 << 6;
    pub const CONTAINER: u32 = 1 << 7;
    pub const MACHINE: u32 = 1 << 8;
    pub const REDSTONE_WIRE: u32 = 1 << 9;
    pub const ELEVATOR: u32 = 1 << 10;
    pub const WAYSTONE: u32 = 1 << 11;
    pub const PORTAL: u32 = 1 << 12;
    pub const CREATE_BELT: u32 = 1 << 13;
    pub const CROP: u32 = 1 << 14;
    pub const LOG: u32 = 1 << 15;
    pub const ORE_FORTUNE: u32 = 1 << 16;
    pub const GRAVITY_BLOCK: u32 = 1 << 17;
    pub const UNBREAKABLE: u32 = 1 << 18;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaletteEntry {
    pub block_id: String,
    pub traits: u32,
    pub hardness_millis: u32,
}

impl PaletteEntry {
    pub fn write(&self, w: &mut WireWriter) {
        w.write_string(&self.block_id);
        w.write_u32(self.traits);
        w.write_u32(self.hardness_millis);
    }

    pub fn read(r: &mut WireReader<'_>) -> WireResult<Self> {
        Ok(Self {
            block_id: r.read_string()?,
            traits: r.read_u32()?,
            hardness_millis: r.read_u32()?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemStackWire {
    pub slot: i16,
    pub item_id: String,
    pub count: u32,
    pub max_count: u32,
    pub damage: u32,
    pub max_damage: u32,
    pub category: String,
    pub enchantments: Vec<(String, u16)>,
    pub nested_items: Vec<(String, u32)>,
}

impl ItemStackWire {
    pub fn new(slot: i16, item_id: impl Into<String>, count: u32) -> Self {
        Self {
            slot,
            item_id: item_id.into(),
            count,
            max_count: 64,
            damage: 0,
            max_damage: 0,
            category: "misc".to_string(),
            enchantments: Vec::new(),
            nested_items: Vec::new(),
        }
    }

    pub fn write(&self, w: &mut WireWriter) {
        w.write_i16(self.slot);
        w.write_string(&self.item_id);
        w.write_varint(self.count as i32);
        w.write_varint(self.max_count as i32);
        w.write_varint(self.damage as i32);
        w.write_varint(self.max_damage as i32);
        w.write_string(&self.category);
        w.write_varint(self.enchantments.len() as i32);
        for (id, lvl) in &self.enchantments {
            w.write_string(id);
            w.write_u16(*lvl);
        }
        w.write_varint(self.nested_items.len() as i32);
        for (id, qty) in &self.nested_items {
            w.write_string(id);
            w.write_varint(*qty as i32);
        }
    }

    pub fn read(r: &mut WireReader<'_>) -> WireResult<Self> {
        let slot = r.read_i16()?;
        let item_id = r.read_string()?;
        let count = r.read_varint()? as u32;
        let max_count = r.read_varint()? as u32;
        let damage = r.read_varint()? as u32;
        let max_damage = r.read_varint()? as u32;
        let category = r.read_string()?;
        let ench_len = r.read_varint()?.max(0) as usize;
        let mut enchantments = Vec::with_capacity(ench_len);
        for _ in 0..ench_len {
            enchantments.push((r.read_string()?, r.read_u16()?));
        }
        let nested_len = r.read_varint()?.max(0) as usize;
        let mut nested_items = Vec::with_capacity(nested_len);
        for _ in 0..nested_len {
            nested_items.push((r.read_string()?, r.read_varint()? as u32));
        }
        Ok(Self {
            slot,
            item_id,
            count,
            max_count,
            damage,
            max_damage,
            category,
            enchantments,
            nested_items,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KinematicsPolicy {
    pub max_yaw_deg_per_tick: f32,
    pub max_pitch_deg_per_tick: f32,
    pub max_reach: f32,
    pub require_los: bool,
    pub min_click_interval_ms: u32,
    pub click_jitter_ms: u32,
}

impl Default for KinematicsPolicy {
    fn default() -> Self {
        Self {
            max_yaw_deg_per_tick: 18.0,
            max_pitch_deg_per_tick: 14.0,
            max_reach: 4.5,
            require_los: true,
            min_click_interval_ms: 85,
            click_jitter_ms: 35,
        }
    }
}

impl KinematicsPolicy {
    pub fn write(&self, w: &mut WireWriter) {
        w.write_f32(self.max_yaw_deg_per_tick);
        w.write_f32(self.max_pitch_deg_per_tick);
        w.write_f32(self.max_reach);
        w.write_bool(self.require_los);
        w.write_u32(self.min_click_interval_ms);
        w.write_u32(self.click_jitter_ms);
    }

    pub fn read(r: &mut WireReader<'_>) -> WireResult<Self> {
        Ok(Self {
            max_yaw_deg_per_tick: r.read_f32()?,
            max_pitch_deg_per_tick: r.read_f32()?,
            max_reach: r.read_f32()?,
            require_los: r.read_bool()?,
            min_click_interval_ms: r.read_u32()?,
            click_jitter_ms: r.read_u32()?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum MovementKindWire {
    Traverse = 0,
    Ascend = 1,
    Descend = 2,
    Diagonal = 3,
    Downward = 4,
    Fall = 5,
    Pillar = 6,
    Parkour = 7,
    Swim = 8,
    ElevatorHop = 9,
    WaystoneJump = 10,
    NetherPortalCross = 11,
    CreateBeltRide = 12,
    JetpackAscend = 13,
    ElytraGlide = 14,
}

impl MovementKindWire {
    pub fn from_u8(v: u8) -> WireResult<Self> {
        match v {
            0 => Ok(Self::Traverse),
            1 => Ok(Self::Ascend),
            2 => Ok(Self::Descend),
            3 => Ok(Self::Diagonal),
            4 => Ok(Self::Downward),
            5 => Ok(Self::Fall),
            6 => Ok(Self::Pillar),
            7 => Ok(Self::Parkour),
            8 => Ok(Self::Swim),
            9 => Ok(Self::ElevatorHop),
            10 => Ok(Self::WaystoneJump),
            11 => Ok(Self::NetherPortalCross),
            12 => Ok(Self::CreateBeltRide),
            13 => Ok(Self::JetpackAscend),
            14 => Ok(Self::ElytraGlide),
            _ => Err(WireCodecError::InvalidEnum(v as u32, "MovementKindWire")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WaypointNode {
    pub pos: BlockPos,
    pub movement_kind: MovementKindWire,
    pub look_yaw: f32,
    pub look_pitch: f32,
    pub target_face: Option<BlockFace>,
}

impl WaypointNode {
    pub fn write(&self, w: &mut WireWriter) {
        self.pos.write(w);
        w.write_u8(self.movement_kind as u8);
        w.write_f32(self.look_yaw);
        w.write_f32(self.look_pitch);
        match self.target_face {
            Some(f) => {
                w.write_bool(true);
                w.write_u8(f as u8);
            }
            None => w.write_bool(false),
        }
    }

    pub fn read(r: &mut WireReader<'_>) -> WireResult<Self> {
        let pos = BlockPos::read(r)?;
        let movement_kind = MovementKindWire::from_u8(r.read_u8()?)?;
        let look_yaw = r.read_f32()?;
        let look_pitch = r.read_f32()?;
        let target_face = if r.read_bool()? {
            Some(BlockFace::from_u8(r.read_u8()?)?)
        } else {
            None
        };
        Ok(Self {
            pos,
            movement_kind,
            look_yaw,
            look_pitch,
            target_face,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerClickOp {
    pub slot: i16,
    pub button: u8,
    pub click_mode: u8,
    pub delay_ms: u32,
}

impl ContainerClickOp {
    pub fn write(&self, w: &mut WireWriter) {
        w.write_i16(self.slot);
        w.write_u8(self.button);
        w.write_u8(self.click_mode);
        w.write_u32(self.delay_ms);
    }

    pub fn read(r: &mut WireReader<'_>) -> WireResult<Self> {
        Ok(Self {
            slot: r.read_i16()?,
            button: r.read_u8()?,
            click_mode: r.read_u8()?,
            delay_ms: r.read_u32()?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntityObservation {
    pub entity_id: u64,
    pub kind: String,
    pub name: String,
    pub pos: Vec3d,
    pub is_player: bool,
    pub is_item_drop: bool,
    pub hostile: bool,
}

impl EntityObservation {
    pub fn write(&self, w: &mut WireWriter) {
        w.write_u64(self.entity_id);
        w.write_string(&self.kind);
        w.write_string(&self.name);
        self.pos.write(w);
        w.write_bool(self.is_player);
        w.write_bool(self.is_item_drop);
        w.write_bool(self.hostile);
    }

    pub fn read(r: &mut WireReader<'_>) -> WireResult<Self> {
        Ok(Self {
            entity_id: r.read_u64()?,
            kind: r.read_string()?,
            name: r.read_string()?,
            pos: Vec3d::read(r)?,
            is_player: r.read_bool()?,
            is_item_drop: r.read_bool()?,
            hostile: r.read_bool()?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipeEntryWire {
    pub recipe_id: String,
    pub machine_type: String,
    pub inputs: Vec<(String, u32)>,
    pub catalysts: Vec<String>,
    pub outputs: Vec<(String, u32)>,
    pub byproducts: Vec<(String, u32)>,
    pub energy_per_tick: u32,
    pub duration_ticks: u32,
}

impl RecipeEntryWire {
    pub fn write(&self, w: &mut WireWriter) {
        w.write_string(&self.recipe_id);
        w.write_string(&self.machine_type);
        w.write_varint(self.inputs.len() as i32);
        for (id, qty) in &self.inputs {
            w.write_string(id);
            w.write_varint(*qty as i32);
        }
        w.write_varint(self.catalysts.len() as i32);
        for cat in &self.catalysts {
            w.write_string(cat);
        }
        w.write_varint(self.outputs.len() as i32);
        for (id, qty) in &self.outputs {
            w.write_string(id);
            w.write_varint(*qty as i32);
        }
        w.write_varint(self.byproducts.len() as i32);
        for (id, qty) in &self.byproducts {
            w.write_string(id);
            w.write_varint(*qty as i32);
        }
        w.write_u32(self.energy_per_tick);
        w.write_u32(self.duration_ticks);
    }

    pub fn read(r: &mut WireReader<'_>) -> WireResult<Self> {
        let recipe_id = r.read_string()?;
        let machine_type = r.read_string()?;
        let in_len = r.read_varint()?.max(0) as usize;
        let mut inputs = Vec::with_capacity(in_len);
        for _ in 0..in_len {
            inputs.push((r.read_string()?, r.read_varint()? as u32));
        }
        let cat_len = r.read_varint()?.max(0) as usize;
        let mut catalysts = Vec::with_capacity(cat_len);
        for _ in 0..cat_len {
            catalysts.push(r.read_string()?);
        }
        let out_len = r.read_varint()?.max(0) as usize;
        let mut outputs = Vec::with_capacity(out_len);
        for _ in 0..out_len {
            outputs.push((r.read_string()?, r.read_varint()? as u32));
        }
        let by_len = r.read_varint()?.max(0) as usize;
        let mut byproducts = Vec::with_capacity(by_len);
        for _ in 0..by_len {
            byproducts.push((r.read_string()?, r.read_varint()? as u32));
        }
        let energy_per_tick = r.read_u32()?;
        let duration_ticks = r.read_u32()?;
        Ok(Self {
            recipe_id,
            machine_type,
            inputs,
            catalysts,
            outputs,
            byproducts,
            energy_per_tick,
            duration_ticks,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaceCapabilityWire {
    pub face: BlockFace,
    pub supports_item: bool,
    pub supports_fluid: bool,
    pub supports_energy: bool,
    pub supports_rotation: bool,
    pub port_role: String,
}

impl FaceCapabilityWire {
    pub fn write(&self, w: &mut WireWriter) {
        w.write_u8(self.face as u8);
        w.write_bool(self.supports_item);
        w.write_bool(self.supports_fluid);
        w.write_bool(self.supports_energy);
        w.write_bool(self.supports_rotation);
        w.write_string(&self.port_role);
    }

    pub fn read(r: &mut WireReader<'_>) -> WireResult<Self> {
        Ok(Self {
            face: BlockFace::from_u8(r.read_u8()?)?,
            supports_item: r.read_bool()?,
            supports_fluid: r.read_bool()?,
            supports_energy: r.read_bool()?,
            supports_rotation: r.read_bool()?,
            port_role: r.read_string()?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestEntryWire {
    pub quest_id: String,
    pub title: String,
    pub prerequisites: Vec<String>,
    pub required_items: Vec<(String, u32)>,
    pub completed: bool,
}

impl QuestEntryWire {
    pub fn write(&self, w: &mut WireWriter) {
        w.write_string(&self.quest_id);
        w.write_string(&self.title);
        w.write_varint(self.prerequisites.len() as i32);
        for p in &self.prerequisites {
            w.write_string(p);
        }
        w.write_varint(self.required_items.len() as i32);
        for (id, qty) in &self.required_items {
            w.write_string(id);
            w.write_varint(*qty as i32);
        }
        w.write_bool(self.completed);
    }

    pub fn read(r: &mut WireReader<'_>) -> WireResult<Self> {
        let quest_id = r.read_string()?;
        let title = r.read_string()?;
        let pre_len = r.read_varint()?.max(0) as usize;
        let mut prerequisites = Vec::with_capacity(pre_len);
        for _ in 0..pre_len {
            prerequisites.push(r.read_string()?);
        }
        let req_len = r.read_varint()?.max(0) as usize;
        let mut required_items = Vec::with_capacity(req_len);
        for _ in 0..req_len {
            required_items.push((r.read_string()?, r.read_varint()? as u32));
        }
        let completed = r.read_bool()?;
        Ok(Self {
            quest_id,
            title,
            prerequisites,
            required_items,
            completed,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum MotorKind {
    Stop = 0,
    DigBlock = 1,
    PlaceBlockState = 2,
    InteractBlockFace = 3,
    UseHeldItem = 4,
    EquipHotbar = 5,
    DropStack = 6,
    AttackEntity = 7,
    SmoothLookAt = 8,
}

impl MotorKind {
    pub fn from_u8(v: u8) -> WireResult<Self> {
        match v {
            0 => Ok(Self::Stop),
            1 => Ok(Self::DigBlock),
            2 => Ok(Self::PlaceBlockState),
            3 => Ok(Self::InteractBlockFace),
            4 => Ok(Self::UseHeldItem),
            5 => Ok(Self::EquipHotbar),
            6 => Ok(Self::DropStack),
            7 => Ok(Self::AttackEntity),
            8 => Ok(Self::SmoothLookAt),
            _ => Err(WireCodecError::InvalidEnum(v as u32, "MotorKind")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HudZoneWire {
    pub name: String,
    pub kind: String,
    pub min: BlockPos,
    pub max: BlockPos,
}

impl HudZoneWire {
    pub fn write(&self, w: &mut WireWriter) {
        w.write_string(&self.name);
        w.write_string(&self.kind);
        self.min.write(w);
        self.max.write(w);
    }

    pub fn read(r: &mut WireReader<'_>) -> WireResult<Self> {
        Ok(Self {
            name: r.read_string()?,
            kind: r.read_string()?,
            min: BlockPos::read(r)?,
            max: BlockPos::read(r)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockStateRangeWire {
    pub start_id: i32,
    pub end_id: i32,
    pub block_id: String,
    pub traits: u32,
    pub hardness_millis: i32,
}

impl BlockStateRangeWire {
    pub fn write(&self, w: &mut WireWriter) {
        w.write_varint(self.start_id);
        w.write_varint(self.end_id);
        w.write_string(&self.block_id);
        w.write_u32(self.traits);
        w.write_i32(self.hardness_millis);
    }

    pub fn read(r: &mut WireReader<'_>) -> WireResult<Self> {
        Ok(Self {
            start_id: r.read_varint()?,
            end_id: r.read_varint()?,
            block_id: r.read_string()?,
            traits: r.read_u32()?,
            hardness_millis: r.read_i32()?,
        })
    }
}

