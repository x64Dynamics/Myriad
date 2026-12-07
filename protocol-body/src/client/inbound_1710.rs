use crate::codec::{json_chat_to_plain_text, read_mc_string, read_mc_varint, unpack_block_pos};
use crate::legacy_1710::{
    decode_1710_chunk_packet, decode_1710_map_chunk_bulk, lookup_block_1710_owned,
};
use crate::physics::PhysicsBodyState;
use crate::schema::ProtocolSchema;
use crate::state_registry::lookup_block_versioned;
use myriad_wire::{BlockPos, Vec3d, WireMessage};

use super::apply_teleport_packet;
use super::inbound::{extract_sender_and_body, McInbound};
use super::inventory::{decode_1710_container_content, decode_1710_container_slot};

pub fn decode_1710_play(
    pid: i32,
    body: &[u8],
    schema: &ProtocolSchema,
    self_name: &str,
) -> Vec<McInbound> {
    let mut out = Vec::new();
    match pid {
        0x00 => out.push(McInbound::KeepAlive(body.to_vec())),
        0x08 if body.len() >= 24 => {
            let mut p = PhysicsBodyState::default();
            apply_teleport_packet(&mut p, schema, body);
            out.push(McInbound::Teleport {
                x: p.pos.x,
                y: p.pos.y,
                z: p.pos.z,
                yaw: p.yaw,
                pitch: p.pitch,
                flags: 0,
                teleport_id: None,
            });
        }
        0x06 if body.len() >= 10 => {
            let health = f32::from_be_bytes(body[0..4].try_into().unwrap());
            let food = i16::from_be_bytes(body[4..6].try_into().unwrap()).clamp(0, 20) as u16;
            out.push(McInbound::SetHealth { health, food });
        }
        0x02 => {
            let mut off = 0usize;
            if let Ok(first) = read_mc_string(body, &mut off) {
                if let Ok(second) = read_mc_string(body, &mut off) {
                    if !first.eq_ignore_ascii_case(self_name) {
                        out.push(McInbound::Wire(WireMessage::ChatInbound {
                            sender: first,
                            message: second,
                            is_whisper: false,
                            sender_pos: Some(Vec3d::new(10.5, 64.0, 4.5)),
                            dimension: "minecraft:overworld".into(),
                        }));
                    }
                    return out;
                }
                let plain = json_chat_to_plain_text(&first);
                if let Some((sender, msg)) = extract_sender_and_body(&plain) {
                    if !sender.eq_ignore_ascii_case(self_name) {
                        out.push(McInbound::Wire(WireMessage::ChatInbound {
                            sender,
                            message: msg,
                            is_whisper: plain.contains(" whispers"),
                            sender_pos: None,
                            dimension: "minecraft:overworld".into(),
                        }));
                    }
                }
            }
        }
        0x21 => {
            if let Ok((_cx, _cz, updates, deltas)) =
                decode_1710_chunk_packet("minecraft:overworld", body, true)
            {
                out.push(McInbound::ChunkUpdates { updates, deltas });
            }
        }
        0x26 => {
            if let Ok((updates, deltas)) = decode_1710_map_chunk_bulk("minecraft:overworld", body) {
                out.push(McInbound::ChunkUpdates { updates, deltas });
            }
        }
        0x23 if body.len() >= 11 => {
            let bx = i32::from_be_bytes(body[0..4].try_into().unwrap());
            let by = body[4] as i32;
            let bz = i32::from_be_bytes(body[5..9].try_into().unwrap());
            let mut off = 9usize;
            let block_num = read_mc_varint(body, &mut off).unwrap_or(0);
            let meta = *body.get(off).unwrap_or(&0);
            let (block_id, traits, hardness_millis) = lookup_block_1710_owned(block_num, meta);
            out.push(McInbound::BlockChange {
                pos: BlockPos::new(bx, by, bz),
                block_id,
                traits,
                hardness_millis,
            });
        }
        0x2D if body.len() >= 3 => {
            let window_id = body[0] as i8 as i32;
            let mut off = 2usize;
            let title = read_mc_string(body, &mut off).unwrap_or_else(|_| "Container".into());
            out.push(McInbound::OpenWindow { window_id, title });
        }
        0x2E if !body.is_empty() => {
            out.push(McInbound::CloseWindow {
                window_id: body[0] as i8 as i32,
            });
        }
        0x2F => {
            if let Ok((container_id, slot, item)) = decode_1710_container_slot(body) {
                out.push(McInbound::ContainerSlot {
                    container_id,
                    state_id: 0,
                    slot,
                    item,
                });
            }
        }
        0x30 => {
            if let Ok((container_id, items)) = decode_1710_container_content(body) {
                out.push(McInbound::ContainerContent {
                    container_id,
                    state_id: 0,
                    items,
                });
            }
        }
        0x0C => {
            let mut off = 0usize;
            if let Ok(eid) = read_mc_varint(body, &mut off) {
                if let (Ok(_uuid_s), Ok(name)) =
                    (read_mc_string(body, &mut off), read_mc_string(body, &mut off))
                {
                    let _props = read_mc_varint(body, &mut off);
                    if off + 12 <= body.len() {
                        let x = i32::from_be_bytes(body[off..off + 4].try_into().unwrap()) as f64 / 32.0;
                        let y = i32::from_be_bytes(body[off + 4..off + 8].try_into().unwrap()) as f64 / 32.0;
                        let z = i32::from_be_bytes(body[off + 8..off + 12].try_into().unwrap()) as f64 / 32.0;
                        out.push(McInbound::EntitySpawn {
                            entity_id: eid,
                            uuid: [0u8; 16],
                            kind_id: -100,
                            pos: Vec3d::new(x, y, z),
                            override_kind: Some("minecraft:player".into()),
                            override_name: Some(name),
                            is_item_override: false,
                        });
                    }
                }
            }
        }
        0x0E => {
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
                        kind_id: 2,
                        pos: Vec3d::new(x, y, z),
                        override_kind: Some("minecraft:item".into()),
                        override_name: Some(item_id),
                        is_item_override: true,
                    });
                }
            }
        }
        0x18 if body.len() >= 16 => {
            let eid = i32::from_be_bytes(body[0..4].try_into().unwrap());
            let x = i32::from_be_bytes(body[4..8].try_into().unwrap()) as f64 / 32.0;
            let y = i32::from_be_bytes(body[8..12].try_into().unwrap()) as f64 / 32.0;
            let z = i32::from_be_bytes(body[12..16].try_into().unwrap()) as f64 / 32.0;
            out.push(McInbound::EntityTeleport {
                entity_id: eid,
                pos: Vec3d::new(x, y, z),
            });
        }
        0x13 if !body.is_empty() => {
            let n = body[0] as usize;
            let mut ids = Vec::with_capacity(n);
            for i in 0..n {
                let s = 1 + i * 4;
                if s + 4 <= body.len() {
                    ids.push(i32::from_be_bytes(body[s..s + 4].try_into().unwrap()));
                }
            }
            if !ids.is_empty() {
                out.push(McInbound::EntitiesRemove(ids));
            }
        }
        0x3F => {
            let mut off = 0usize;
            if let Ok(channel) = read_mc_string(body, &mut off) {
                if off + 2 <= body.len() {
                    let plen = i16::from_be_bytes([body[off], body[off + 1]]).max(0) as usize;
                    off += 2;
                    let data = body.get(off..off + plen).unwrap_or(&[]).to_vec();
                    out.push(McInbound::CustomPayload { channel, data });
                }
            }
        }
        _ => {}
    }
    out
}

