pub mod actions;
pub mod entities;
pub mod events;
pub mod handshake;
pub mod inbound;
pub mod inbound_1710;
pub mod inventory;
pub mod universal;

use crate::codec::{write_mc_string, AesCfb8Cipher};
use crate::container::PacketContainerDriver;
use crate::kinematics::SmoothLookController;
use crate::legacy_1710::encode_1710_pos_look;
use crate::mock_mc_server::{read_framed_mc_packet_enc, write_framed_mc_packet_enc};
use crate::physics::{step_physics_tick, LocalBlockGrid, MoveInput, PhysicsBodyState};
use crate::schema::ProtocolSchema;
use crate::state_registry::apply_block_state_map;
use anyhow::Result;
use myriad_wire::codec::{read_async_frame, write_async_frame};
use myriad_wire::{BodyKind, KinematicsPolicy, Vec3d, WaypointNode, WireMessage};
use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::net::tcp::OwnedWriteHalf;
use tokio::net::TcpStream;
use tokio::sync::watch;

use actions::{
    handle_motor_command, send_container_click_packet, tick_pending_actions, BotActionState,
};
use events::process_inbound_event;
use handshake::perform_mc_handshake;
use inbound::{decode_play_packet, McInbound};
use inventory::mc_container0_slot_from_logical;
use universal::handle_universal_command;

#[derive(Debug, Clone, Default)]
pub struct ProtocolBotConfig {
    pub bot_id: String,
    pub bot_name: String,
    pub mc_addr: String,
    pub mc_version: String,
    pub brain_addr: String,
    pub role_preset: String,
    pub access_token: Option<String>,
}

pub struct ProtocolBotClient {
    pub config: ProtocolBotConfig,
    pub schema: ProtocolSchema,
}

impl ProtocolBotClient {
    pub fn new(config: ProtocolBotConfig) -> Self {
        let schema = ProtocolSchema::for_version(&config.mc_version);
        Self { config, schema }
    }

