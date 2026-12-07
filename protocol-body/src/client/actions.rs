use crate::codec::{pack_block_pos, write_mc_varint, AesCfb8Cipher};
use crate::container::PacketContainerDriver;
use crate::kinematics::SmoothLookController;
use crate::legacy_1710::{encode_1710_dig, encode_1710_place};
use crate::mock_mc_server::write_framed_mc_packet_enc;
use crate::physics::{LocalBlockGrid, MoveInput, PhysicsBodyState};
use crate::schema::ProtocolSchema;
use anyhow::Result;
use myriad_wire::codec::write_async_frame;
use myriad_wire::{block_traits, BlockFace, BlockPos, MotorKind, Vec3d, WireMessage};
use tokio::net::tcp::OwnedWriteHalf;

use super::entities::ClientEntityTracker;
use super::inventory::mc_container0_slot_from_logical;

#[derive(Debug, Clone)]
pub struct PendingDig {
    pub action_id: u64,
    pub pos: BlockPos,
    pub face: BlockFace,
    pub finish_at_tick: u64,
}

#[derive(Default)]
pub struct BotActionState {
    pub state_id: i32,
    pub selected_slot: u8,
    pub pending_dig: Option<PendingDig>,
    pub eating_until_tick: u64,
    pub dead: bool,
    pub tracker: ClientEntityTracker,
}

pub fn best_tool_slot(driver: &PacketContainerDriver, target_traits: u32) -> Option<i16> {
    let want_axe = (target_traits & block_traits::LOG) != 0;
    let want_pick = (target_traits & (block_traits::ORE_FORTUNE | block_traits::SOLID)) != 0 && !want_axe;
    let mut best: Option<(i32, i16)> = None;
    for s in &driver.player_slots {
        if s.slot < 0 || s.slot > 35 || s.count == 0 {
            continue;
        }
        let id = s.item_id.as_str();
        let tier = if id.contains("netherite_") {
            5
        } else if id.contains("diamond_") {
            4
        } else if id.contains("iron_") {
            3
        } else if id.contains("stone_") {
            2
        } else if id.contains("wooden_") || id.contains("golden_") {
            1
        } else {
            0
        };
        if tier == 0 {
            continue;
        }
        let matches = (want_axe && id.contains("_axe"))
            || (want_pick && id.contains("pickaxe"))
            || (!want_axe && !want_pick && id.contains("shovel"));
        let score = if matches { tier * 100 } else { tier } + if s.slot < 9 { 10 } else { 0 };
        if best.map(|(b, _)| score > b).unwrap_or(true) {
            best = Some((score, s.slot));
        }
    }
    best.map(|(_, slot)| slot)
}

pub fn find_item_slot(driver: &PacketContainerDriver, needle: &str) -> Option<i16> {
    let bare = needle.rsplit(':').next().unwrap_or(needle);
    driver
        .player_slots
        .iter()
        .filter(|s| s.slot >= 0 && s.slot <= 35 && s.count > 0)
        .find(|s| s.item_id == needle || s.item_id.ends_with(bare) || s.item_id.contains(bare))
        .map(|s| s.slot)
}

pub fn has_elytra_equipped(driver: &PacketContainerDriver) -> bool {
    driver
        .player_slots
        .iter()
        .any(|s| s.slot == 102 && s.item_id.contains("elytra") && s.count > 0)
}

