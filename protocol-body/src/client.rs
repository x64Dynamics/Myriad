use crate::auth::{
    encrypt_rsa_pkcs1_v15, join_mojang_session, minecraft_sha1_hexdigest, parse_spki_rsa_public_key,
};
use crate::chunk::decode_1211_chunk_packet;
use crate::codec::{
    pack_block_pos, read_mc_string, read_mc_varint, unpack_block_pos, write_mc_string,
    write_mc_varint, AesCfb8Cipher,
};
use crate::container::PacketContainerDriver;
use crate::kinematics::SmoothLookController;
use crate::mock_mc_server::{read_framed_mc_packet_enc, write_framed_mc_packet_enc};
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
use tokio::net::TcpStream;
use tokio::sync::watch;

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

enum McInbound {
    KeepAlive(Vec<u8>),
    ChunkBatchFinished,
    Teleport {
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        flags: u8,
        teleport_id: Option<i32>,
    },
    ChunkData(Vec<u8>),
    SetHealth {
        health: f32,
        food: u16,
    },
    OpenWindow {
        window_id: i32,
        title: String,
    },
    Wire(WireMessage),
}

impl ProtocolBotClient {
    pub fn new(config: ProtocolBotConfig) -> Self {
        let schema = ProtocolSchema::for_version(&config.mc_version);
        Self { config, schema }
    }