    pub async fn run_until_shutdown(self, mut shutdown_rx: watch::Receiver<bool>) -> Result<()> {
        let session = perform_mc_handshake(&self.config, &self.schema).await?;
        let mc_stream = session.stream;
        let comp_thresh = session.comp_thresh;
        let mut enc_cipher = session.enc_cipher;
        let dec_cipher = session.dec_cipher;
        let mut physics = session.physics;
        let early_inbound = session.early_inbound;

        let mut brain_stream = TcpStream::connect(&self.config.brain_addr).await?;
        let hello = WireMessage::Hello {
            bot_id: self.config.bot_id.clone(),
            bot_name: self.config.bot_name.clone(),
            body_kind: BodyKind::Protocol,
            mc_version: self.config.mc_version.clone(),
            loader: "protocol".to_string(),
            role_preset: self.config.role_preset.clone(),
            capabilities: vec![
                "protocol_body".into(),
                "containers".into(),
                "chunk_decode".into(),
                "aes_auth".into(),
                "real_survival_client".into(),
            ],
        };
        write_async_frame(&mut brain_stream, hello.opcode(), &hello.encode_payload()).await?;

        let (op, pay) = read_async_frame(&mut brain_stream).await?;
        let policy = match WireMessage::decode_payload(op, &pay)? {
            WireMessage::Welcome { kinematics, .. } => kinematics,
            _ => KinematicsPolicy::default(),
        };

        let mut grid = LocalBlockGrid::default();
        let mut using_real_chunks = false;
        let mut container_drv = PacketContainerDriver {
            open_container_id: 0,
            open_title: None,
            player_slots: Vec::new(),
            container_slots: Vec::new(),
            ..Default::default()
        };
        let mut act_state = BotActionState::default();

        let (mut mc_rd, mut mc_wr) = mc_stream.into_split();
        let (mut br_rd, mut br_wr) = brain_stream.into_split();

        for evt in early_inbound {
            process_inbound_event(
                evt,
                &self.schema,
                &self.config.bot_id,
                &self.config.bot_name,
                comp_thresh,
                &mut enc_cipher,
                &mut mc_wr,
                &mut br_wr,
                &mut physics,
                &mut grid,
                &mut using_real_chunks,
                &mut container_drv,
                &mut act_state,
            )
            .await;
        }

        if !using_real_chunks {
            let floor_y = (physics.pos.y.floor() as i32) - 1;
            grid.fill_ground(-64, 64, floor_y, -64, 64);
        }

        let inv_snap = WireMessage::InventorySnapshot {
            bot_id: self.config.bot_id.clone(),
            container_id: 0,
            container_title: None,
            player_slots: container_drv.player_slots.clone(),
            container_slots: Vec::new(),
        };
        write_async_frame(&mut br_wr, inv_snap.opcode(), &inv_snap.encode_payload()).await?;

        let mut look = SmoothLookController::new(policy.clone(), physics.yaw, physics.pitch);
        let mut active_waypoints: VecDeque<WaypointNode> = VecDeque::new();

        let (mc_evt_tx, mut mc_evt_rx) = tokio::sync::mpsc::unbounded_channel::<McInbound>();
        let (fast_mc_tx, mut fast_mc_rx) = tokio::sync::mpsc::unbounded_channel::<McInbound>();
        let schema_mc = self.schema.clone();
        let self_name = self.config.bot_name.clone();
        let mut reader_dec = dec_cipher;
        let mc_reader = tokio::spawn(async move {
            while let Ok((pid, body)) =
                read_framed_mc_packet_enc(&mut mc_rd, comp_thresh, &mut reader_dec).await
            {
                for evt in decode_play_packet(pid, &body, &schema_mc, &self_name) {
                    if matches!(
                        evt,
                        McInbound::KeepAlive(_)
                            | McInbound::ChunkBatchFinished
                            | McInbound::Teleport { .. }
                    ) {
                        if fast_mc_tx.send(evt).is_err() {
                            return;
                        }
                    } else if mc_evt_tx.send(evt).is_err() {
                        return;
                    }
                }
            }
        });

        let (br_cmd_tx, mut br_cmd_rx) = tokio::sync::mpsc::channel::<WireMessage>(64);
        let br_reader = tokio::spawn(async move {
            while let Ok((op, pay)) = read_async_frame(&mut br_rd).await {
                if let Ok(msg) = WireMessage::decode_payload(op, &pay) {
                    if br_cmd_tx.send(msg).await.is_err() {
                        return;
                    }
                }
            }
        });

        let mut tick_iv = tokio::time::interval(std::time::Duration::from_millis(50));
        let mut tick_count: u64 = 0;
        let mut last_sent_pos = physics.pos;
        let mut last_sent_yaw = physics.yaw;
        let mut last_sent_pitch = physics.pitch;
        let mut manual_move = MoveInput::default();
        let mut manual_move_until_ms: u64 = 0;
        let mut proto_settings = serde_json::json!({
            "fov": 70, "renderDistance": 8, "simulationDistance": 6,
            "guiScale": 2, "gamma": 0.5, "maxFps": 60,
            "masterVolume": 0.0, "autoJump": false, "streamEnabled": false
        });

        loop {
            tokio::select! {
                biased;
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                }
                Some(fast_evt) = fast_mc_rx.recv() => {
                    process_inbound_event(
                        fast_evt,
                        &self.schema,
                        &self.config.bot_id,
                        &self.config.bot_name,
                        comp_thresh,
                        &mut enc_cipher,
                        &mut mc_wr,
                        &mut br_wr,
                        &mut physics,
                        &mut grid,
                        &mut using_real_chunks,
                        &mut container_drv,
                        &mut act_state,
                    ).await;
                }
                br_msg_opt = br_cmd_rx.recv() => {
                    let Some(br_msg) = br_msg_opt else {
                        break;
                    };
                    match br_msg {
                        WireMessage::BlockStateMap { mc_version, ranges } => {
                            apply_block_state_map(&mc_version, &ranges);
                        }
                        WireMessage::SetWaypointPath { nodes, .. } => {
                            active_waypoints = nodes.into_iter().collect();
                        }
                        WireMessage::SendChatOut { message } => {
                            send_mc_chat_or_cmd(
                                &mut mc_wr, &self.schema, &message, false, comp_thresh, &mut enc_cipher,
                            ).await?;
                        }
                        WireMessage::ContainerClickBatch { container_id, ops, .. } => {
                            container_drv.enqueue_batch(container_id, ops, now_ms(), &policy);
                        }
                        WireMessage::MotorCommand { action_id, kind, pos, face, block_state, entity_id, hotbar_slot, look_yaw, look_pitch } => {
                            handle_motor_command(
                                &mut mc_wr, &mut br_wr, &self.schema, comp_thresh, &mut enc_cipher,
                                &mut act_state, &mut physics, &mut look, &mut container_drv, &grid,
                                &mut active_waypoints, &mut manual_move, &mut manual_move_until_ms,
                                tick_count, action_id, kind, pos, face, block_state, entity_id,
                                hotbar_slot, look_yaw, look_pitch,
                            ).await?;
                        }
                        WireMessage::UniversalCommand { action_id, action_kind, payload_json } => {
                            let disconnect = handle_universal_command(
                                &mut mc_wr, &mut br_wr, &self.schema, comp_thresh, &mut enc_cipher,
                                &mut act_state, &mut physics, &mut look, &mut container_drv,
                                &self.config.bot_id, using_real_chunks, &mut proto_settings,
                                action_id, &action_kind, &payload_json,
                            ).await?;
                            if disconnect {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                _ = tick_iv.tick() => {
                    tick_count += 1;
                    tick_pending_actions(
                        &mut mc_wr, &mut br_wr, &self.schema, comp_thresh, &mut enc_cipher,
                        &mut act_state, &mut grid, tick_count,
                    ).await?;

                    let mut move_in = if act_state.pending_dig.is_some() {
                        MoveInput::default()
                    } else if now_ms() < manual_move_until_ms {
                        manual_move.clone()
                    } else {
                        step_waypoint_steering(&mut active_waypoints, &mut physics, &mut look)
                    };
                    if move_in.jump {
                        let overhead = myriad_wire::BlockPos::new(
                            physics.pos.x.floor() as i32,
                            physics.pos.y.floor() as i32 + 2,
                            physics.pos.z.floor() as i32,
                        );
                        if grid.is_solid(overhead) && matches!(grid.hardness_at(overhead), Some(1..=350)) {
                            move_in.jump = false;
                        }
                    }
                    step_physics_tick(&mut physics, &move_in, &grid);

                    if !active_waypoints.is_empty() && act_state.pending_dig.is_none() {
                        let mut soft_block: Option<myriad_wire::BlockPos> = None;
                        if active_waypoints.front().map(|w| (w.pos.y as f64) > physics.pos.y + 0.35).unwrap_or(false) {
                            let overhead = myriad_wire::BlockPos::new(
                                physics.pos.x.floor() as i32,
                                physics.pos.y.floor() as i32 + 2,
                                physics.pos.z.floor() as i32,
                            );
                            if grid.is_solid(overhead) && matches!(grid.hardness_at(overhead), Some(1..=350)) {
                                soft_block = Some(overhead);
                            }
                        }
                        if soft_block.is_none() && physics.collided_horiz {
                            let y_rad = (physics.yaw as f64).to_radians();
                            let nx = physics.pos.x - y_rad.sin() * 0.45;
                            let nz = physics.pos.z + y_rad.cos() * 0.45;
                            let fy = physics.pos.y.floor() as i32;
                            let min_bx = (nx - 0.32).floor() as i32;
                            let max_bx = (nx + 0.32).floor() as i32;
                            let min_bz = (nz - 0.32).floor() as i32;
                            let max_bz = (nz + 0.32).floor() as i32;
                            'scan: for cy in [fy + 1, fy, fy + 2] {
                                for bx in min_bx..=max_bx {
                                    for bz in min_bz..=max_bz {
                                        let cand = myriad_wire::BlockPos::new(bx, cy, bz);
                                        if grid.is_solid(cand) && matches!(grid.hardness_at(cand), Some(1..=350)) {
                                            soft_block = Some(cand);
                                            break 'scan;
                                        }
                                    }
                                }
                            }
                        } else if soft_block.is_none() {
                            if let Some(wp) = active_waypoints.front() {
                                let hdist = (wp.pos.x as f64 + 0.5 - physics.pos.x).hypot(wp.pos.z as f64 + 0.5 - physics.pos.z);
                                if (wp.pos.y as f64) < physics.pos.y - 0.9 && hdist < 0.95 && physics.on_ground {
                                    let below = myriad_wire::BlockPos::new(
                                        physics.pos.x.floor() as i32,
                                        physics.pos.y.floor() as i32 - 1,
                                        physics.pos.z.floor() as i32,
                                    );
                                    if grid.is_solid(below) && matches!(grid.hardness_at(below), Some(1..=350)) {
                                        soft_block = Some(below);
                                    }
                                }
                            }
                        }
                        if let Some(bpos) = soft_block {
                            let _ = actions::send_dig_status(
                                &mut mc_wr, &self.schema, comp_thresh, &mut enc_cipher,
                                0, bpos, myriad_wire::BlockFace::Up, (tick_count as i32).max(1),
                            ).await;
                            act_state.pending_dig = Some(actions::PendingDig {
                                action_id: tick_count,
                                pos: bpos,
                                face: myriad_wire::BlockFace::Up,
                                finish_at_tick: tick_count + 16,
                            });
                        }
                    }

                    if let Some(click) = container_drv.pop_ready(now_ms()) {
                        container_drv.apply_local_click(click.op.slot, click.op.button, click.op.click_mode);
                        let raw_slot = if click.container_id == 0 {
                            mc_container0_slot_from_logical(click.op.slot)
                        } else {
                            click.op.slot
                        };
                        let _ = send_container_click_packet(
                            &mut mc_wr, &self.schema, comp_thresh, &mut enc_cipher,
                            click.container_id, act_state.state_id, raw_slot, click.op.button, click.op.click_mode,
                        ).await;
                    }

                    if tick_count % 4 == 0 {
                        if let Some(batch) = act_state.tracker.flush_if_dirty("minecraft:overworld") {
                            let _ = write_async_frame(&mut br_wr, batch.opcode(), &batch.encode_payload()).await;
                        }
                    }

                    let moved_or_rotated = physics.pos.distance(last_sent_pos) > 1e-4
                        || (physics.yaw - last_sent_yaw).abs() > 0.05
                        || (physics.pitch - last_sent_pitch).abs() > 0.05
                        || tick_count % 20 == 0;
                    if moved_or_rotated {
                        let pbody = encode_client_pos_look(&self.schema, &physics);
                        let _ = write_framed_mc_packet_enc(
                            &mut mc_wr, self.schema.c2s_id("player_position_look"), &pbody, comp_thresh, &mut enc_cipher,
                        ).await;
                        last_sent_pos = physics.pos;
                        last_sent_yaw = physics.yaw;
                        last_sent_pitch = physics.pitch;
                    }

                    if tick_count % 2 == 0 {
                        let tele = WireMessage::BotTelemetry {
                            bot_id: self.config.bot_id.clone(),
                            dimension: "minecraft:overworld".into(),
                            pos: physics.pos, vel: physics.vel,
                            yaw: physics.yaw, pitch: physics.pitch,
                            health: physics.health, food: physics.food,
                            selected_slot: act_state.selected_slot, active_task: None,
                        };
                        let _ = write_async_frame(&mut br_wr, tele.opcode(), &tele.encode_payload()).await;
                    }
                }
                mc_evt_opt = mc_evt_rx.recv() => {
                    let Some(mc_evt) = mc_evt_opt else {
                        break;
                    };
                    process_inbound_event(
                        mc_evt,
                        &self.schema,
                        &self.config.bot_id,
                        &self.config.bot_name,
                        comp_thresh,
                        &mut enc_cipher,
                        &mut mc_wr,
                        &mut br_wr,
                        &mut physics,
                        &mut grid,
                        &mut using_real_chunks,
                        &mut container_drv,
                        &mut act_state,
                    ).await;
                }
            }
        }

        mc_reader.abort();
        br_reader.abort();
        Ok(())
    }
}

pub fn step_waypoint_steering(
    active_waypoints: &mut VecDeque<WaypointNode>,
    physics: &mut PhysicsBodyState,
    look: &mut SmoothLookController,
) -> MoveInput {
    let mut move_in = MoveInput::default();
    let Some(wp) = active_waypoints.front() else {
        return move_in;
    };
    let target = Vec3d::new(wp.pos.x as f64 + 0.5, wp.pos.y as f64, wp.pos.z as f64 + 0.5);
    let dx = target.x - physics.pos.x;
    let dy = target.y - physics.pos.y;
    let dz = target.z - physics.pos.z;
    let horiz_dist = (dx * dx + dz * dz).sqrt();
    let is_elytra = wp.movement_kind == myriad_wire::MovementKindWire::ElytraGlide;
    let reached = if is_elytra {
        (dx * dx + dy * dy + dz * dz).sqrt() < 2.2
            || (active_waypoints.len() == 1 && horiz_dist < 1.5 && dy.abs() <= 2.5)
    } else {
        (horiz_dist < 0.70 && dy.abs() <= 1.25)
            || (active_waypoints.len() > 1 && horiz_dist < 0.70 && dy < -1.25 && physics.on_ground)
    };
    if reached {
        active_waypoints.pop_front();
        return move_in;
    }
    let (tyaw, tpitch) = SmoothLookController::look_angles_to(
        Vec3d::new(physics.pos.x, physics.pos.y + 1.62, physics.pos.z),
        Vec3d::new(target.x, target.y + if is_elytra { 0.5 } else { 1.0 }, target.z),
    );
    let (nyaw, npitch) = look.step_toward(tyaw, tpitch);
    physics.yaw = nyaw;
    physics.pitch = npitch;
    if is_elytra {
        move_in.glide = true;
        move_in.forward = 1.0;
        move_in.sprint = true;
    } else {
        let mut yaw_err = (tyaw - nyaw) % 360.0;
        if yaw_err > 180.0 { yaw_err -= 360.0; }
        if yaw_err < -180.0 { yaw_err += 360.0; }
        let abs_err = yaw_err.abs();
        if abs_err > 65.0 {
            move_in.forward = 0.0;
        } else if abs_err > 25.0 {
            move_in.forward = (abs_err.to_radians().cos()).max(0.2);
        } else {
            move_in.forward = 1.0;
            move_in.sprint = horiz_dist > 1.8;
        }
        if target.y > physics.pos.y + 0.35 || (physics.on_ground && physics.collided_horiz) {
            move_in.jump = true;
        }
    }
    move_in
}

pub(crate) fn encode_client_pos_look(schema: &ProtocolSchema, physics: &PhysicsBodyState) -> Vec<u8> {
    if !schema.has_configuration_state && schema.protocol_version == 5 {
        return encode_1710_pos_look(
            physics.pos.x, physics.pos.y, physics.pos.z, physics.yaw, physics.pitch, physics.on_ground,
        );
    }
    let mut buf = Vec::with_capacity(33);
    buf.extend_from_slice(&physics.pos.x.to_be_bytes());
    buf.extend_from_slice(&physics.pos.y.to_be_bytes());
    buf.extend_from_slice(&physics.pos.z.to_be_bytes());
    buf.extend_from_slice(&physics.yaw.to_be_bytes());
    buf.extend_from_slice(&physics.pitch.to_be_bytes());
    buf.push(if physics.on_ground { 1 } else { 0 });
    buf
}

pub fn parse_host_port(addr: &str) -> (String, u16) {
    if let Some((h, p)) = addr.rsplit_once(':') {
        if let Ok(port) = p.parse::<u16>() {
            return (h.to_string(), port);
        }
    }
    (addr.to_string(), 25565)
}

pub fn offline_player_uuid(name: &str) -> uuid::Uuid {
    let input = format!("OfflinePlayer:{name}");
    let mut sha = crate::auth::Sha1State::new();
    sha.update(input.as_bytes());
    let h = sha.finalize();
    let mut b = [0u8; 16];
    b.copy_from_slice(&h[..16]);
    b[6] = (b[6] & 0x0F) | 0x30;
    b[8] = (b[8] & 0x3F) | 0x80;
    uuid::Uuid::from_bytes(b)
}

pub fn apply_teleport_packet(physics: &mut PhysicsBodyState, schema: &ProtocolSchema, body: &[u8]) {
    let x = f64::from_be_bytes(body[0..8].try_into().unwrap());
    let mut y = f64::from_be_bytes(body[8..16].try_into().unwrap());
    let z = f64::from_be_bytes(body[16..24].try_into().unwrap());
    if !schema.has_configuration_state && schema.protocol_version == 5 && body.len() == 33 {
        y -= 1.62;
    }
    let (yaw, pitch, flags) = if body.len() >= 33 {
        (
            f32::from_be_bytes(body[24..28].try_into().unwrap()),
            f32::from_be_bytes(body[28..32].try_into().unwrap()),
            if !schema.has_configuration_state && schema.protocol_version == 5 && body.len() == 33 {
                0
            } else {
                body[32]
            },
        )
    } else {
        (physics.yaw, physics.pitch, 0)
    };
    if (flags & 0x01) != 0 { physics.pos.x += x; } else { physics.pos.x = x; }
    if (flags & 0x02) != 0 { physics.pos.y += y; } else { physics.pos.y = y; }
    if (flags & 0x04) != 0 { physics.pos.z += z; } else { physics.pos.z = z; }
    if (flags & 0x08) != 0 { physics.yaw += yaw; } else { physics.yaw = yaw; }
    if (flags & 0x10) != 0 { physics.pitch += pitch; } else { physics.pitch = pitch; }
    physics.vel = Vec3d::new(0.0, 0.0, 0.0);
}

pub async fn send_mc_chat_or_cmd(
    writer: &mut OwnedWriteHalf,
    schema: &ProtocolSchema,
    raw: &str,
    as_command: bool,
    comp_thresh: Option<usize>,
    enc_cipher: &mut Option<AesCfb8Cipher>,
) -> Result<()> {
    if as_command && schema.has_configuration_state {
        let mut body = Vec::new();
        write_mc_string(&mut body, raw.trim_start_matches('/'));
        write_framed_mc_packet_enc(writer, 0x04, &body, comp_thresh, enc_cipher).await
    } else {
        let mut body = Vec::new();
        write_mc_string(&mut body, raw);
        if schema.has_configuration_state {
            let now = (now_ms() as i64).to_be_bytes();
            body.extend_from_slice(&now);
            body.extend_from_slice(&0i64.to_be_bytes());
            body.push(0);
            body.push(0);
            body.extend_from_slice(&[0u8; 3]);
        }
        write_framed_mc_packet_enc(writer, schema.c2s_id("chat_message"), &body, comp_thresh, enc_cipher)
            .await
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
