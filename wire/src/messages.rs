use crate::codec::{frame_message, WireCodecError, WireReader, WireResult, WireWriter};
use crate::types::*;
use serde::{Deserialize, Serialize};

pub mod opcode {
    pub const HELLO: u16 = 0x0001;
    pub const WELCOME: u16 = 0x0002;
    pub const HEARTBEAT: u16 = 0x0003;
    pub const HEARTBEAT_ACK: u16 = 0x0004;
    pub const BOT_TELEMETRY: u16 = 0x0005;
    pub const CHUNK_SECTION_DELTA: u16 = 0x0006;
    pub const BLOCK_UPDATE: u16 = 0x0007;
    pub const ENTITY_DELTA_BATCH: u16 = 0x0008;
    pub const INVENTORY_SNAPSHOT: u16 = 0x0009;
    pub const CHAT_INBOUND: u16 = 0x000A;
    pub const REGISTRY_CATALOG_BATCH: u16 = 0x000B;
    pub const RECIPE_BATCH: u16 = 0x000C;
    pub const CAPABILITY_PROBE_REPORT: u16 = 0x000D;
    pub const QUEST_BOOK_BATCH: u16 = 0x000E;
    pub const ACTION_ACK: u16 = 0x000F;
    pub const BOT_DEATH_EVENT: u16 = 0x0010;
    pub const SET_WAYPOINT_PATH: u16 = 0x0011;
    pub const MOTOR_COMMAND: u16 = 0x0012;
    pub const CONTAINER_CLICK_BATCH: u16 = 0x0013;
    pub const SEND_CHAT_OUT: u16 = 0x0014;
    pub const HUD_OVERLAY_UPDATE: u16 = 0x0015;
    pub const UNIVERSAL_COMMAND: u16 = 0x0016;
    pub const UNIVERSAL_STATE: u16 = 0x0017;
    pub const VIDEO_FRAME: u16 = 0x0018;
    pub const BLOCK_STATE_MAP: u16 = 0x0019;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum WireMessage {
    Hello {
        bot_id: String,
        bot_name: String,
        body_kind: BodyKind,
        mc_version: String,
        loader: String,
        role_preset: String,
        capabilities: Vec<String>,
    },
    Welcome {
        session_id: String,
        autonomy_profile: String,
        kinematics: KinematicsPolicy,
    },
    Heartbeat {
        timestamp_ms: u64,
    },
    HeartbeatAck {
        timestamp_ms: u64,
    },
    BotTelemetry {
        bot_id: String,
        dimension: String,
        pos: Vec3d,
        vel: Vec3d,
        yaw: f32,
        pitch: f32,
        health: f32,
        food: u16,
        selected_slot: u8,
        active_task: Option<String>,
    },
    ChunkSectionDelta {
        dimension: String,
        cx: i32,
        cy: i32,
        cz: i32,
        palette: Vec<PaletteEntry>,
        indices: Vec<u16>,
    },
    BlockUpdate {
        dimension: String,
        pos: BlockPos,
        block_id: String,
        traits: u32,
        hardness_millis: u32,
    },
    EntityDeltaBatch {
        dimension: String,
        entities: Vec<EntityObservation>,
    },
    InventorySnapshot {
        bot_id: String,
        container_id: i32,
        container_title: Option<String>,
        player_slots: Vec<ItemStackWire>,
        container_slots: Vec<ItemStackWire>,
    },
    ChatInbound {
        sender: String,
        message: String,
        is_whisper: bool,
        sender_pos: Option<Vec3d>,
        dimension: String,
    },
    RegistryCatalogBatch {
        items: Vec<(String, String)>,
    },
    RecipeBatch {
        recipes: Vec<RecipeEntryWire>,
    },
    CapabilityProbeReport {
        dimension: String,
        pos: BlockPos,
        block_id: String,
        faces: Vec<FaceCapabilityWire>,
    },
    QuestBookBatch {
        quests: Vec<QuestEntryWire>,
    },
    ActionAck {
        action_id: u64,
        success: bool,
        reason: Option<String>,
    },
    BotDeathEvent {
        bot_id: String,
        dimension: String,
        pos: BlockPos,
        cause: String,
    },
    SetWaypointPath {
        path_id: u64,
        dimension: String,
        nodes: Vec<WaypointNode>,
    },
    MotorCommand {
        action_id: u64,
        kind: MotorKind,
        pos: Option<BlockPos>,
        face: Option<BlockFace>,
        block_state: Option<String>,
        entity_id: Option<u64>,
        hotbar_slot: Option<u8>,
        look_yaw: f32,
        look_pitch: f32,
    },
    ContainerClickBatch {
        action_id: u64,
        container_id: i32,
        ops: Vec<ContainerClickOp>,
    },
    SendChatOut {
        message: String,
    },
    HudOverlayUpdate {
        bot_summaries: Vec<(String, Vec3d, String)>,
        active_path: Vec<BlockPos>,
        zones: Vec<HudZoneWire>,
    },
    UniversalCommand {
        action_id: u64,
        action_kind: String,
        payload_json: String,
    },
    UniversalState {
        bot_id: String,
        action_id: u64,
        state_kind: String,
        payload_json: String,
    },
    VideoFrame {
        bot_id: String,
        width: u16,
        height: u16,
        mime: String,
        timestamp_ms: u64,
        frame_bytes: Vec<u8>,
    },
    BlockStateMap {
        mc_version: String,
        ranges: Vec<BlockStateRangeWire>,
    },
}

impl WireMessage {
    pub fn opcode(&self) -> u16 {
        match self {
            Self::Hello { .. } => opcode::HELLO,
            Self::Welcome { .. } => opcode::WELCOME,
            Self::Heartbeat { .. } => opcode::HEARTBEAT,
            Self::HeartbeatAck { .. } => opcode::HEARTBEAT_ACK,
            Self::BotTelemetry { .. } => opcode::BOT_TELEMETRY,
            Self::ChunkSectionDelta { .. } => opcode::CHUNK_SECTION_DELTA,
            Self::BlockUpdate { .. } => opcode::BLOCK_UPDATE,
            Self::EntityDeltaBatch { .. } => opcode::ENTITY_DELTA_BATCH,
            Self::InventorySnapshot { .. } => opcode::INVENTORY_SNAPSHOT,
            Self::ChatInbound { .. } => opcode::CHAT_INBOUND,
            Self::RegistryCatalogBatch { .. } => opcode::REGISTRY_CATALOG_BATCH,
            Self::RecipeBatch { .. } => opcode::RECIPE_BATCH,
            Self::CapabilityProbeReport { .. } => opcode::CAPABILITY_PROBE_REPORT,
            Self::QuestBookBatch { .. } => opcode::QUEST_BOOK_BATCH,
            Self::ActionAck { .. } => opcode::ACTION_ACK,
            Self::BotDeathEvent { .. } => opcode::BOT_DEATH_EVENT,
            Self::SetWaypointPath { .. } => opcode::SET_WAYPOINT_PATH,
            Self::MotorCommand { .. } => opcode::MOTOR_COMMAND,
            Self::ContainerClickBatch { .. } => opcode::CONTAINER_CLICK_BATCH,
            Self::SendChatOut { .. } => opcode::SEND_CHAT_OUT,
            Self::HudOverlayUpdate { .. } => opcode::HUD_OVERLAY_UPDATE,
            Self::UniversalCommand { .. } => opcode::UNIVERSAL_COMMAND,
            Self::UniversalState { .. } => opcode::UNIVERSAL_STATE,
            Self::VideoFrame { .. } => opcode::VIDEO_FRAME,
            Self::BlockStateMap { .. } => opcode::BLOCK_STATE_MAP,
        }
    }

