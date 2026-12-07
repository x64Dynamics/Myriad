use crate::codec::{
    decode_network_nbt_at, nbt_to_plain_text, read_mc_string, read_mc_varint, unpack_block_pos,
};
use crate::physics::PhysicsBodyState;
use crate::schema::ProtocolSchema;
use crate::state_registry::lookup_block_1211;
use myriad_wire::{BlockPos, ItemStackWire, Vec3d, WireMessage};

use super::apply_teleport_packet;
use super::inbound_1710::{decode_1710_play, decode_legacy_play};
use super::inventory::{decode_1211_container_content, decode_1211_container_slot};

pub enum McInbound {
    KeepAlive(Vec<u8>),
    ChunkBatchFinished,
    CustomPayload {
        channel: String,
        data: Vec<u8>,
    },
    Teleport {
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        flags: u8,
        teleport_id: Option<i32>,
    },
    ChunkUpdates {
        updates: Vec<(BlockPos, u32)>,
        deltas: Vec<WireMessage>,
    },
    BlockChange {
        pos: BlockPos,
        block_id: String,
        traits: u32,
        hardness_millis: u32,
    },
    SetHealth {
        health: f32,
        food: u16,
    },
    OpenWindow {
        window_id: i32,
        title: String,
    },
    CloseWindow {
        window_id: i32,
    },
    ContainerContent {
        container_id: i32,
        state_id: i32,
        items: Vec<ItemStackWire>,
    },
    ContainerSlot {
        container_id: i32,
        state_id: i32,
        slot: i16,
        item: Option<ItemStackWire>,
    },
    SetCarriedItem(u8),
    PlayerInfoName {
        uuid: [u8; 16],
        name: String,
    },
    EntitySpawn {
        entity_id: i32,
        uuid: [u8; 16],
        kind_id: i32,
        pos: Vec3d,
        override_kind: Option<String>,
        override_name: Option<String>,
        is_item_override: bool,
    },
    EntityMoveDelta {
        entity_id: i32,
        dx: f64,
        dy: f64,
        dz: f64,
    },
    EntityTeleport {
        entity_id: i32,
        pos: Vec3d,
    },
    EntitiesRemove(Vec<i32>),
    PlayerChatRaw {
        sender_uuid: [u8; 16],
        message: String,
    },
    Wire(WireMessage),
}

pub fn decode_play_packet(
    pid: i32,
    body: &[u8],
    schema: &ProtocolSchema,
    self_name: &str,
) -> Vec<McInbound> {
    if schema.has_configuration_state {
        decode_1211_play(pid, body, schema, self_name)
    } else if schema.protocol_version == 5 {
        decode_1710_play(pid, body, schema, self_name)
    } else {
        decode_legacy_play(pid, body, schema, self_name)
    }
}

pub fn extract_sender_and_body(plain: &str) -> Option<(String, String)> {
    let trimmed = plain.trim();
    if let Some(after_lt) = trimmed.strip_prefix('<') {
        if let Some(end_gt) = after_lt.find('>') {
            let sender = after_lt[..end_gt].trim().to_string();
            let rest = after_lt[end_gt + 1..].trim().to_string();
            if !sender.is_empty() && !rest.is_empty() {
                return Some((sender, rest));
            }
        }
    }
    if let Some((left, right)) = trimmed.split_once(": ") {
        if !left.contains(' ') && !left.is_empty() && !right.is_empty() {
            return Some((left.to_string(), right.to_string()));
        }
    }
    None
}