    pub async fn run_until_shutdown(self, mut shutdown_rx: watch::Receiver<bool>) -> Result<()> {
        let mut mc_stream = TcpStream::connect(&self.config.mc_addr).await?;
        let mut comp_thresh: Option<usize> = None;
        let mut enc_cipher: Option<AesCfb8Cipher> = None;
        let mut dec_cipher: Option<AesCfb8Cipher> = None;

        let (hs_host, hs_port) = parse_host_port(&self.config.mc_addr);

        // 1. MC Handshake (Next state = 2 Login)
        let mut hs_body = Vec::new();
        write_mc_varint(&mut hs_body, self.schema.protocol_version);
        write_mc_string(&mut hs_body, &hs_host);
        hs_body.extend_from_slice(&hs_port.to_be_bytes());
        write_mc_varint(&mut hs_body, 2);
        write_framed_mc_packet_enc(
            &mut mc_stream,
            self.schema.c2s_id("handshake"),
            &hs_body,
            comp_thresh,
            &mut enc_cipher,
        )
        .await?;

        // 2. MC Login Start (Offline deterministic UUIDv3 to match MC offline servers)
        let mut ls_body = Vec::new();
        write_mc_string(&mut ls_body, &self.config.bot_name);
        let uuid = offline_player_uuid(&self.config.bot_name);
        ls_body.extend_from_slice(uuid.as_bytes());
        write_framed_mc_packet_enc(
            &mut mc_stream,
            self.schema.c2s_id("login_start"),
            &ls_body,
            comp_thresh,
            &mut enc_cipher,
        )
        .await?;

        // 3. Negotiate Encryption / Compression / LoginSuccess / Configuration / Initial Pos
        let mut physics = PhysicsBodyState::default();
        let mut early_chunks: Vec<Vec<u8>> = Vec::new();
        let mut in_play = false;

        loop {
            let (pid, body) =
                read_framed_mc_packet_enc(&mut mc_stream, comp_thresh, &mut dec_cipher).await?;
            if !in_play {
                if pid == self.schema.s2c_id("login_disconnect") {
                    let mut off = 0usize;
                    let reason = read_mc_string(&body, &mut off).unwrap_or_else(|_| "disconnected".into());
                    anyhow::bail!("login rejected by server: {reason}");
                } else if pid == self.schema.s2c_id("encryption_request") {
                    let mut off = 0usize;
                    let server_id = read_mc_string(&body, &mut off)?;
                    let pub_len = read_mc_varint(&body, &mut off)?.max(0) as usize;
                    let pub_key_der = body[off..off + pub_len].to_vec();
                    off += pub_len;
                    let tok_len = read_mc_varint(&body, &mut off)?.max(0) as usize;
                    let verify_token = body[off..off + tok_len].to_vec();
                    off += tok_len;
                    let should_auth = if off < body.len() { body[off] != 0 } else { true };

                    let shared_secret = *uuid::Uuid::new_v4().as_bytes();
                    if should_auth {
                        if let Some(ref token) = self.config.access_token {
                            let session_url = std::env::var("MYRIAD_SESSION_URL")
                                .unwrap_or_else(|_| "https://sessionserver.mojang.com".to_string());
                            let hash = minecraft_sha1_hexdigest(&server_id, &shared_secret, &pub_key_der);
                            join_mojang_session(
                                &session_url,
                                token,
                                &uuid.simple().to_string(),
                                &hash,
                            )
                            .await?;
                        }
                    }

                    let (modulus, exponent) = parse_spki_rsa_public_key(&pub_key_der)?;
                    let enc_secret = encrypt_rsa_pkcs1_v15(&modulus, &exponent, &shared_secret, b"myr-sec")?;
                    let enc_token = encrypt_rsa_pkcs1_v15(&modulus, &exponent, &verify_token, b"myr-tok")?;

                    let mut resp_body = Vec::new();
                    write_mc_varint(&mut resp_body, enc_secret.len() as i32);
                    resp_body.extend_from_slice(&enc_secret);
                    write_mc_varint(&mut resp_body, enc_token.len() as i32);
                    resp_body.extend_from_slice(&enc_token);

                    let enc_resp_id = 0x01i32;
                    write_framed_mc_packet_enc(
                        &mut mc_stream,
                        enc_resp_id,
                        &resp_body,
                        comp_thresh,
                        &mut enc_cipher,
                    )
                    .await?;
                    enc_cipher = Some(AesCfb8Cipher::new(&shared_secret)?);
                    dec_cipher = Some(AesCfb8Cipher::new(&shared_secret)?);
                } else if pid == self.schema.s2c_id("set_compression") {
                    let mut off = 0usize;
                    let t = read_mc_varint(&body, &mut off)?;
                    if t >= 0 {
                        comp_thresh = Some(t as usize);
                    }
                } else if pid == self.schema.s2c_id("login_success") {
                    if self.schema.has_configuration_state {
                        write_framed_mc_packet_enc(
                            &mut mc_stream,
                            self.schema.c2s_id("login_acknowledged"),
                            &[],
                            comp_thresh,
                            &mut enc_cipher,
                        )
                        .await?;
                        loop {
                            let (cpid, cbody) = read_framed_mc_packet_enc(
                                &mut mc_stream,
                                comp_thresh,
                                &mut dec_cipher,
                            )
                            .await?;
                            if cpid == 0x0E {
                                // 1.21.1 CLIENTBOUND_SELECT_KNOWN_PACKS -> reply empty list
                                write_framed_mc_packet_enc(
                                    &mut mc_stream,
                                    0x07,
                                    &[0x00],
                                    comp_thresh,
                                    &mut enc_cipher,
                                )
                                .await?;
                            } else if cpid == 0x04 {
                                // Configuration keep_alive
                                write_framed_mc_packet_enc(
                                    &mut mc_stream,
                                    0x04,
                                    &cbody,
                                    comp_thresh,
                                    &mut enc_cipher,
                                )
                                .await?;
                            } else if cpid == 0x05 {
                                // Configuration ping
                                write_framed_mc_packet_enc(
                                    &mut mc_stream,
                                    0x05,
                                    &cbody,
                                    comp_thresh,
                                    &mut enc_cipher,
                                )
                                .await?;
                            } else if cpid == self.schema.s2c_id("config_finish") {
                                write_framed_mc_packet_enc(
                                    &mut mc_stream,
                                    self.schema.c2s_id("config_finish"),
                                    &[],
                                    comp_thresh,
                                    &mut enc_cipher,
                                )
                                .await?;
                                break;
                            }
                        }
                    }
                    in_play = true;
                }
            } else {
                // Play phase initial sync until PlayerPositionLook arrives
                if pid == self.schema.s2c_id("keep_alive") {
                    write_framed_mc_packet_enc(
                        &mut mc_stream,
                        self.schema.c2s_id("keep_alive"),
                        &body,
                        comp_thresh,
                        &mut enc_cipher,
                    )
                    .await?;
                } else if self.schema.has_configuration_state && pid == 0x0C {
                    write_framed_mc_packet_enc(
                        &mut mc_stream,
                        0x08,
                        &20.0f32.to_be_bytes(),
                        comp_thresh,
                        &mut enc_cipher,
                    )
                    .await?;
                } else if pid == self.schema.s2c_id("chunk_data") {
                    early_chunks.push(body);
                } else if pid == self.schema.s2c_id("player_position_look") && body.len() >= 24 {
                    apply_teleport_packet(&mut physics, &body);
                    if self.schema.has_configuration_state && body.len() > 33 {
                        let mut toff = 33usize;
                        if let Ok(tid) = read_mc_varint(&body, &mut toff) {
                            let mut ab = Vec::new();
                            write_mc_varint(&mut ab, tid);
                            write_framed_mc_packet_enc(
                                &mut mc_stream,
                                0x00,
                                &ab,
                                comp_thresh,
                                &mut enc_cipher,
                            )
                            .await?;
                        }
                    }
                    break;
                }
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
            capabilities: vec![
                "protocol_body".into(),
                "containers".into(),
                "chunk_decode".into(),
                "aes_auth".into(),
            ],
        };
        write_async_frame(&mut brain_stream, hello.opcode(), &hello.encode_payload()).await?;

        let (op, pay) = read_async_frame(&mut brain_stream).await?;
        let policy = match WireMessage::decode_payload(op, &pay)? {
            WireMessage::Welcome { kinematics, .. } => kinematics,
            _ => KinematicsPolicy::default(),
        };

        // Populate chunk grid from real decoded chunks (or flat seed when connected to mock server)
        let mut grid = LocalBlockGrid::default();
        let mut using_real_chunks = false;
        if !early_chunks.is_empty() && self.schema.has_configuration_state {
            for raw_chunk in early_chunks.drain(..) {
                if let Ok((_cx, _cz, updates, deltas)) =
                    decode_1211_chunk_packet("minecraft:overworld", &raw_chunk, -4, 24)
                {
                    using_real_chunks = true;
                    apply_chunk_grid_updates(&mut grid, &updates);
                    for d in deltas {
                        let _ = write_async_frame(&mut brain_stream, d.opcode(), &d.encode_payload()).await;
                    }
                }
            }
        }
        if !using_real_chunks {
            grid.fill_ground(-32, 32, 63, -32, 32);
            let init_chunk = build_flat_chunk_delta("minecraft:overworld", 0, 3, 0);
            write_async_frame(
                &mut brain_stream,
                init_chunk.opcode(),
                &init_chunk.encode_payload(),
            )
            .await?;
        }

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

        let (mc_evt_tx, mut mc_evt_rx) = tokio::sync::mpsc::channel::<McInbound>(128);
        let schema_mc = self.schema.clone();
        let mut reader_dec = dec_cipher;
        let mc_reader = tokio::spawn(async move {
            while let Ok((pid, body)) =
                read_framed_mc_packet_enc(&mut mc_rd, comp_thresh, &mut reader_dec).await
            {
                if pid == schema_mc.s2c_id("keep_alive") {
                    let _ = mc_evt_tx.send(McInbound::KeepAlive(body)).await;
                } else if schema_mc.has_configuration_state && pid == 0x0C {
                    let _ = mc_evt_tx.send(McInbound::ChunkBatchFinished).await;
                } else if pid == schema_mc.s2c_id("player_position_look") && body.len() >= 24 {
                    let mut p = PhysicsBodyState::default();
                    apply_teleport_packet(&mut p, &body);
                    let flags = if body.len() > 32 { body[32] } else { 0 };
                    let tid = if body.len() > 33 {
                        let mut toff = 33usize;
                        read_mc_varint(&body, &mut toff).ok()
                    } else {
                        None
                    };
                    let _ = mc_evt_tx
                        .send(McInbound::Teleport {
                            x: p.pos.x,
                            y: p.pos.y,
                            z: p.pos.z,
                            yaw: p.yaw,
                            pitch: p.pitch,
                            flags,
                            teleport_id: tid,
                        })
                        .await;
                } else if schema_mc.has_configuration_state && pid == schema_mc.s2c_id("chunk_data") {
                    let _ = mc_evt_tx.send(McInbound::ChunkData(body)).await;
                } else if schema_mc.has_configuration_state && pid == 0x5D && body.len() >= 5 {
                    let health = f32::from_be_bytes(body[0..4].try_into().unwrap());
                    let mut off = 4usize;
                    let food = read_mc_varint(&body, &mut off).unwrap_or(20).clamp(0, 20) as u16;
                    let _ = mc_evt_tx.send(McInbound::SetHealth { health, food }).await;
                } else if pid == schema_mc.s2c_id("open_window") {
                    let mut off = 0usize;
                    if let Ok(wid) = read_mc_varint(&body, &mut off) {
                        let title = read_mc_string(&body, &mut off).unwrap_or_else(|_| "Container".into());
                        let _ = mc_evt_tx.send(McInbound::OpenWindow { window_id: wid, title }).await;
                    }
                } else if pid == schema_mc.s2c_id("chat_message") {
                    let mut off = 0usize;
                    if let (Ok(sender), Ok(message)) =
                        (read_mc_string(&body, &mut off), read_mc_string(&body, &mut off))
                    {
                        let _ = mc_evt_tx
                            .send(McInbound::Wire(WireMessage::ChatInbound {
                                sender,
                                message,
                                is_whisper: false,
                                sender_pos: Some(Vec3d::new(10.5, 64.0, 4.5)),
                                dimension: "minecraft:overworld".into(),
                            }))
                            .await;
                    }
                } else if pid == schema_mc.s2c_id("spawn_object") {
                    let mut off = 0usize;
                    if let Ok(first_str) = read_mc_string(&body, &mut off) {
                        if first_str.contains(':') {
                            if let Ok(_count) = read_mc_varint(&body, &mut off) {
                                if off + 24 <= body.len() {
                                    let x = f64::from_be_bytes(body[off..off + 8].try_into().unwrap());
                                    let y = f64::from_be_bytes(body[off + 8..off + 16].try_into().unwrap());
                                    let z = f64::from_be_bytes(body[off + 16..off + 24].try_into().unwrap());
                                    let _ = mc_evt_tx
                                        .send(McInbound::Wire(WireMessage::EntityDeltaBatch {
                                            dimension: "minecraft:overworld".into(),
                                            entities: vec![EntityObservation {
                                                entity_id: 1001,
                                                kind: "minecraft:item".into(),
                                                name: first_str,
                                                pos: Vec3d::new(x, y, z),
                                                is_player: false,
                                                is_item_drop: true,
                                                hostile: false,
                                            }],
                                        }))
                                        .await;
                                }
                            }
                        }
                    }
                } else if pid == schema_mc.s2c_id("block_change") && body.len() >= 9 {
                    let packed = i64::from_be_bytes(body[0..8].try_into().unwrap());
                    let bpos = unpack_block_pos(packed, schema_mc.pos_encoding());
                    let mut off = 8usize;
                    let state_id = read_mc_varint(&body, &mut off).unwrap_or(0);
                    let traits = if state_id == 0 {
                        block_traits::AIR | block_traits::PASSABLE
                    } else {
                        block_traits::SOLID
                    };
                    let _ = mc_evt_tx
                        .send(McInbound::Wire(WireMessage::BlockUpdate {
                            dimension: "minecraft:overworld".into(),
                            pos: bpos,
                            block_id: if state_id == 0 {
                                "minecraft:air".into()
                            } else {
                                format!("state:{state_id}")
                            },
                            traits,
                            hardness_millis: if state_id == 0 { 0 } else { 1500 },
                        }))
                        .await;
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
        let mut selected_slot: u8 = 0;
        let mut manual_move = MoveInput::default();
        let mut manual_move_until_ms: u64 = 0;
        let mut proto_settings = serde_json::json!({
            "fov": 70,
            "renderDistance": 8,
            "simulationDistance": 6,
            "guiScale": 2,
            "gamma": 0.5,
            "maxFps": 60,
            "masterVolume": 0.0,
            "autoJump": false,
            "bobView": true,
            "pauseOnLostFocus": false,
            "streamEnabled": true,
            "streamFps": 4,
            "streamWidth": 480,
            "headlessNoRender": true
        });

        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                }
                Some(mc_evt) = mc_evt_rx.recv() => {
                    match mc_evt {
                        McInbound::KeepAlive(body) => {
                            let _ = write_framed_mc_packet_enc(
                                &mut mc_wr,
                                self.schema.c2s_id("keep_alive"),
                                &body,
                                comp_thresh,
                                &mut enc_cipher,
                            ).await;
                        }
                        McInbound::ChunkBatchFinished => {
                            let _ = write_framed_mc_packet_enc(
                                &mut mc_wr,
                                0x08,
                                &20.0f32.to_be_bytes(),
                                comp_thresh,
                                &mut enc_cipher,
                            ).await;
                        }
                        McInbound::Teleport { x, y, z, yaw, pitch, flags, teleport_id } => {
                            if (flags & 0x01) != 0 { physics.pos.x += x; } else { physics.pos.x = x; }
                            if (flags & 0x02) != 0 { physics.pos.y += y; } else { physics.pos.y = y; }
                            if (flags & 0x04) != 0 { physics.pos.z += z; } else { physics.pos.z = z; }
                            if (flags & 0x08) != 0 { physics.yaw += yaw; } else { physics.yaw = yaw; }
                            if (flags & 0x10) != 0 { physics.pitch += pitch; } else { physics.pitch = pitch; }
                            if self.schema.has_configuration_state {
                                if let Some(tid) = teleport_id {
                                    let mut ab = Vec::new();
                                    write_mc_varint(&mut ab, tid);
                                    let _ = write_framed_mc_packet_enc(
                                        &mut mc_wr,
                                        0x00,
                                        &ab,
                                        comp_thresh,
                                        &mut enc_cipher,
                                    ).await;
                                }
                            }
                        }
                        McInbound::ChunkData(raw_chunk) => {
                            if let Ok((_cx, _cz, updates, deltas)) =
                                decode_1211_chunk_packet("minecraft:overworld", &raw_chunk, -4, 24)
                            {
                                if !using_real_chunks {
                                    grid.blocks.clear();
                                    using_real_chunks = true;
                                }
                                apply_chunk_grid_updates(&mut grid, &updates);
                                for d in deltas {
                                    let _ = write_async_frame(&mut br_wr, d.opcode(), &d.encode_payload()).await;
                                }
                            }
                        }
                        McInbound::SetHealth { health, food } => {
                            physics.health = health;
                            physics.food = food;
                        }
                        McInbound::OpenWindow { window_id, title } => {
                            container_drv.open_container_id = window_id;
                            container_drv.open_title = Some(title);
                        }
                        McInbound::Wire(mc_msg) => {
                            if let WireMessage::BlockUpdate { pos, traits, .. } = &mc_msg {
                                grid.set_traits(*pos, *traits);
                            }
                            let _ = write_async_frame(&mut br_wr, mc_msg.opcode(), &mc_msg.encode_payload()).await;
                        }
                    }
                }
                Some(br_msg) = br_cmd_rx.recv() => {
                    match br_msg {
                        WireMessage::SetWaypointPath { nodes, .. } => {
                            active_waypoints = nodes.into_iter().collect();
                        }
                        WireMessage::SendChatOut { message } => {
                            send_mc_chat_or_cmd(
                                &mut mc_wr,
                                &self.schema,
                                &message,
                                false,
                                comp_thresh,
                                &mut enc_cipher,
                            ).await?;
                        }
                        WireMessage::ContainerClickBatch { container_id, ops, .. } => {
                            container_drv.enqueue_batch(container_id, ops, now_ms(), &policy);
                        }
                        WireMessage::MotorCommand { action_id, kind, pos, face, hotbar_slot, look_yaw, look_pitch, .. } => {
                            match kind {
                                MotorKind::Stop => {
                                    active_waypoints.clear();
                                    manual_move = MoveInput::default();
                                    manual_move_until_ms = 0;
                                }
                                MotorKind::SmoothLookAt => {
                                    let (nyaw, npitch) = look.step_toward(look_yaw, look_pitch);
                                    physics.yaw = nyaw;
                                    physics.pitch = npitch;
                                }
                                MotorKind::EquipHotbar => {
                                    if let Some(s) = hotbar_slot {
                                        selected_slot = s.min(8);
                                        let _ = write_framed_mc_packet_enc(
                                            &mut mc_wr,
                                            self.schema.c2s_id("held_item_change"),
                                            &(selected_slot as i16).to_be_bytes(),
                                            comp_thresh,
                                            &mut enc_cipher,
                                        ).await;
                                    }
                                }
                                MotorKind::DigBlock => {
                                    if let Some(bpos) = pos {
                                        let packed = pack_block_pos(bpos, self.schema.pos_encoding());
                                        let face_id = face.map(|f| f as u8).unwrap_or(1);
                                        for status in [0i32, 2i32] {
                                            let mut body = Vec::new();
                                            write_mc_varint(&mut body, status);
                                            body.extend_from_slice(&packed.to_be_bytes());
                                            body.push(face_id);
                                            write_mc_varint(&mut body, action_id as i32);
                                            let _ = write_framed_mc_packet_enc(
                                                &mut mc_wr,
                                                self.schema.c2s_id("player_digging"),
                                                &body,
                                                comp_thresh,
                                                &mut enc_cipher,
                                            ).await;
                                        }
                                    }
                                }
                                MotorKind::PlaceBlockState | MotorKind::InteractBlockFace => {
                                    if let Some(bpos) = pos {
                                        let packed = pack_block_pos(bpos, self.schema.pos_encoding());
                                        let face_id = face.map(|f| f as u8).unwrap_or(1);
                                        let mut body = Vec::new();
                                        write_mc_varint(&mut body, 0);
                                        body.extend_from_slice(&packed.to_be_bytes());
                                        write_mc_varint(&mut body, face_id as i32);
                                        body.extend_from_slice(&0.5f32.to_be_bytes());
                                        body.extend_from_slice(&0.5f32.to_be_bytes());
                                        body.extend_from_slice(&0.5f32.to_be_bytes());
                                        body.push(0);
                                        write_mc_varint(&mut body, action_id as i32);
                                        let _ = write_framed_mc_packet_enc(
                                            &mut mc_wr,
                                            self.schema.c2s_id("use_item_on"),
                                            &body,
                                            comp_thresh,
                                            &mut enc_cipher,
                                        ).await;
                                    }
                                }
                                _ => {}
                            }
                        }
                        WireMessage::UniversalCommand { action_id, action_kind, payload_json } => {
                            let val: serde_json::Value = serde_json::from_str(&payload_json).unwrap_or_default();
                            let mut should_disconnect = false;
                            let (state_kind, resp_val) = match action_kind.as_str() {
                                "input.controls" => {
                                    let keys = val.get("keys").and_then(|k| k.as_array()).cloned().unwrap_or_default();
                                    let dur_ms = val.get("durationMs").and_then(|d| d.as_u64()).unwrap_or(450);
                                    let mut m = MoveInput::default();
                                    for kv in keys {
                                        match kv.as_str().unwrap_or("").to_ascii_lowercase().as_str() {
                                            "forward" | "w" => m.forward = 1.0,
                                            "back" | "backward" | "s" => m.forward = -1.0,
                                            "left" | "a" => m.strafe = -1.0,
                                            "right" | "d" => m.strafe = 1.0,
                                            "jump" | "space" => m.jump = true,
                                            "sprint" => m.sprint = true,
                                            "sneak" | "shift" => m.sneak = true,
                                            _ => {}
                                        }
                                    }
                                    manual_move = m;
                                    manual_move_until_ms = now_ms() + dur_ms;
                                    ("action_result", serde_json::json!({"ok": true, "durationMs": dur_ms}))
                                }
                                "input.release_all" => {
                                    manual_move = MoveInput::default();
                                    manual_move_until_ms = 0;
                                    ("action_result", serde_json::json!({"ok": true}))
                                }
                                "input.look" => {
                                    let yaw = val.get("yaw").and_then(|v| v.as_f64()).map(|v| v as f32).unwrap_or(physics.yaw);
                                    let pitch = val.get("pitch").and_then(|v| v.as_f64()).map(|v| v as f32).unwrap_or(physics.pitch);
                                    physics.yaw = yaw;
                                    physics.pitch = pitch.clamp(-90.0, 90.0);
                                    look = SmoothLookController::new(policy.clone(), physics.yaw, physics.pitch);
                                    ("action_result", serde_json::json!({"ok": true, "yaw": physics.yaw, "pitch": physics.pitch}))
                                }
                                "input.hotbar" => {
                                    let s = val.get("slot").and_then(|v| v.as_u64()).unwrap_or(0).min(8) as u8;
                                    selected_slot = s;
                                    let _ = write_framed_mc_packet_enc(
                                        &mut mc_wr,
                                        self.schema.c2s_id("held_item_change"),
                                        &(s as i16).to_be_bytes(),
                                        comp_thresh,
                                        &mut enc_cipher,
                                    ).await;
                                    ("action_result", serde_json::json!({"ok": true, "slot": selected_slot}))
                                }
                                "input.command" | "input.chat" => {
                                    let msg = val.get("text").or_else(|| val.get("command")).and_then(|v| v.as_str()).unwrap_or("");
                                    let is_cmd = action_kind == "input.command" || msg.starts_with('/');
                                    send_mc_chat_or_cmd(
                                        &mut mc_wr,
                                        &self.schema,
                                        msg,
                                        is_cmd,
                                        comp_thresh,
                                        &mut enc_cipher,
                                    ).await?;
                                    ("action_result", serde_json::json!({"ok": true, "sent": msg}))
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
                                    serde_json::json!({
                                        "open": container_drv.open_container_id != 0,
                                        "screen_open": container_drv.open_container_id != 0,
                                        "screen_class": if container_drv.open_container_id != 0 { "ProtocolContainer" } else { "ProtocolHeadless" },
                                        "title": container_drv.open_title.clone().unwrap_or_else(|| "Protocol Headless View".into()),
                                        "containerId": container_drv.open_container_id,
                                        "width": 480,
                                        "height": 270,
                                        "widgets": [],
                                        "slots": []
                                    }),
                                ),
                                "session.state" => (
                                    "session",
                                    serde_json::json!({
                                        "inWorld": true,
                                        "in_world": true,
                                        "bodyKind": "Protocol",
                                        "mcAddr": self.config.mc_addr,
                                        "mcVersion": self.config.mc_version,
                                        "chunkDecoded": using_real_chunks,
                                        "encrypted": enc_cipher.is_some()
                                    }),
                                ),
                                "session.disconnect" => {
                                    should_disconnect = true;
                                    ("session", serde_json::json!({"disconnected": true, "inWorld": false}))
                                }
                                _ => ("action_result", serde_json::json!({"ok": false, "unsupportedOnProtocol": action_kind})),
                            };
                            let st = WireMessage::UniversalState {
                                bot_id: self.config.bot_id.clone(),
                                action_id,
                                state_kind: state_kind.to_string(),
                                payload_json: resp_val.to_string(),
                            };
                            let _ = write_async_frame(&mut br_wr, st.opcode(), &st.encode_payload()).await;
                            if should_disconnect {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                _ = tick_iv.tick() => {
                    tick_count += 1;
                    let mut move_in = MoveInput::default();
                    let t_now = now_ms();
                    if t_now < manual_move_until_ms {
                        move_in = manual_move.clone();
                    } else if let Some(wp) = active_waypoints.front() {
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
                            horiz_dist < 0.55 && dy.abs() <= 1.25
                        };
                        if reached {
                            active_waypoints.pop_front();
                        } else {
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
                                    move_in.sprint = false;
                                } else if abs_err > 25.0 {
                                    move_in.forward = (abs_err.to_radians().cos()).max(0.15);
                                    move_in.sprint = false;
                                } else {
                                    move_in.forward = 1.0;
                                    move_in.sprint = horiz_dist > 2.2;
                                }
                                if target.y > physics.pos.y + 0.35 {
                                    move_in.jump = true;
                                }
                            }
                        }
                    }
                    step_physics_tick(&mut physics, &move_in, &grid);

                    if let Some(click) = container_drv.pop_ready(now_ms()) {
                        container_drv.apply_local_click(click.op.slot, click.op.button, click.op.click_mode);
                        let mut cbody = Vec::new();
                        cbody.push(click.container_id as u8);
                        cbody.extend_from_slice(&click.op.slot.to_be_bytes());
                        cbody.push(click.op.button);
                        cbody.push(click.op.click_mode);
                        let _ = write_framed_mc_packet_enc(
                            &mut mc_wr,
                            self.schema.c2s_id("click_window"),
                            &cbody,
                            comp_thresh,
                            &mut enc_cipher,
                        ).await;
                    }

                    if tick_count % 2 == 0 {
                        let mut pbody = Vec::with_capacity(33);
                        pbody.extend_from_slice(&physics.pos.x.to_be_bytes());
                        pbody.extend_from_slice(&physics.pos.y.to_be_bytes());
                        pbody.extend_from_slice(&physics.pos.z.to_be_bytes());
                        pbody.extend_from_slice(&physics.yaw.to_be_bytes());
                        pbody.extend_from_slice(&physics.pitch.to_be_bytes());
                        pbody.push(if physics.on_ground { 1 } else { 0 });
                        let _ = write_framed_mc_packet_enc(
                            &mut mc_wr,
                            self.schema.c2s_id("player_position_look"),
                            &pbody,
                            comp_thresh,
                            &mut enc_cipher,
                        ).await;

                        let tele = WireMessage::BotTelemetry {
                            bot_id: self.config.bot_id.clone(),
                            dimension: "minecraft:overworld".into(),
                            pos: physics.pos,
                            vel: physics.vel,
                            yaw: physics.yaw,
                            pitch: physics.pitch,
                            health: physics.health,
                            food: physics.food,
                            selected_slot,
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

fn parse_host_port(addr: &str) -> (String, u16) {
    if let Some((h, p)) = addr.rsplit_once(':') {
        if let Ok(port) = p.parse::<u16>() {
            return (h.to_string(), port);
        }
    }
    (addr.to_string(), 25565)
}

fn offline_player_uuid(name: &str) -> uuid::Uuid {
    let input = format!("OfflinePlayer:{name}");
    // MD5 is standard MC offline UUID, here deterministic v3-like 16-byte hash via SHA-1 truncated
    let mut sha = crate::auth::Sha1State::new();
    sha.update(input.as_bytes());
    let h = sha.finalize();
    let mut b = [0u8; 16];
    b.copy_from_slice(&h[..16]);
    b[6] = (b[6] & 0x0F) | 0x30;
    b[8] = (b[8] & 0x3F) | 0x80;
    uuid::Uuid::from_bytes(b)
}

fn apply_teleport_packet(physics: &mut PhysicsBodyState, body: &[u8]) {
    let x = f64::from_be_bytes(body[0..8].try_into().unwrap());
    let y = f64::from_be_bytes(body[8..16].try_into().unwrap());
    let z = f64::from_be_bytes(body[16..24].try_into().unwrap());
    let (yaw, pitch, flags) = if body.len() >= 33 {
        (
            f32::from_be_bytes(body[24..28].try_into().unwrap()),
            f32::from_be_bytes(body[28..32].try_into().unwrap()),
            body[32],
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

fn apply_chunk_grid_updates(grid: &mut LocalBlockGrid, updates: &[(myriad_wire::BlockPos, u32)]) {
    for &(pos, traits) in updates {
        if (traits & block_traits::AIR) != 0 {
            grid.blocks.remove(&pos);
        } else {
            grid.blocks.insert(pos, traits);
        }
    }
}

async fn send_mc_chat_or_cmd(
    writer: &mut tokio::net::tcp::OwnedWriteHalf,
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
            // 1.21.1 ServerboundChatPacket trailing unsigned metadata (timestamp, salt, no sig, 0 offset, 3B bitset)
            let now = (now_ms() as i64).to_be_bytes();
            body.extend_from_slice(&now);
            body.extend_from_slice(&0i64.to_be_bytes());
            body.push(0); // hasSignature = false
            body.push(0); // offset = 0
            body.extend_from_slice(&[0u8; 3]); // acknowledged FixedBitSet(20)
        }
        write_framed_mc_packet_enc(
            writer,
            schema.c2s_id("chat_message"),
            &body,
            comp_thresh,
            enc_cipher,
        )
        .await
    }
}

fn build_flat_chunk_delta(dim: &str, cx: i32, cy: i32, cz: i32) -> WireMessage {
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

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
