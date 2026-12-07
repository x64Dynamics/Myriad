use crate::codec::{write_mc_varint, AesCfb8Cipher};
use crate::container::PacketContainerDriver;
use crate::legacy_1710::{encode_custom_payload_1710, handle_fml_hs_packet};
use crate::mock_mc_server::write_framed_mc_packet_enc;
use crate::physics::{LocalBlockGrid, PhysicsBodyState};
use crate::schema::ProtocolSchema;
use myriad_wire::codec::write_async_frame;
use myriad_wire::{block_traits, BlockPos, PaletteEntry, WireMessage};
use tokio::net::tcp::OwnedWriteHalf;

use super::actions::BotActionState;
use super::inbound::McInbound;
use super::inventory::upsert_slot_vec;

#[allow(clippy::too_many_arguments)]
pub async fn process_inbound_event(
    mc_evt: McInbound,
    schema: &ProtocolSchema,
    bot_id: &str,
    bot_name: &str,
    comp_thresh: Option<usize>,
    enc_cipher: &mut Option<AesCfb8Cipher>,
    mc_wr: &mut OwnedWriteHalf,
    br_wr: &mut OwnedWriteHalf,
    physics: &mut PhysicsBodyState,
    grid: &mut LocalBlockGrid,
    using_real_chunks: &mut bool,
    container_drv: &mut PacketContainerDriver,
    act_state: &mut BotActionState,
) {
    match mc_evt {
        McInbound::KeepAlive(body) => {
            let _ = write_framed_mc_packet_enc(
                mc_wr,
                schema.c2s_id("keep_alive"),
                &body,
                comp_thresh,
                enc_cipher,
            )
            .await;
        }
        McInbound::ChunkBatchFinished => {
            let _ = write_framed_mc_packet_enc(
                mc_wr,
                0x08,
                &20.0f32.to_be_bytes(),
                comp_thresh,
                enc_cipher,
            )
            .await;
        }
        McInbound::CustomPayload { channel, data } => {
            if channel == "FML|HS" && !schema.has_configuration_state && schema.protocol_version == 5 {
                for (rch, rdata) in handle_fml_hs_packet(&data) {
                    let pkt = encode_custom_payload_1710(&rch, &rdata);
                    let _ = write_framed_mc_packet_enc(mc_wr, 0x17, &pkt, comp_thresh, enc_cipher).await;
                }
            }
        }
        McInbound::Teleport { x, y, z, yaw, pitch, flags, teleport_id } => {
            if (flags & 0x01) != 0 { physics.pos.x += x; } else { physics.pos.x = x; }
            if (flags & 0x02) != 0 { physics.pos.y += y; } else { physics.pos.y = y; }
            if (flags & 0x04) != 0 { physics.pos.z += z; } else { physics.pos.z = z; }
            if (flags & 0x08) != 0 { physics.yaw += yaw; } else { physics.yaw = yaw; }
            if (flags & 0x10) != 0 { physics.pitch += pitch; } else { physics.pitch = pitch; }
            physics.vel = myriad_wire::Vec3d::new(0.0, 0.0, 0.0);
            if schema.has_configuration_state {
                if let Some(tid) = teleport_id {
                    let mut ab = Vec::new();
                    write_mc_varint(&mut ab, tid);
                    let _ = write_framed_mc_packet_enc(mc_wr, 0x00, &ab, comp_thresh, enc_cipher).await;
                }
            }
            let pbody = super::encode_client_pos_look(schema, physics);
            let _ = write_framed_mc_packet_enc(
                mc_wr,
                schema.c2s_id("player_position_look"),
                &pbody,
                comp_thresh,
                enc_cipher,
            )
            .await;
        }
        McInbound::ChunkUpdates { updates, deltas } => {
            if !*using_real_chunks {
                grid.blocks.clear();
                grid.hardness.clear();
                *using_real_chunks = true;
            }
            apply_chunk_grid_updates(grid, &updates, &deltas);
            let bot_cx = (physics.pos.x.floor() as i32).div_euclid(16);
            let bot_cz = (physics.pos.z.floor() as i32).div_euclid(16);
            for d in deltas {
                if let WireMessage::ChunkSectionDelta { cx, cz, .. } = &d {
                    if (cx - bot_cx).abs() <= 5 && (cz - bot_cz).abs() <= 5 {
                        let _ = write_async_frame(br_wr, d.opcode(), &d.encode_payload()).await;
                    }
                }
            }
        }
        McInbound::BlockChange { pos, block_id, traits, hardness_millis } => {
            grid.set_block(pos, traits, hardness_millis);
            let upd = WireMessage::BlockUpdate {
                dimension: "minecraft:overworld".into(),
                pos,
                block_id,
                traits,
                hardness_millis,
            };
            let _ = write_async_frame(br_wr, upd.opcode(), &upd.encode_payload()).await;
        }
        McInbound::SetHealth { health, food } => {
            physics.health = health;
            physics.food = food;
            if health <= 0.0 && !act_state.dead {
                act_state.dead = true;
                let death = WireMessage::BotDeathEvent {
                    bot_id: bot_id.to_string(),
                    dimension: "minecraft:overworld".into(),
                    pos: physics.pos.to_block_pos(),
                    cause: "health_depleted".into(),
                };
                let _ = write_async_frame(br_wr, death.opcode(), &death.encode_payload()).await;
                if schema.has_configuration_state {
                    let mut r = Vec::new();
                    write_mc_varint(&mut r, 0);
                    let _ = write_framed_mc_packet_enc(mc_wr, 0x09, &r, comp_thresh, enc_cipher).await;
                } else if schema.protocol_version == 5 {
                    let _ = write_framed_mc_packet_enc(mc_wr, 0x16, &[0], comp_thresh, enc_cipher).await;
                }
            } else if health > 0.0 {
                act_state.dead = false;
            }
        }
        McInbound::OpenWindow { window_id, title } => {
            container_drv.open_container_id = window_id;
            container_drv.open_title = Some(title);
        }
        McInbound::CloseWindow { window_id } => {
            if container_drv.open_container_id == window_id {
                container_drv.open_container_id = 0;
                container_drv.open_title = None;
                container_drv.container_slots.clear();
            }
        }
        McInbound::ContainerContent { container_id, state_id, items } => {
            act_state.state_id = state_id;
            if container_id == 0 {
                container_drv.player_slots = items;
            } else {
                container_drv.open_container_id = container_id;
                container_drv.container_slots = items;
            }
            let snap = WireMessage::InventorySnapshot {
                bot_id: bot_id.to_string(),
                container_id,
                container_title: container_drv.open_title.clone(),
                player_slots: container_drv.player_slots.clone(),
                container_slots: container_drv.container_slots.clone(),
            };
            let _ = write_async_frame(br_wr, snap.opcode(), &snap.encode_payload()).await;
        }
        McInbound::ContainerSlot { container_id, state_id, slot, item } => {
            act_state.state_id = state_id;
            if container_id == 0 {
                upsert_slot_vec(&mut container_drv.player_slots, slot, item);
            } else {
                upsert_slot_vec(&mut container_drv.container_slots, slot, item);
            }
            let snap = WireMessage::InventorySnapshot {
                bot_id: bot_id.to_string(),
                container_id,
                container_title: container_drv.open_title.clone(),
                player_slots: container_drv.player_slots.clone(),
                container_slots: container_drv.container_slots.clone(),
            };
            let _ = write_async_frame(br_wr, snap.opcode(), &snap.encode_payload()).await;
        }
        McInbound::SetCarriedItem(slot) => act_state.selected_slot = slot,
        McInbound::PlayerInfoName { uuid, name } => act_state.tracker.record_player_name(uuid, name),
        evt @ McInbound::EntitySpawn { .. } => act_state.tracker.on_spawn(evt, &schema.version),
        McInbound::EntityMoveDelta { entity_id, dx, dy, dz } => act_state.tracker.on_move_delta(entity_id, dx, dy, dz),
        McInbound::EntityTeleport { entity_id, pos } => act_state.tracker.on_teleport(entity_id, pos),
        McInbound::EntitiesRemove(ids) => act_state.tracker.on_remove(&ids),
        McInbound::PlayerChatRaw { sender_uuid, message } => {
            let sender = act_state
                .tracker
                .player_names
                .get(&sender_uuid)
                .cloned()
                .unwrap_or_else(|| "Player".to_string());
            if !sender.eq_ignore_ascii_case(bot_name) {
                let sender_pos = act_state
                    .tracker
                    .entities
                    .values()
                    .find(|e| e.is_player && e.name.eq_ignore_ascii_case(&sender))
                    .map(|e| e.pos);
                let chat = WireMessage::ChatInbound {
                    sender,
                    message,
                    is_whisper: false,
                    sender_pos,
                    dimension: "minecraft:overworld".into(),
                };
                let _ = write_async_frame(br_wr, chat.opcode(), &chat.encode_payload()).await;
            }
        }
        McInbound::Wire(mut mc_msg) => {
            if let WireMessage::ChatInbound { ref sender, ref mut sender_pos, .. } = mc_msg {
                if sender_pos.is_none() {
                    *sender_pos = act_state
                        .tracker
                        .entities
                        .values()
                        .find(|e| e.is_player && e.name.eq_ignore_ascii_case(sender))
                        .map(|e| e.pos);
                }
            }
            let _ = write_async_frame(br_wr, mc_msg.opcode(), &mc_msg.encode_payload()).await;
        }
    }
}