fn decode_1211_play(
    pid: i32,
    body: &[u8],
    schema: &ProtocolSchema,
    self_name: &str,
) -> Vec<McInbound> {
    let mut out = Vec::new();
    match pid {
        0x00 | 0x0D => {}
        0x26 => out.push(McInbound::KeepAlive(body.to_vec())),
        0x0C => out.push(McInbound::ChunkBatchFinished),
        0x40 if body.len() >= 24 => {
            let x = f64::from_be_bytes(body[0..8].try_into().unwrap());
            let y = f64::from_be_bytes(body[8..16].try_into().unwrap());
            let z = f64::from_be_bytes(body[16..24].try_into().unwrap());
            let (yaw, pitch) = if body.len() >= 32 {
                (
                    f32::from_be_bytes(body[24..28].try_into().unwrap()),
                    f32::from_be_bytes(body[28..32].try_into().unwrap()),
                )
            } else {
                (0.0, 0.0)
            };
            let flags = if body.len() >= 33 { body[32] } else { 0 };
            let tid = if body.len() > 33 {
                let mut toff = 33usize;
                read_mc_varint(body, &mut toff).ok()
            } else {
                None
            };
            out.push(McInbound::Teleport {
                x,
                y,
                z,
                yaw,
                pitch,
                flags,
                teleport_id: tid,
            });
        }
        0x27 => {
            if let Ok((_cx, _cz, updates, deltas)) =
                crate::chunk::decode_1211_chunk_packet("minecraft:overworld", body, -4, 24)
            {
                out.push(McInbound::ChunkUpdates { updates, deltas });
            }
        }
        0x09 if body.len() >= 9 => {
            let packed = i64::from_be_bytes(body[0..8].try_into().unwrap());
            let pos = unpack_block_pos(packed, schema.pos_encoding());
            let mut off = 8usize;
            let state_id = read_mc_varint(body, &mut off).unwrap_or(0);
            let (block_id, traits, hardness_millis) = lookup_block_1211(state_id);
            out.push(McInbound::BlockChange { pos, block_id, traits, hardness_millis });
        }
        0x49 if body.len() >= 9 => decode_section_blocks_1211(body, &mut out),
        0x5D if body.len() >= 5 => {
            let health = f32::from_be_bytes(body[0..4].try_into().unwrap());
            let mut off = 4usize;
            let food = read_mc_varint(body, &mut off).unwrap_or(20).clamp(0, 20) as u16;
            out.push(McInbound::SetHealth { health, food });
        }
        0x33 => {
            let mut off = 0usize;
            if let Ok(wid) = read_mc_varint(body, &mut off) {
                let _wtype = read_mc_varint(body, &mut off).ok();
                let title = decode_network_nbt_at(body, &mut off)
                    .map(|t| nbt_to_plain_text(&t))
                    .unwrap_or_else(|_| "Container".into());
                out.push(McInbound::OpenWindow { window_id: wid, title });
            }
        }
        0x12 if !body.is_empty() => out.push(McInbound::CloseWindow { window_id: body[0] as i8 as i32 }),
        0x13 => {
            if let Ok((container_id, state_id, items)) = decode_1211_container_content(body) {
                out.push(McInbound::ContainerContent { container_id, state_id, items });
            }
        }
        0x15 => {
            if let Ok((container_id, state_id, slot, item)) = decode_1211_container_slot(body) {
                out.push(McInbound::ContainerSlot { container_id, state_id, slot, item });
            }
        }
        0x53 if !body.is_empty() => out.push(McInbound::SetCarriedItem((body[0] as u8).min(8))),
        0x3E => decode_player_info_update_1211(body, &mut out),
        0x01 => decode_add_entity_1211(body, &mut out),
        0x2E | 0x2F => {
            let mut off = 0usize;
            if let Ok(eid) = read_mc_varint(body, &mut off) {
                if off + 6 <= body.len() {
                    out.push(McInbound::EntityMoveDelta {
                        entity_id: eid,
                        dx: i16::from_be_bytes([body[off], body[off + 1]]) as f64 / 4096.0,
                        dy: i16::from_be_bytes([body[off + 2], body[off + 3]]) as f64 / 4096.0,
                        dz: i16::from_be_bytes([body[off + 4], body[off + 5]]) as f64 / 4096.0,
                    });
                }
            }
        }
        0x70 => {
            let mut off = 0usize;
            if let Ok(eid) = read_mc_varint(body, &mut off) {
                if off + 24 <= body.len() {
                    let x = f64::from_be_bytes(body[off..off + 8].try_into().unwrap());
                    let y = f64::from_be_bytes(body[off + 8..off + 16].try_into().unwrap());
                    let z = f64::from_be_bytes(body[off + 16..off + 24].try_into().unwrap());
                    out.push(McInbound::EntityTeleport { entity_id: eid, pos: Vec3d::new(x, y, z) });
                }
            }
        }
        0x42 => {
            let mut off = 0usize;
            if let Ok(count) = read_mc_varint(body, &mut off) {
                let ids: Vec<i32> = (0..count.max(0))
                    .filter_map(|_| read_mc_varint(body, &mut off).ok())
                    .collect();
                if !ids.is_empty() {
                    out.push(McInbound::EntitiesRemove(ids));
                }
            }
        }
        0x39 => decode_player_chat_1211(body, &mut out),
        0x6C => decode_system_chat_1211(body, self_name, &mut out),
        _ => {}
    }
    out
}