    pub fn encode_payload(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        match self {
            Self::Hello {
                bot_id,
                bot_name,
                body_kind,
                mc_version,
                loader,
                role_preset,
                capabilities,
            } => {
                w.write_string(bot_id);
                w.write_string(bot_name);
                w.write_u8(*body_kind as u8);
                w.write_string(mc_version);
                w.write_string(loader);
                w.write_string(role_preset);
                w.write_varint(capabilities.len() as i32);
                for c in capabilities {
                    w.write_string(c);
                }
            }
            Self::Welcome {
                session_id,
                autonomy_profile,
                kinematics,
            } => {
                w.write_string(session_id);
                w.write_string(autonomy_profile);
                kinematics.write(&mut w);
            }
            Self::Heartbeat { timestamp_ms } => w.write_u64(*timestamp_ms),
            Self::HeartbeatAck { timestamp_ms } => w.write_u64(*timestamp_ms),
            Self::BotTelemetry {
                bot_id,
                dimension,
                pos,
                vel,
                yaw,
                pitch,
                health,
                food,
                selected_slot,
                active_task,
            } => {
                w.write_string(bot_id);
                w.write_string(dimension);
                pos.write(&mut w);
                vel.write(&mut w);
                w.write_f32(*yaw);
                w.write_f32(*pitch);
                w.write_f32(*health);
                w.write_u16(*food);
                w.write_u8(*selected_slot);
                w.write_opt_string(active_task.as_deref());
            }
            Self::ChunkSectionDelta {
                dimension,
                cx,
                cy,
                cz,
                palette,
                indices,
            } => {
                w.write_string(dimension);
                w.write_i32(*cx);
                w.write_i32(*cy);
                w.write_i32(*cz);
                w.write_varint(palette.len() as i32);
                for p in palette {
                    p.write(&mut w);
                }
                w.write_varint(indices.len() as i32);
                for idx in indices {
                    w.write_u16(*idx);
                }
            }
            Self::BlockUpdate {
                dimension,
                pos,
                block_id,
                traits,
                hardness_millis,
            } => {
                w.write_string(dimension);
                pos.write(&mut w);
                w.write_string(block_id);
                w.write_u32(*traits);
                w.write_u32(*hardness_millis);
            }
            Self::EntityDeltaBatch { dimension, entities } => {
                w.write_string(dimension);
                w.write_varint(entities.len() as i32);
                for e in entities {
                    e.write(&mut w);
                }
            }
            Self::InventorySnapshot {
                bot_id,
                container_id,
                container_title,
                player_slots,
                container_slots,
            } => {
                w.write_string(bot_id);
                w.write_i32(*container_id);
                w.write_opt_string(container_title.as_deref());
                w.write_varint(player_slots.len() as i32);
                for s in player_slots {
                    s.write(&mut w);
                }
                w.write_varint(container_slots.len() as i32);
                for s in container_slots {
                    s.write(&mut w);
                }
            }
            Self::ChatInbound {
                sender,
                message,
                is_whisper,
                sender_pos,
                dimension,
            } => {
                w.write_string(sender);
                w.write_string(message);
                w.write_bool(*is_whisper);
                match sender_pos {
                    Some(p) => {
                        w.write_bool(true);
                        p.write(&mut w);
                    }
                    None => w.write_bool(false),
                }
                w.write_string(dimension);
            }
            Self::RegistryCatalogBatch { items } => {
                w.write_varint(items.len() as i32);
                for (id, cat) in items {
                    w.write_string(id);
                    w.write_string(cat);
                }
            }
            Self::RecipeBatch { recipes } => {
                w.write_varint(recipes.len() as i32);
                for r in recipes {
                    r.write(&mut w);
                }
            }
            Self::CapabilityProbeReport {
                dimension,
                pos,
                block_id,
                faces,
            } => {
                w.write_string(dimension);
                pos.write(&mut w);
                w.write_string(block_id);
                w.write_varint(faces.len() as i32);
                for f in faces {
                    f.write(&mut w);
                }
            }
            Self::QuestBookBatch { quests } => {
                w.write_varint(quests.len() as i32);
                for q in quests {
                    q.write(&mut w);
                }
            }
            Self::ActionAck {
                action_id,
                success,
                reason,
            } => {
                w.write_u64(*action_id);
                w.write_bool(*success);
                w.write_opt_string(reason.as_deref());
            }
            Self::BotDeathEvent {
                bot_id,
                dimension,
                pos,
                cause,
            } => {
                w.write_string(bot_id);
                w.write_string(dimension);
                pos.write(&mut w);
                w.write_string(cause);
            }
            Self::SetWaypointPath {
                path_id,
                dimension,
                nodes,
            } => {
                w.write_u64(*path_id);
                w.write_string(dimension);
                w.write_varint(nodes.len() as i32);
                for n in nodes {
                    n.write(&mut w);
                }
            }
            Self::MotorCommand {
                action_id,
                kind,
                pos,
                face,
                block_state,
                entity_id,
                hotbar_slot,
                look_yaw,
                look_pitch,
            } => {
                w.write_u64(*action_id);
                w.write_u8(*kind as u8);
                match pos {
                    Some(p) => {
                        w.write_bool(true);
                        p.write(&mut w);
                    }
                    None => w.write_bool(false),
                }
                match face {
                    Some(f) => {
                        w.write_bool(true);
                        w.write_u8(*f as u8);
                    }
                    None => w.write_bool(false),
                }
                w.write_opt_string(block_state.as_deref());
                match entity_id {
                    Some(eid) => {
                        w.write_bool(true);
                        w.write_u64(*eid);
                    }
                    None => w.write_bool(false),
                }
                match hotbar_slot {
                    Some(s) => {
                        w.write_bool(true);
                        w.write_u8(*s);
                    }
                    None => w.write_bool(false),
                }
                w.write_f32(*look_yaw);
                w.write_f32(*look_pitch);
            }
            Self::ContainerClickBatch {
                action_id,
                container_id,
                ops,
            } => {
                w.write_u64(*action_id);
                w.write_i32(*container_id);
                w.write_varint(ops.len() as i32);
                for op in ops {
                    op.write(&mut w);
                }
            }
            Self::SendChatOut { message } => {
                w.write_string(message);
            }
            Self::HudOverlayUpdate {
                bot_summaries,
                active_path,
                zones,
            } => {
                w.write_varint(bot_summaries.len() as i32);
                for (name, pos, task) in bot_summaries {
                    w.write_string(name);
                    pos.write(&mut w);
                    w.write_string(task);
                }
                w.write_varint(active_path.len() as i32);
                for p in active_path {
                    p.write(&mut w);
                }
                w.write_varint(zones.len() as i32);
                for z in zones {
                    z.write(&mut w);
                }
            }
            Self::UniversalCommand {
                action_id,
                action_kind,
                payload_json,
            } => {
                w.write_u64(*action_id);
                w.write_string(action_kind);
                w.write_string(payload_json);
            }
            Self::UniversalState {
                bot_id,
                action_id,
                state_kind,
                payload_json,
            } => {
                w.write_string(bot_id);
                w.write_u64(*action_id);
                w.write_string(state_kind);
                w.write_string(payload_json);
            }
            Self::VideoFrame {
                bot_id,
                width,
                height,
                mime,
                timestamp_ms,
                frame_bytes,
            } => {
                w.write_string(bot_id);
                w.write_u16(*width);
                w.write_u16(*height);
                w.write_string(mime);
                w.write_u64(*timestamp_ms);
                w.write_bytes(frame_bytes);
            }
            Self::BlockStateMap { mc_version, ranges } => {
                w.write_string(mc_version);
                w.write_varint(ranges.len() as i32);
                for range in ranges {
                    range.write(&mut w);
                }
            }
        }
        w.into_bytes()
    }

