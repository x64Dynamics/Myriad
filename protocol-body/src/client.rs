use crate::codec::{frame_mc_packet, read_mc_string, read_mc_varint, write_mc_string, write_mc_varint};
use crate::container::PacketContainerDriver;
use crate::kinematics::SmoothLookController;
use crate::mock_mc_server::read_framed_mc_packet;
use crate::physics::{step_physics_tick, LocalBlockGrid, MoveInput, PhysicsBodyState};
use crate::schema::ProtocolSchema;
use anyhow::Result;
use myriad_wire::codec::{read_async_frame, write_async_frame};
use myriad_wire::{
    block_traits, BodyKind, EntityObservation, ItemStackWire, KinematicsPolicy, MotorKind,
    PaletteEntry, Vec3d, WaypointNode, WireMessage,
};
use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::sync::watch;

#[derive(Debug, Clone)]
pub struct ProtocolBotConfig {
    pub bot_id: String,
    pub bot_name: String,
    pub mc_addr: String,
    pub mc_version: String,
    pub brain_addr: String,
    pub role_preset: String,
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
        let mut mc_stream = TcpStream::connect(&self.config.mc_addr).await?;
        let mut comp_thresh: Option<usize> = None;

        // 1. MC Handshake (Next state = 2 Login)
        let mut hs_body = Vec::new();
        write_mc_varint(&mut hs_body, self.schema.protocol_version);
        write_mc_string(&mut hs_body, "localhost");
        hs_body.extend_from_slice(&25565u16.to_be_bytes());
        write_mc_varint(&mut hs_body, 2);
        mc_stream
            .write_all(&frame_mc_packet(self.schema.c2s_id("handshake"), &hs_body, comp_thresh)?)
            .await?;

        // 2. MC Login Start
        let mut ls_body = Vec::new();
        write_mc_string(&mut ls_body, &self.config.bot_name);
        let uuid = uuid::Uuid::new_v4();
        ls_body.extend_from_slice(uuid.as_bytes());
        mc_stream
            .write_all(&frame_mc_packet(self.schema.c2s_id("login_start"), &ls_body, comp_thresh)?)
            .await?;

        // 3. Negotiate Compression / LoginSuccess / Configuration / Initial Pos
        let mut physics = PhysicsBodyState::default();
        loop {
            let (pid, body) = read_framed_mc_packet(&mut mc_stream, comp_thresh).await?;
            if pid == self.schema.s2c_id("set_compression") {
                let mut off = 0usize;
                let t = read_mc_varint(&body, &mut off)?;
                if t >= 0 {
                    comp_thresh = Some(t as usize);
                }
            } else if pid == self.schema.s2c_id("login_success") {
                if self.schema.has_configuration_state {
                    mc_stream
                        .write_all(&frame_mc_packet(
                            self.schema.c2s_id("login_acknowledged"),
                            &[],
                            comp_thresh,
                        )?)
                        .await?;
                    // Wait for config_finish
                    loop {
                        let (cpid, _) = read_framed_mc_packet(&mut mc_stream, comp_thresh).await?;
                        if cpid == self.schema.s2c_id("config_finish") {
                            mc_stream
                                .write_all(&frame_mc_packet(
                                    self.schema.c2s_id("config_finish"),
                                    &[],
                                    comp_thresh,
                                )?)
                                .await?;
                            break;
                        }
                    }
                }
            } else if pid == self.schema.s2c_id("player_position_look") && body.len() >= 24 {
                physics.pos.x = f64::from_be_bytes(body[0..8].try_into().unwrap());
                physics.pos.y = f64::from_be_bytes(body[8..16].try_into().unwrap());
                physics.pos.z = f64::from_be_bytes(body[16..24].try_into().unwrap());
                break;
            }
        }

        // 4. Connect to Central Rust Brain
        let mut brain_stream = TcpStream::connect(&self.config.brain_addr).await?;
        let hello = WireMessage::Hello {
            bot_id: self.config.bot_id.clone(),
            bot_name: self.config.bot_name.clone(),
            body_kind: BodyKind::Protocol,
            mc_version: self.config.mc_version.clone(),
            loader: "protocol".to_string(),
            role_preset: self.config.role_preset.clone(),
            capabilities: vec!["protocol_body".into(), "containers".into()],
        };
        write_async_frame(&mut brain_stream, hello.opcode(), &hello.encode_payload()).await?;