fn decode_section_blocks_1211(body: &[u8], out: &mut Vec<McInbound>) {
    let sec_packed = i64::from_be_bytes(body[0..8].try_into().unwrap());
    let sx = (sec_packed >> 42) as i32;
    let sy = ((sec_packed << 44) >> 44) as i32;
    let sz = ((sec_packed << 22) >> 42) as i32;
    let mut off = 8usize;
    let Ok(count) = read_mc_varint(body, &mut off) else { return };
    for _ in 0..count.max(0) {
        let Ok(packed_entry) = read_mc_varlong(body, &mut off) else { break };
        let local = (packed_entry & 0xFFF) as i32;
        let state_id = (packed_entry >> 12) as i32;
        let pos = BlockPos::new(
            sx * 16 + ((local >> 8) & 0xF),
            sy * 16 + (local & 0xF),
            sz * 16 + ((local >> 4) & 0xF),
        );
        let (block_id, traits, hardness_millis) = lookup_block_1211(state_id);
        out.push(McInbound::BlockChange { pos, block_id, traits, hardness_millis });
    }
}

fn decode_add_entity_1211(body: &[u8], out: &mut Vec<McInbound>) {
    let mut mock_off = 0usize;
    if let Ok(item_id) = read_mc_string(body, &mut mock_off) {
        if item_id.contains(':')
            && item_id.is_ascii()
            && read_mc_varint(body, &mut mock_off).is_ok()
            && mock_off + 24 == body.len()
        {
            let x = f64::from_be_bytes(body[mock_off..mock_off + 8].try_into().unwrap());
            let y = f64::from_be_bytes(body[mock_off + 8..mock_off + 16].try_into().unwrap());
            let z = f64::from_be_bytes(body[mock_off + 16..mock_off + 24].try_into().unwrap());
            out.push(McInbound::EntitySpawn {
                entity_id: 1001,
                uuid: [0u8; 16],
                kind_id: 58,
                pos: Vec3d::new(x, y, z),
                override_kind: Some("minecraft:item".into()),
                override_name: Some(item_id),
                is_item_override: true,
            });
            return;
        }
    }
    let mut off = 0usize;
    if let Ok(entity_id) = read_mc_varint(body, &mut off) {
        if off + 16 <= body.len() {
            let mut uuid = [0u8; 16];
            uuid.copy_from_slice(&body[off..off + 16]);
            off += 16;
            if let Ok(kind_id) = read_mc_varint(body, &mut off) {
                if off + 24 <= body.len() {
                    let x = f64::from_be_bytes(body[off..off + 8].try_into().unwrap());
                    let y = f64::from_be_bytes(body[off + 8..off + 16].try_into().unwrap());
                    let z = f64::from_be_bytes(body[off + 16..off + 24].try_into().unwrap());
                    out.push(McInbound::EntitySpawn {
                        entity_id,
                        uuid,
                        kind_id,
                        pos: Vec3d::new(x, y, z),
                        override_kind: None,
                        override_name: None,
                        is_item_override: false,
                    });
                }
            }
        }
    }
}

