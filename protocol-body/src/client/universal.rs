use crate::codec::{write_mc_varint, AesCfb8Cipher};
use crate::container::PacketContainerDriver;
use crate::kinematics::SmoothLookController;
use crate::mock_mc_server::write_framed_mc_packet_enc;
use crate::physics::PhysicsBodyState;
use crate::schema::ProtocolSchema;
use anyhow::Result;
use myriad_wire::codec::write_async_frame;
use myriad_wire::{Vec3d, WireMessage};
use serde_json::json;
use tokio::net::tcp::OwnedWriteHalf;

use super::actions::{
    find_item_slot, has_elytra_equipped, send_attack_entity, send_container_click_packet,
    send_equipped_hotbar, BotActionState,
};
use super::inventory::mc_container0_slot_from_logical;
use super::send_mc_chat_or_cmd;

#[allow(clippy::too_many_arguments)]
pub async fn handle_universal_command(
    mc_wr: &mut OwnedWriteHalf,
    br_wr: &mut OwnedWriteHalf,
    schema: &ProtocolSchema,
    comp_thresh: Option<usize>,
    enc_cipher: &mut Option<AesCfb8Cipher>,
    state: &mut BotActionState,
    physics: &mut PhysicsBodyState,
    look: &mut SmoothLookController,
    container_drv: &mut PacketContainerDriver,
    bot_id: &str,
    using_real_chunks: bool,
    proto_settings: &mut serde_json::Value,
    action_id: u64,
    action_kind: &str,
    payload_json: &str,
) -> Result<bool> {
    let val: serde_json::Value = serde_json::from_str(payload_json).unwrap_or_default();
    let mut should_disconnect = false;
    let (state_kind, resp_val) = match action_kind {
        "bot.look_at" => {
            let tx = val.get("x").and_then(|v| v.as_f64()).unwrap_or(physics.pos.x);
            let ty = val.get("y").and_then(|v| v.as_f64()).unwrap_or(physics.pos.y + 1.62);
            let tz = val.get("z").and_then(|v| v.as_f64()).unwrap_or(physics.pos.z);
            let (tyaw, tpitch) = SmoothLookController::look_angles_to(
                Vec3d::new(physics.pos.x, physics.pos.y + 1.62, physics.pos.z),
                Vec3d::new(tx, ty, tz),
            );
            let (nyaw, npitch) = look.step_toward(tyaw, tpitch);
            physics.yaw = nyaw;
            physics.pitch = npitch;
            ("action_result", json!({"ok": true, "yaw": physics.yaw, "pitch": physics.pitch}))
        }
        "bot.drop" | "bot.drop_to_player" => {
            let item_filter = val
                .get("itemId")
                .or_else(|| val.get("item"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let slot_opt = if item_filter.is_empty() {
                container_drv.player_slots.iter().find(|s| s.slot < 9 && s.count > 0).map(|s| s.slot)
            } else {
                find_item_slot(container_drv, item_filter)
            };
            if let Some(slot) = slot_opt {
                if slot < 9 {
                    let _ = send_equipped_hotbar(mc_wr, schema, comp_thresh, enc_cipher, state, slot as u8).await;
                    let mut body = Vec::new();
                    write_mc_varint(&mut body, 3);
                    body.extend_from_slice(&0i64.to_be_bytes());
                    body.push(0);
                    write_mc_varint(&mut body, 0);
                    let _ = write_framed_mc_packet_enc(
                        mc_wr,
                        schema.c2s_id("player_digging"),
                        &body,
                        comp_thresh,
                        enc_cipher,
                    )
                    .await;
                } else {
                    let raw = mc_container0_slot_from_logical(slot);
                    let _ = send_container_click_packet(
                        mc_wr,
                        schema,
                        comp_thresh,
                        enc_cipher,
                        0,
                        state.state_id,
                        raw,
                        1,
                        4,
                    )
                    .await;
                }
                ("action_result", json!({"ok": true, "droppedSlot": slot}))
            } else {
                ("action_result", json!({"ok": false, "reason": "no_matching_item"}))
            }
        }
        "bot.eat" => {
            if let Some(slot) = container_drv
                .player_slots
                .iter()
                .find(|s| s.category == "food" && s.slot >= 0 && s.slot <= 8)
                .map(|s| s.slot)
            {
                let _ = send_equipped_hotbar(mc_wr, schema, comp_thresh, enc_cipher, state, slot as u8).await;
                if schema.has_configuration_state {
                    let mut body = Vec::new();
                    write_mc_varint(&mut body, 0);
                    write_mc_varint(&mut body, 1);
                    body.extend_from_slice(&physics.yaw.to_be_bytes());
                    body.extend_from_slice(&physics.pitch.to_be_bytes());
                    let _ = write_framed_mc_packet_enc(mc_wr, 0x39, &body, comp_thresh, enc_cipher).await;
                }
                ("action_result", json!({"ok": true, "slot": slot}))
            } else {
                ("action_result", json!({"ok": false, "reason": "no_food_in_hotbar"}))
            }
        }
        "bot.attack_nearest_hostile" => {
            let max_r = val.get("maxRange").and_then(|v| v.as_f64()).unwrap_or(5.0);
            let target = state
                .tracker
                .entities
                .values()
                .filter(|e| e.hostile && e.pos.distance(physics.pos) <= max_r)
                .min_by(|a, b| {
                    a.pos
                        .distance(physics.pos)
                        .partial_cmp(&b.pos.distance(physics.pos))
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .cloned();
            if let Some(t) = target {
                let (tyaw, tpitch) = SmoothLookController::look_angles_to(
                    Vec3d::new(physics.pos.x, physics.pos.y + 1.62, physics.pos.z),
                    Vec3d::new(t.pos.x, t.pos.y + 1.0, t.pos.z),
                );
                let (nyaw, npitch) = look.step_toward(tyaw, tpitch);
                physics.yaw = nyaw;
                physics.pitch = npitch;
                let _ = send_attack_entity(mc_wr, schema, comp_thresh, enc_cipher, t.entity_id as i32).await;
                ("action_result", json!({"ok": true, "entityId": t.entity_id, "name": t.name}))
            } else {
                ("action_result", json!({"ok": false, "reason": "no_hostile_in_range"}))
            }
        }
        "bot.craft" => {
            let cid = container_drv.open_container_id;
            let _ = send_container_click_packet(
                mc_wr,
                schema,
                comp_thresh,
                enc_cipher,
                cid,
                state.state_id,
                0,
                0,
                1,
            )
            .await;
            ("action_result", json!({"ok": true, "containerId": cid}))
        }
        "bot.elytra_start" => {
            if has_elytra_equipped(container_drv) && schema.has_configuration_state {
                let mut body = Vec::new();
                write_mc_varint(&mut body, 0);
                write_mc_varint(&mut body, 8);
                write_mc_varint(&mut body, 0);
                let _ = write_framed_mc_packet_enc(mc_wr, 0x25, &body, comp_thresh, enc_cipher).await;
                ("action_result", json!({"ok": true, "gliding": true}))
            } else {
                ("action_result", json!({"ok": false, "reason": "no_elytra_equipped"}))
            }
        }
        "input.command" | "input.chat" => {
            let msg = val.get("text").or_else(|| val.get("command")).and_then(|v| v.as_str()).unwrap_or("");
            let is_cmd = action_kind == "input.command" || msg.starts_with('/');
            send_mc_chat_or_cmd(mc_wr, schema, msg, is_cmd, comp_thresh, enc_cipher).await?;
            ("action_result", json!({"ok": true, "sent": msg}))
        }
        "settings.get" => ("settings", proto_settings.clone()),
        "settings.set" => {
            if let (Some(dst), Some(src)) = (proto_settings.as_object_mut(), val.as_object()) {
                for (k, v) in src {
                    dst.insert(k.clone(), v.clone());
                }
            }
            ("settings", proto_settings.clone())
        }
        "gui.inspect" => (
            "gui",
            json!({
                "open": container_drv.open_container_id != 0,
                "screen_open": container_drv.open_container_id != 0,
                "screen_class": if container_drv.open_container_id != 0 { "ProtocolContainer" } else { "ProtocolHeadless" },
                "title": container_drv.open_title.clone().unwrap_or_else(|| "Protocol Client".into()),
                "containerId": container_drv.open_container_id,
                "slots": container_drv.container_slots,
            }),
        ),
        "session.state" => (
            "session",
            json!({
                "inWorld": true,
                "in_world": true,
                "bodyKind": "Protocol",
                "mcVersion": schema.version,
                "chunkDecoded": using_real_chunks,
                "encrypted": enc_cipher.is_some()
            }),
        ),
        "session.disconnect" => {
            should_disconnect = true;
            ("session", json!({"disconnected": true, "inWorld": false}))
        }
        _ => ("action_result", json!({"ok": false, "unsupportedOnProtocol": action_kind})),
    };
    let st = WireMessage::UniversalState {
        bot_id: bot_id.to_string(),
        action_id,
        state_kind: state_kind.to_string(),
        payload_json: resp_val.to_string(),
    };
    let _ = write_async_frame(br_wr, st.opcode(), &st.encode_payload()).await;
    Ok(should_disconnect)
}