        let (op, pay) = read_async_frame(&mut brain_stream).await?;
        let policy = match WireMessage::decode_payload(op, &pay)? {
            WireMessage::Welcome { kinematics, .. } => kinematics,
            _ => KinematicsPolicy::default(),
        };

        // Seed flat local ground around spawn & notify Brain of initial chunk + inventory
        let mut grid = LocalBlockGrid::default();
        grid.fill_ground(-32, 32, 63, -32, 32);
        let init_chunk = build_flat_chunk_delta("minecraft:overworld", 0, 3, 0);
        write_async_frame(
            &mut brain_stream,
            init_chunk.opcode(),
            &init_chunk.encode_payload(),
        )
        .await?;

        let mut container_drv = PacketContainerDriver {
            open_container_id: 0,
            open_title: None,
            player_slots: vec![ItemStackWire::new(0, "minecraft:iron_pickaxe", 1)],
            container_slots: Vec::new(),
            ..Default::default()
        };
        let inv_snap = WireMessage::InventorySnapshot {
            bot_id: self.config.bot_id.clone(),
            container_id: 0,
            container_title: None,
            player_slots: container_drv.player_slots.clone(),
            container_slots: Vec::new(),
        };
        write_async_frame(&mut brain_stream, inv_snap.opcode(), &inv_snap.encode_payload()).await?;

        let mut look = SmoothLookController::new(policy.clone(), physics.yaw, physics.pitch);
        let mut active_waypoints: VecDeque<WaypointNode> = VecDeque::new();
        let (mut mc_rd, mut mc_wr) = mc_stream.into_split();
        let (mut br_rd, mut br_wr) = brain_stream.into_split();

        let (mc_evt_tx, mut mc_evt_rx) = tokio::sync::mpsc::channel::<WireMessage>(64);
        let schema_mc = self.schema.clone();
        let mc_reader = tokio::spawn(async move {
            while let Ok((pid, body)) = read_framed_mc_packet(&mut mc_rd, comp_thresh).await {
                if pid == schema_mc.s2c_id("chat_message") {
                    let mut off = 0usize;
                    if let (Ok(sender), Ok(message)) =
                        (read_mc_string(&body, &mut off), read_mc_string(&body, &mut off))
                    {
                        let _ = mc_evt_tx
                            .send(WireMessage::ChatInbound {
                                sender,
                                message,
                                is_whisper: false,
                                sender_pos: Some(Vec3d::new(10.5, 64.0, 4.5)),
                                dimension: "minecraft:overworld".into(),
                            })
                            .await;
                    }
                } else if pid == schema_mc.s2c_id("spawn_object") {
                    let mut off = 0usize;
                    if let (Ok(item_id), Ok(_count)) =
                        (read_mc_string(&body, &mut off), read_mc_varint(&body, &mut off))
                    {
                        if off + 24 <= body.len() {
                            let x = f64::from_be_bytes(body[off..off + 8].try_into().unwrap());
                            let y = f64::from_be_bytes(body[off + 8..off + 16].try_into().unwrap());
                            let z = f64::from_be_bytes(body[off + 16..off + 24].try_into().unwrap());
                            let _ = mc_evt_tx
                                .send(WireMessage::EntityDeltaBatch {
                                    dimension: "minecraft:overworld".into(),
                                    entities: vec![EntityObservation {
                                        entity_id: 1001,
                                        kind: "minecraft:item".into(),
                                        name: item_id,
                                        pos: Vec3d::new(x, y, z),
                                        is_player: false,
                                        is_item_drop: true,
                                        hostile: false,
                                    }],
                                })
                                .await;
                        }
                    }
                }
            }
        });

        let (br_cmd_tx, mut br_cmd_rx) = tokio::sync::mpsc::channel::<WireMessage>(64);
        let br_reader = tokio::spawn(async move {
            while let Ok((op, pay)) = read_async_frame(&mut br_rd).await {
                if let Ok(msg) = WireMessage::decode_payload(op, &pay) {
                    let _ = br_cmd_tx.send(msg).await;
                }
            }
        });