pub async fn send_equipped_hotbar(
    mc_wr: &mut OwnedWriteHalf,
    schema: &ProtocolSchema,
    comp_thresh: Option<usize>,
    enc_cipher: &mut Option<AesCfb8Cipher>,
    state: &mut BotActionState,
    slot: u8,
) -> Result<()> {
    state.selected_slot = slot.min(8);
    write_framed_mc_packet_enc(
        mc_wr,
        schema.c2s_id("held_item_change"),
        &(state.selected_slot as i16).to_be_bytes(),
        comp_thresh,
        enc_cipher,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn send_container_click_packet(
    mc_wr: &mut OwnedWriteHalf,
    schema: &ProtocolSchema,
    comp_thresh: Option<usize>,
    enc_cipher: &mut Option<AesCfb8Cipher>,
    container_id: i32,
    state_id: i32,
    raw_slot: i16,
    button: u8,
    click_mode: u8,
) -> Result<()> {
    let mut cbody = Vec::with_capacity(20);
    if schema.has_configuration_state {
        cbody.push(container_id as u8);
        write_mc_varint(&mut cbody, state_id);
        cbody.extend_from_slice(&raw_slot.to_be_bytes());
        cbody.push(button);
        write_mc_varint(&mut cbody, click_mode as i32);
        write_mc_varint(&mut cbody, 0);
        write_mc_varint(&mut cbody, 0);
    } else if schema.protocol_version == 5 {
        cbody.push(container_id as u8);
        cbody.extend_from_slice(&raw_slot.to_be_bytes());
        cbody.push(button);
        cbody.extend_from_slice(&1i16.to_be_bytes());
        cbody.push(click_mode);
        cbody.extend_from_slice(&(-1i16).to_be_bytes());
    } else {
        cbody.push(container_id as u8);
        cbody.extend_from_slice(&raw_slot.to_be_bytes());
        cbody.push(button);
        cbody.push(click_mode);
    }
    write_framed_mc_packet_enc(mc_wr, schema.c2s_id("click_window"), &cbody, comp_thresh, enc_cipher).await
}

#[allow(clippy::too_many_arguments)]
pub async fn send_dig_status(
    mc_wr: &mut OwnedWriteHalf,
    schema: &ProtocolSchema,
    comp_thresh: Option<usize>,
    enc_cipher: &mut Option<AesCfb8Cipher>,
    status: u8,
    pos: BlockPos,
    face: BlockFace,
    seq: i32,
) -> Result<()> {
    if !schema.has_configuration_state && schema.protocol_version == 5 {
        let body = encode_1710_dig(status, pos, face);
        return write_framed_mc_packet_enc(mc_wr, schema.c2s_id("player_digging"), &body, comp_thresh, enc_cipher)
            .await;
    }
    let packed = pack_block_pos(pos, schema.pos_encoding());
    let mut body = Vec::new();
    write_mc_varint(&mut body, status as i32);
    body.extend_from_slice(&packed.to_be_bytes());
    body.push(face as u8);
    if schema.has_configuration_state {
        write_mc_varint(&mut body, seq);
    }
    write_framed_mc_packet_enc(mc_wr, schema.c2s_id("player_digging"), &body, comp_thresh, enc_cipher).await
}

pub async fn send_swing_arm(
    mc_wr: &mut OwnedWriteHalf,
    schema: &ProtocolSchema,
    comp_thresh: Option<usize>,
    enc_cipher: &mut Option<AesCfb8Cipher>,
) -> Result<()> {
    if schema.has_configuration_state {
        write_framed_mc_packet_enc(mc_wr, 0x36, &[0], comp_thresh, enc_cipher).await
    } else if schema.protocol_version == 5 {
        write_framed_mc_packet_enc(mc_wr, 0x0A, &[0, 0, 0, 0, 1], comp_thresh, enc_cipher).await
    } else {
        Ok(())
    }
}

pub async fn send_attack_entity(
    mc_wr: &mut OwnedWriteHalf,
    schema: &ProtocolSchema,
    comp_thresh: Option<usize>,
    enc_cipher: &mut Option<AesCfb8Cipher>,
    eid: i32,
) -> Result<()> {
    if schema.has_configuration_state {
        let mut body = Vec::new();
        write_mc_varint(&mut body, eid);
        write_mc_varint(&mut body, 1);
        body.push(0);
        write_framed_mc_packet_enc(mc_wr, schema.c2s_id("use_entity"), &body, comp_thresh, enc_cipher).await?;
    } else if schema.protocol_version == 5 {
        let mut body = Vec::with_capacity(5);
        body.extend_from_slice(&eid.to_be_bytes());
        body.push(1);
        write_framed_mc_packet_enc(mc_wr, schema.c2s_id("use_entity"), &body, comp_thresh, enc_cipher).await?;
    }
    send_swing_arm(mc_wr, schema, comp_thresh, enc_cipher).await
}

pub async fn tick_pending_actions(
    mc_wr: &mut OwnedWriteHalf,
    br_wr: &mut OwnedWriteHalf,
    schema: &ProtocolSchema,
    comp_thresh: Option<usize>,
    enc_cipher: &mut Option<AesCfb8Cipher>,
    state: &mut BotActionState,
    grid: &mut LocalBlockGrid,
    tick_count: u64,
) -> Result<()> {
    if let Some(dig) = state.pending_dig.clone() {
        if tick_count >= dig.finish_at_tick {
            state.pending_dig = None;
            grid.remove_block(dig.pos);
            send_dig_status(
                mc_wr, schema, comp_thresh, enc_cipher, 2, dig.pos, dig.face, (dig.action_id as i32).max(1),
            )
            .await?;
            send_swing_arm(mc_wr, schema, comp_thresh, enc_cipher).await?;
            let ack = WireMessage::ActionAck {
                action_id: dig.action_id,
                success: true,
                reason: None,
            };
            let _ = write_async_frame(br_wr, ack.opcode(), &ack.encode_payload()).await;
        } else if tick_count % 5 == 0 {
            let _ = send_swing_arm(mc_wr, schema, comp_thresh, enc_cipher).await;
        }
    }
    Ok(())
}

pub fn compute_survival_dig_ticks(
    driver: &PacketContainerDriver,
    tool_slot: Option<i16>,
    traits: u32,
    hardness_ms: Option<u32>,
) -> u64 {
    if (traits & block_traits::CROP) != 0 {
        return 1;
    }
    let h_ms = hardness_ms.unwrap_or_else(|| {
        if (traits & block_traits::LOG) != 0 {
            2000
        } else {
            1500
        }
    });
    if h_ms == 0 {
        return 1;
    }
    let tool_id = tool_slot
        .and_then(|sl| driver.player_slots.iter().find(|s| s.slot == sl))
        .map(|s| s.item_id.as_str())
        .unwrap_or("");
    let is_axe = tool_id.contains("_axe");
    let is_pick = tool_id.contains("pickaxe");
    let is_shovel = tool_id.contains("shovel");
    let want_axe = (traits & block_traits::LOG) != 0;
    let want_pick = (traits & (block_traits::ORE_FORTUNE | block_traits::SOLID)) != 0 && !want_axe;
    let matching_tool = (want_axe && is_axe) || (want_pick && is_pick) || (!want_axe && !want_pick && is_shovel);

    let tier_mult = if !matching_tool {
        1.0
    } else if tool_id.contains("golden_") {
        12.0
    } else if tool_id.contains("netherite_") {
        9.0
    } else if tool_id.contains("diamond_") {
        8.0
    } else if tool_id.contains("iron_") {
        6.0
    } else if tool_id.contains("stone_") {
        4.0
    } else if tool_id.contains("wooden_") {
        2.0
    } else {
        1.0
    };

    let requires_pickaxe = (traits & block_traits::ORE_FORTUNE) != 0
        || ((traits & block_traits::SOLID) != 0
            && (traits & block_traits::LOG) == 0
            && (traits & block_traits::CONTAINER) == 0
            && h_ms >= 1400);
    let harvest_factor = if requires_pickaxe && !is_pick { 5.0 } else { 1.5 };
    let secs = (h_ms as f64 / 1000.0) * harvest_factor / tier_mult;
    ((secs * 20.0).ceil() as u64 + 4).clamp(1, 160)
}

#[allow(clippy::too_many_arguments)]
pub async fn handle_motor_command(
    mc_wr: &mut OwnedWriteHalf,
    br_wr: &mut OwnedWriteHalf,
    schema: &ProtocolSchema,
    comp_thresh: Option<usize>,
    enc_cipher: &mut Option<AesCfb8Cipher>,
    state: &mut BotActionState,
    physics: &mut PhysicsBodyState,
    look: &mut SmoothLookController,
    container_drv: &mut PacketContainerDriver,
    grid: &LocalBlockGrid,
    active_waypoints: &mut std::collections::VecDeque<myriad_wire::WaypointNode>,
    manual_move: &mut MoveInput,
    manual_move_until_ms: &mut u64,
    tick_count: u64,
    action_id: u64,
    kind: MotorKind,
    pos: Option<BlockPos>,
    face: Option<BlockFace>,
    block_state: Option<String>,
    entity_id: Option<u64>,
    hotbar_slot: Option<u8>,
    look_yaw: f32,
    look_pitch: f32,
) -> Result<()> {
    match kind {
        MotorKind::Stop => {
            active_waypoints.clear();
            state.pending_dig = None;
            *manual_move = MoveInput::default();
            *manual_move_until_ms = 0;
        }
        MotorKind::SmoothLookAt => {
            let (nyaw, npitch) = look.step_toward(look_yaw, look_pitch);
            physics.yaw = nyaw;
            physics.pitch = npitch;
        }
        MotorKind::EquipHotbar => {
            if let Some(s) = hotbar_slot {
                send_equipped_hotbar(mc_wr, schema, comp_thresh, enc_cipher, state, s).await?;
            }
        }
        MotorKind::DigBlock => {
            if let Some(bpos) = pos {
                if state.pending_dig.as_ref().map(|d| d.pos == bpos).unwrap_or(false) {
                    return Ok(());
                }
                let face_val = face.unwrap_or(BlockFace::Up);
                let traits = grid.blocks.get(&bpos).copied().unwrap_or(block_traits::SOLID);
                let hardness_ms = grid.hardness_at(bpos);
                let (tyaw, tpitch) = SmoothLookController::look_angles_to(
                    Vec3d::new(physics.pos.x, physics.pos.y + 1.62, physics.pos.z),
                    Vec3d::new(bpos.x as f64 + 0.5, bpos.y as f64 + 0.5, bpos.z as f64 + 0.5),
                );
                let (nyaw, npitch) = look.step_toward(tyaw, tpitch);
                physics.yaw = nyaw;
                physics.pitch = npitch;

                let chosen_tool = best_tool_slot(container_drv, traits);
                if let Some(tool_slot) = chosen_tool {
                    equip_or_swap(mc_wr, schema, comp_thresh, enc_cipher, state, tool_slot).await;
                }
                send_dig_status(mc_wr, schema, comp_thresh, enc_cipher, 0, bpos, face_val, (action_id as i32).max(1)).await?;
                let _ = send_swing_arm(mc_wr, schema, comp_thresh, enc_cipher).await;
                let break_ticks = compute_survival_dig_ticks(container_drv, chosen_tool, traits, hardness_ms);
                state.pending_dig = Some(PendingDig {
                    action_id,
                    pos: bpos,
                    face: face_val,
                    finish_at_tick: tick_count + break_ticks,
                });
            }
        }
        MotorKind::PlaceBlockState | MotorKind::InteractBlockFace => {
            if let Some(bpos) = pos {
                if kind == MotorKind::PlaceBlockState {
                    if let Some(ref desired) = block_state {
                        if let Some(slot) = find_item_slot(container_drv, desired) {
                            equip_or_swap(mc_wr, schema, comp_thresh, enc_cipher, state, slot).await;
                        }
                    }
                }
                let face_val = face.unwrap_or(BlockFace::Up);
                let (tyaw, tpitch) = SmoothLookController::look_angles_to(
                    Vec3d::new(physics.pos.x, physics.pos.y + 1.62, physics.pos.z),
                    Vec3d::new(bpos.x as f64 + 0.5, bpos.y as f64 + 0.5, bpos.z as f64 + 0.5),
                );
                let (nyaw, npitch) = look.step_toward(tyaw, tpitch);
                physics.yaw = nyaw;
                physics.pitch = npitch;

                if !schema.has_configuration_state && schema.protocol_version == 5 {
                    let body = encode_1710_place(bpos, face_val);
                    let _ = write_framed_mc_packet_enc(mc_wr, schema.c2s_id("use_item_on"), &body, comp_thresh, enc_cipher).await;
                } else {
                    let packed = pack_block_pos(bpos, schema.pos_encoding());
                    let mut body = Vec::new();
                    write_mc_varint(&mut body, 0);
                    body.extend_from_slice(&packed.to_be_bytes());
                    write_mc_varint(&mut body, face_val as i32);
                    body.extend_from_slice(&0.5f32.to_be_bytes());
                    body.extend_from_slice(&0.5f32.to_be_bytes());
                    body.extend_from_slice(&0.5f32.to_be_bytes());
                    body.push(0);
                    if schema.has_configuration_state {
                        write_mc_varint(&mut body, (action_id as i32).max(1));
                    }
                    let _ = write_framed_mc_packet_enc(mc_wr, schema.c2s_id("use_item_on"), &body, comp_thresh, enc_cipher).await;
                }
                let _ = send_swing_arm(mc_wr, schema, comp_thresh, enc_cipher).await;
                let ack = WireMessage::ActionAck { action_id, success: true, reason: None };
                let _ = write_async_frame(br_wr, ack.opcode(), &ack.encode_payload()).await;
            }
        }
        MotorKind::AttackEntity => {
            if let Some(eid) = entity_id {
                send_attack_entity(mc_wr, schema, comp_thresh, enc_cipher, eid as i32).await?;
                let ack = WireMessage::ActionAck { action_id, success: true, reason: None };
                let _ = write_async_frame(br_wr, ack.opcode(), &ack.encode_payload()).await;
            }
        }
        MotorKind::DropStack => {
            if schema.has_configuration_state {
                let mut body = Vec::new();
                write_mc_varint(&mut body, 3);
                body.extend_from_slice(&0i64.to_be_bytes());
                body.push(0);
                write_mc_varint(&mut body, 0);
                let _ = write_framed_mc_packet_enc(mc_wr, schema.c2s_id("player_digging"), &body, comp_thresh, enc_cipher).await;
            }
        }
        MotorKind::UseHeldItem => {
            if schema.has_configuration_state {
                let mut body = Vec::new();
                write_mc_varint(&mut body, 0);
                write_mc_varint(&mut body, (action_id as i32).max(1));
                body.extend_from_slice(&physics.yaw.to_be_bytes());
                body.extend_from_slice(&physics.pitch.to_be_bytes());
                let _ = write_framed_mc_packet_enc(mc_wr, 0x39, &body, comp_thresh, enc_cipher).await;
            }
        }
    }
    Ok(())
}

async fn equip_or_swap(
    mc_wr: &mut OwnedWriteHalf,
    schema: &ProtocolSchema,
    comp_thresh: Option<usize>,
    enc_cipher: &mut Option<AesCfb8Cipher>,
    state: &mut BotActionState,
    slot: i16,
) {
    if slot < 9 {
        let _ = send_equipped_hotbar(mc_wr, schema, comp_thresh, enc_cipher, state, slot as u8).await;
    } else {
        let raw_mc = mc_container0_slot_from_logical(slot);
        let _ = send_container_click_packet(
            mc_wr, schema, comp_thresh, enc_cipher, 0, state.state_id, raw_mc, state.selected_slot, 2,
        )
        .await;
    }
}