    pub fn encode_frame(&self) -> WireResult<Vec<u8>> {
        frame_message(self.opcode(), &self.encode_payload())
    }

    pub fn decode_payload(opcode_val: u16, payload: &[u8]) -> WireResult<Self> {
        let mut r = WireReader::new(payload);
        match opcode_val {
            opcode::HELLO => {
                let bot_id = r.read_string()?;
                let bot_name = r.read_string()?;
                let body_kind = BodyKind::from_u8(r.read_u8()?)?;
                let mc_version = r.read_string()?;
                let loader = r.read_string()?;
                let role_preset = r.read_string()?;
                let cap_len = r.read_varint()?.max(0) as usize;
                let mut capabilities = Vec::with_capacity(cap_len);
                for _ in 0..cap_len {
                    capabilities.push(r.read_string()?);
                }
                Ok(Self::Hello {
                    bot_id,
                    bot_name,
                    body_kind,
                    mc_version,
                    loader,
                    role_preset,
                    capabilities,
                })
            }
            opcode::WELCOME => Ok(Self::Welcome {
                session_id: r.read_string()?,
                autonomy_profile: r.read_string()?,
                kinematics: KinematicsPolicy::read(&mut r)?,
            }),
            opcode::HEARTBEAT => Ok(Self::Heartbeat {
                timestamp_ms: r.read_u64()?,
            }),
            opcode::HEARTBEAT_ACK => Ok(Self::HeartbeatAck {
                timestamp_ms: r.read_u64()?,
            }),
            opcode::BOT_TELEMETRY => Ok(Self::BotTelemetry {
                bot_id: r.read_string()?,
                dimension: r.read_string()?,
                pos: Vec3d::read(&mut r)?,
                vel: Vec3d::read(&mut r)?,
                yaw: r.read_f32()?,
                pitch: r.read_f32()?,
                health: r.read_f32()?,
                food: r.read_u16()?,
                selected_slot: r.read_u8()?,
                active_task: r.read_opt_string()?,
            }),
            opcode::CHUNK_SECTION_DELTA => {
                let dimension = r.read_string()?;
                let cx = r.read_i32()?;
                let cy = r.read_i32()?;
                let cz = r.read_i32()?;
                let pal_len = r.read_varint()?.max(0) as usize;
                let mut palette = Vec::with_capacity(pal_len);
                for _ in 0..pal_len {
                    palette.push(PaletteEntry::read(&mut r)?);
                }
                let idx_len = r.read_varint()?.max(0) as usize;
                let mut indices = Vec::with_capacity(idx_len);
                for _ in 0..idx_len {
                    indices.push(r.read_u16()?);
                }
                Ok(Self::ChunkSectionDelta {
                    dimension,
                    cx,
                    cy,
                    cz,
                    palette,
                    indices,
                })
            }
            opcode::BLOCK_UPDATE => Ok(Self::BlockUpdate {
                dimension: r.read_string()?,
                pos: BlockPos::read(&mut r)?,
                block_id: r.read_string()?,
                traits: r.read_u32()?,
                hardness_millis: r.read_u32()?,
            }),
            opcode::ENTITY_DELTA_BATCH => {
                let dimension = r.read_string()?;
                let len = r.read_varint()?.max(0) as usize;
                let mut entities = Vec::with_capacity(len);
                for _ in 0..len {
                    entities.push(EntityObservation::read(&mut r)?);
                }
                Ok(Self::EntityDeltaBatch { dimension, entities })
            }
            opcode::INVENTORY_SNAPSHOT => {
                let bot_id = r.read_string()?;
                let container_id = r.read_i32()?;
                let container_title = r.read_opt_string()?;
                let p_len = r.read_varint()?.max(0) as usize;
                let mut player_slots = Vec::with_capacity(p_len);
                for _ in 0..p_len {
                    player_slots.push(ItemStackWire::read(&mut r)?);
                }
                let c_len = r.read_varint()?.max(0) as usize;
                let mut container_slots = Vec::with_capacity(c_len);
                for _ in 0..c_len {
                    container_slots.push(ItemStackWire::read(&mut r)?);
                }
                Ok(Self::InventorySnapshot {
                    bot_id,
                    container_id,
                    container_title,
                    player_slots,
                    container_slots,
                })
            }
            opcode::CHAT_INBOUND => {
                let sender = r.read_string()?;
                let message = r.read_string()?;
                let is_whisper = r.read_bool()?;
                let sender_pos = if r.read_bool()? {
                    Some(Vec3d::read(&mut r)?)
                } else {
                    None
                };
                let dimension = r.read_string()?;
                Ok(Self::ChatInbound {
                    sender,
                    message,
                    is_whisper,
                    sender_pos,
                    dimension,
                })
            }
            opcode::REGISTRY_CATALOG_BATCH => {
                let len = r.read_varint()?.max(0) as usize;
                let mut items = Vec::with_capacity(len);
                for _ in 0..len {
                    items.push((r.read_string()?, r.read_string()?));
                }
                Ok(Self::RegistryCatalogBatch { items })
            }
            opcode::RECIPE_BATCH => {
                let len = r.read_varint()?.max(0) as usize;
                let mut recipes = Vec::with_capacity(len);
                for _ in 0..len {
                    recipes.push(RecipeEntryWire::read(&mut r)?);
                }
                Ok(Self::RecipeBatch { recipes })
            }
            opcode::CAPABILITY_PROBE_REPORT => {
                let dimension = r.read_string()?;
                let pos = BlockPos::read(&mut r)?;
                let block_id = r.read_string()?;
                let len = r.read_varint()?.max(0) as usize;
                let mut faces = Vec::with_capacity(len);
                for _ in 0..len {
                    faces.push(FaceCapabilityWire::read(&mut r)?);
                }
                Ok(Self::CapabilityProbeReport {
                    dimension,
                    pos,
                    block_id,
                    faces,
                })
            }
            opcode::QUEST_BOOK_BATCH => {
                let len = r.read_varint()?.max(0) as usize;
                let mut quests = Vec::with_capacity(len);
                for _ in 0..len {
                    quests.push(QuestEntryWire::read(&mut r)?);
                }
                Ok(Self::QuestBookBatch { quests })
            }
            opcode::ACTION_ACK => Ok(Self::ActionAck {
                action_id: r.read_u64()?,
                success: r.read_bool()?,
                reason: r.read_opt_string()?,
            }),
            opcode::BOT_DEATH_EVENT => Ok(Self::BotDeathEvent {
                bot_id: r.read_string()?,
                dimension: r.read_string()?,
                pos: BlockPos::read(&mut r)?,
                cause: r.read_string()?,
            }),
            opcode::SET_WAYPOINT_PATH => {
                let path_id = r.read_u64()?;
                let dimension = r.read_string()?;
                let len = r.read_varint()?.max(0) as usize;
                let mut nodes = Vec::with_capacity(len);
                for _ in 0..len {
                    nodes.push(WaypointNode::read(&mut r)?);
                }
                Ok(Self::SetWaypointPath {
                    path_id,
                    dimension,
                    nodes,
                })
            }
            opcode::MOTOR_COMMAND => {
                let action_id = r.read_u64()?;
                let kind = MotorKind::from_u8(r.read_u8()?)?;
                let pos = if r.read_bool()? {
                    Some(BlockPos::read(&mut r)?)
                } else {
                    None
                };
                let face = if r.read_bool()? {
                    Some(BlockFace::from_u8(r.read_u8()?)?)
                } else {
                    None
                };
                let block_state = r.read_opt_string()?;
                let entity_id = if r.read_bool()? {
                    Some(r.read_u64()?)
                } else {
                    None
                };
                let hotbar_slot = if r.read_bool()? {
                    Some(r.read_u8()?)
                } else {
                    None
                };
                let look_yaw = r.read_f32()?;
                let look_pitch = r.read_f32()?;
                Ok(Self::MotorCommand {
                    action_id,
                    kind,
                    pos,
                    face,
                    block_state,
                    entity_id,
                    hotbar_slot,
                    look_yaw,
                    look_pitch,
                })
            }
            opcode::CONTAINER_CLICK_BATCH => {
                let action_id = r.read_u64()?;
                let container_id = r.read_i32()?;
                let len = r.read_varint()?.max(0) as usize;
                let mut ops = Vec::with_capacity(len);
                for _ in 0..len {
                    ops.push(ContainerClickOp::read(&mut r)?);
                }
                Ok(Self::ContainerClickBatch {
                    action_id,
                    container_id,
                    ops,
                })
            }
            opcode::SEND_CHAT_OUT => Ok(Self::SendChatOut {
                message: r.read_string()?,
            }),
            opcode::HUD_OVERLAY_UPDATE => {
                let sum_len = r.read_varint()?.max(0) as usize;
                let mut bot_summaries = Vec::with_capacity(sum_len);
                for _ in 0..sum_len {
                    bot_summaries.push((r.read_string()?, Vec3d::read(&mut r)?, r.read_string()?));
                }
                let path_len = r.read_varint()?.max(0) as usize;
                let mut active_path = Vec::with_capacity(path_len);
                for _ in 0..path_len {
                    active_path.push(BlockPos::read(&mut r)?);
                }
                let zone_len = r.read_varint()?.max(0) as usize;
                let mut zones = Vec::with_capacity(zone_len);
                for _ in 0..zone_len {
                    zones.push(HudZoneWire::read(&mut r)?);
                }
                Ok(Self::HudOverlayUpdate {
                    bot_summaries,
                    active_path,
                    zones,
                })
            }
            opcode::UNIVERSAL_COMMAND => Ok(Self::UniversalCommand {
                action_id: r.read_u64()?,
                action_kind: r.read_string()?,
                payload_json: r.read_string()?,
            }),
            opcode::UNIVERSAL_STATE => Ok(Self::UniversalState {
                bot_id: r.read_string()?,
                action_id: r.read_u64()?,
                state_kind: r.read_string()?,
                payload_json: r.read_string()?,
            }),
            opcode::VIDEO_FRAME => Ok(Self::VideoFrame {
                bot_id: r.read_string()?,
                width: r.read_u16()?,
                height: r.read_u16()?,
                mime: r.read_string()?,
                timestamp_ms: r.read_u64()?,
                frame_bytes: r.read_bytes()?,
            }),
            opcode::BLOCK_STATE_MAP => {
                let mc_version = r.read_string()?;
                let range_len = r.read_varint()?.max(0) as usize;
                let mut ranges = Vec::with_capacity(range_len);
                for _ in 0..range_len {
                    ranges.push(BlockStateRangeWire::read(&mut r)?);
                }
                Ok(Self::BlockStateMap { mc_version, ranges })
            }
            other => Err(WireCodecError::UnknownOpcode(other)),
        }
    }

    pub fn decode_frame(frame_bytes: &[u8]) -> WireResult<Self> {
        if frame_bytes.len() < 6 {
            return Err(WireCodecError::UnexpectedEof);
        }
        let declared_len =
            u32::from_be_bytes([frame_bytes[0], frame_bytes[1], frame_bytes[2], frame_bytes[3]])
                as usize;
        if frame_bytes.len() < 4 + declared_len || declared_len < 2 {
            return Err(WireCodecError::UnexpectedEof);
        }
        let opcode_val = u16::from_be_bytes([frame_bytes[4], frame_bytes[5]]);
        Self::decode_payload(opcode_val, &frame_bytes[6..4 + declared_len])
    }
}