        let mut tick_iv = tokio::time::interval(std::time::Duration::from_millis(50));
        let mut tick_count: u64 = 0;

        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                }
                Some(mc_msg) = mc_evt_rx.recv() => {
                    let _ = write_async_frame(&mut br_wr, mc_msg.opcode(), &mc_msg.encode_payload()).await;
                }
                Some(br_msg) = br_cmd_rx.recv() => {
                    match br_msg {
                        WireMessage::SetWaypointPath { nodes, .. } => {
                            active_waypoints = nodes.into_iter().collect();
                        }
                        WireMessage::SendChatOut { message } => {
                            let mut body = Vec::new();
                            write_mc_string(&mut body, &message);
                            let pkt = frame_mc_packet(self.schema.c2s_id("chat_message"), &body, comp_thresh)?;
                            let _ = mc_wr.write_all(&pkt).await;
                        }
                        WireMessage::ContainerClickBatch { container_id, ops, .. } => {
                            container_drv.enqueue_batch(container_id, ops, now_ms(), &policy);
                        }
                        WireMessage::MotorCommand { kind, look_yaw, look_pitch, .. } => {
                            if kind == MotorKind::Stop {
                                active_waypoints.clear();
                            } else if kind == MotorKind::SmoothLookAt {
                                look.step_toward(look_yaw, look_pitch);
                            }
                        }
                        _ => {}
                    }
                }
                _ = tick_iv.tick() => {
                    tick_count += 1;
                    // Execute waypoint follower
                    let mut move_in = MoveInput::default();
                    if let Some(wp) = active_waypoints.front() {
                        let target = Vec3d::new(wp.pos.x as f64 + 0.5, wp.pos.y as f64, wp.pos.z as f64 + 0.5);
                        let dx = target.x - physics.pos.x;
                        let dz = target.z - physics.pos.z;
                        let horiz_dist = (dx * dx + dz * dz).sqrt();
                        if horiz_dist < 0.35 && (target.y - physics.pos.y).abs() < 1.1 {
                            active_waypoints.pop_front();
                        } else {
                            let (tyaw, tpitch) = SmoothLookController::look_angles_to(
                                Vec3d::new(physics.pos.x, physics.pos.y + 1.62, physics.pos.z),
                                Vec3d::new(target.x, target.y + 1.0, target.z),
                            );
                            let (nyaw, npitch) = look.step_toward(tyaw, tpitch);
                            physics.yaw = nyaw;
                            physics.pitch = npitch;
                            move_in.forward = 1.0;
                            if target.y > physics.pos.y + 0.4 {
                                move_in.jump = true;
                            }
                        }
                    }
                    step_physics_tick(&mut physics, &move_in, &grid);

                    // Send paced container clicks
                    if let Some(click) = container_drv.pop_ready(now_ms()) {
                        container_drv.apply_local_click(click.op.slot, click.op.button, click.op.click_mode);
                        let mut cbody = Vec::new();
                        cbody.push(click.container_id as u8);
                        cbody.extend_from_slice(&click.op.slot.to_be_bytes());
                        cbody.push(click.op.button);
                        cbody.push(click.op.click_mode);
                        let pkt = frame_mc_packet(self.schema.c2s_id("click_window"), &cbody, comp_thresh)?;
                        let _ = mc_wr.write_all(&pkt).await;
                    }

                    // Report position to MC server & telemetry to Brain every 2 ticks
                    if tick_count % 2 == 0 {
                        let mut pbody = Vec::with_capacity(33);
                        pbody.extend_from_slice(&physics.pos.x.to_be_bytes());
                        pbody.extend_from_slice(&physics.pos.y.to_be_bytes());
                        pbody.extend_from_slice(&physics.pos.z.to_be_bytes());
                        pbody.extend_from_slice(&physics.yaw.to_be_bytes());
                        pbody.extend_from_slice(&physics.pitch.to_be_bytes());
                        pbody.push(if physics.on_ground { 1 } else { 0 });
                        let pkt = frame_mc_packet(self.schema.c2s_id("player_position_look"), &pbody, comp_thresh)?;
                        let _ = mc_wr.write_all(&pkt).await;

                        let tele = WireMessage::BotTelemetry {
                            bot_id: self.config.bot_id.clone(),
                            dimension: "minecraft:overworld".into(),
                            pos: physics.pos,
                            vel: physics.vel,
                            yaw: physics.yaw,
                            pitch: physics.pitch,
                            health: physics.health,
                            food: physics.food,
                            selected_slot: 0,
                            active_task: None,
                        };
                        let _ = write_async_frame(&mut br_wr, tele.opcode(), &tele.encode_payload()).await;
                    }
                }
            }
        }

        mc_reader.abort();
        br_reader.abort();
        Ok(())
    }
}

fn build_flat_chunk_delta(dim: &str, cx: i32, cy: i32, cz: i32) -> WireMessage {
    let mut indices = vec![0u16; 4096];
    // y=15 in cy=3 corresponds to world Y=63: fill solid stone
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

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