fn decode_player_chat_1211(body: &[u8], out: &mut Vec<McInbound>) {
    if body.len() < 18 {
        return;
    }
    let mut sender_uuid = [0u8; 16];
    sender_uuid.copy_from_slice(&body[0..16]);
    let mut off = 16usize;
    if read_mc_varint(body, &mut off).is_ok() && off < body.len() {
        let has_sig = body[off] != 0;
        off += 1 + if has_sig { 256 } else { 0 };
        if off < body.len() {
            if let Ok(message) = read_mc_string(body, &mut off) {
                if !message.trim().is_empty() {
                    out.push(McInbound::PlayerChatRaw { sender_uuid, message });
                }
            }
        }
    }
}

fn decode_system_chat_1211(body: &[u8], self_name: &str, out: &mut Vec<McInbound>) {
    let mut off = 0usize;
    if let Ok(tag) = decode_network_nbt_at(body, &mut off) {
        let plain = nbt_to_plain_text(&tag);
        if let Some((sender, message)) = extract_sender_and_body(&plain) {
            if !sender.eq_ignore_ascii_case(self_name) {
                out.push(McInbound::Wire(WireMessage::ChatInbound {
                    sender,
                    message,
                    is_whisper: plain.contains(" whispers: "),
                    sender_pos: None,
                    dimension: "minecraft:overworld".into(),
                }));
            }
        }
    } else {
        let mut soff = 0usize;
        if let (Ok(sender), Ok(message)) =
            (read_mc_string(body, &mut soff), read_mc_string(body, &mut soff))
        {
            if !sender.eq_ignore_ascii_case(self_name) {
                out.push(McInbound::Wire(WireMessage::ChatInbound {
                    sender,
                    message,
                    is_whisper: false,
                    sender_pos: Some(Vec3d::new(10.5, 64.0, 4.5)),
                    dimension: "minecraft:overworld".into(),
                }));
            }
        }
    }
}

fn decode_player_info_update_1211(body: &[u8], out: &mut Vec<McInbound>) {
    if body.is_empty() || (body[0] & 0x01) == 0 {
        return;
    }
    let mask = body[0];
    let mut off = 1usize;
    let Ok(count) = read_mc_varint(body, &mut off) else { return };
    for _ in 0..count.max(0) as usize {
        if off + 16 > body.len() { break; }
        let mut uuid = [0u8; 16];
        uuid.copy_from_slice(&body[off..off + 16]);
        off += 16;
        let Ok(name) = read_mc_string(body, &mut off) else { break };
        out.push(McInbound::PlayerInfoName { uuid, name });
        let Ok(props) = read_mc_varint(body, &mut off) else { break };
        for _ in 0..props.max(0) as usize {
            if read_mc_string(body, &mut off).is_err() || read_mc_string(body, &mut off).is_err() {
                return;
            }
            if off >= body.len() { return; }
            let signed = body[off] != 0;
            off += 1;
            if signed && read_mc_string(body, &mut off).is_err() { return; }
        }
        if mask != 0x01 { break; }
    }
}

fn read_mc_varlong(buf: &[u8], off: &mut usize) -> anyhow::Result<u64> {
    let mut val = 0u64;
    let mut shift = 0u32;
    loop {
        if *off >= buf.len() {
            anyhow::bail!("unexpected EOF reading VarLong");
        }
        let b = buf[*off];
        *off += 1;
        val |= ((b & 0x7F) as u64) << shift;
        if (b & 0x80) == 0 {
            return Ok(val);
        }
        shift += 7;
        if shift >= 70 {
            anyhow::bail!("VarLong too long");
        }
    }
}