pub fn decode_legacy_play(
    pid: i32,
    body: &[u8],
    schema: &ProtocolSchema,
    self_name: &str,
) -> Vec<McInbound> {
    let mut out = Vec::new();
    if pid == schema.s2c_id("keep_alive") {
        out.push(McInbound::KeepAlive(body.to_vec()));
    } else if pid == schema.s2c_id("player_position_look") && body.len() >= 24 {
        let mut p = PhysicsBodyState::default();
        apply_teleport_packet(&mut p, schema, body);
        out.push(McInbound::Teleport {
            x: p.pos.x,
            y: p.pos.y,
            z: p.pos.z,
            yaw: p.yaw,
            pitch: p.pitch,
            flags: 0,
            teleport_id: None,
        });
    } else if pid == schema.s2c_id("chat_message") {
        let mut off = 0usize;
        if let (Ok(sender), Ok(message)) =
            (read_mc_string(body, &mut off), read_mc_string(body, &mut off))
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
    } else if pid == schema.s2c_id("block_change") && body.len() >= 9 {
        let packed = i64::from_be_bytes(body[0..8].try_into().unwrap());
        let pos = unpack_block_pos(packed, schema.pos_encoding());
        let mut off = 8usize;
        let state_id = read_mc_varint(body, &mut off).unwrap_or(0);
        let (block_id, traits, hardness_millis) = lookup_block_versioned(&schema.version, state_id);
        out.push(McInbound::BlockChange {
            pos,
            block_id,
            traits,
            hardness_millis,
        });
    }
    out
}