fn apply_chunk_grid_updates(
    grid: &mut LocalBlockGrid,
    updates: &[(BlockPos, u32)],
    deltas: &[WireMessage],
) {
    if deltas.is_empty() {
        for &(pos, traits) in updates {
            if (traits & block_traits::AIR) != 0 {
                if !grid.blocks.is_empty() {
                    grid.remove_block(pos);
                }
            } else {
                grid.set_traits(pos, traits);
            }
        }
        return;
    }
    for d in deltas {
        if let WireMessage::ChunkSectionDelta { cx, cy, cz, palette, indices, .. } = d {
            let check_air = !grid.blocks.is_empty();
            for (i, &pidx) in indices.iter().enumerate() {
                if let Some(entry) = palette.get(pidx as usize) {
                    if (entry.traits & block_traits::AIR) != 0 {
                        if check_air {
                            let ly = ((i >> 8) & 0xF) as i32;
                            let lz = ((i >> 4) & 0xF) as i32;
                            let lx = (i & 0xF) as i32;
                            let pos = BlockPos::new(cx * 16 + lx, cy * 16 + ly, cz * 16 + lz);
                            grid.remove_block(pos);
                        }
                    } else {
                        let ly = ((i >> 8) & 0xF) as i32;
                        let lz = ((i >> 4) & 0xF) as i32;
                        let lx = (i & 0xF) as i32;
                        let pos = BlockPos::new(cx * 16 + lx, cy * 16 + ly, cz * 16 + lz);
                        grid.set_block(pos, entry.traits, entry.hardness_millis);
                    }
                }
            }
        }
    }
}

pub fn build_flat_chunk_delta(dim: &str, cx: i32, cy: i32, cz: i32) -> WireMessage {
    let mut indices = vec![0u16; 4096];
    for lz in 0..16usize {
        for lx in 0..16usize {
            indices[(15 << 8) | (lz << 4) | lx] = 1;
        }
    }
    WireMessage::ChunkSectionDelta {
        dimension: dim.into(),
        cx,
        cy,
        cz,
        palette: vec![
            PaletteEntry {
                block_id: "minecraft:air".into(),
                traits: block_traits::AIR | block_traits::PASSABLE,
                hardness_millis: 0,
            },
            PaletteEntry {
                block_id: "minecraft:stone".into(),
                traits: block_traits::SOLID,
                hardness_millis: 1500,
            },
        ],
        indices,
    }
}
