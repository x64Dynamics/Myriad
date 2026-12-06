use crate::codec::{
    decode_mc_packet, frame_mc_packet, read_mc_string, read_mc_varint, write_mc_string,
    write_mc_varint,
};
use crate::schema::ProtocolSchema;
use anyhow::Result;
use myriad_wire::{BlockPos, ItemStackWire, Vec3d};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MockMcCommand {
    BroadcastChat { sender: String, message: String },
    SpawnItemDrop { item_id: String, count: u32, pos: Vec3d },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MockMcEvent {
    PlayerJoined { username: String },
    PlayerMoved { username: String, pos: Vec3d, yaw: f32, pitch: f32 },
    ChatSent { username: String, message: String },
    ContainerClicked { username: String, window_id: i32, slot: i16 },
    BlockBroken { username: String, pos: BlockPos },
    BlockPlaced { username: String, pos: BlockPos },
}

#[derive(Debug, Clone)]
pub struct ConnectedMcPlayer {
    pub username: String,
    pub pos: Vec3d,
    pub yaw: f32,
    pub pitch: f32,
    pub inventory: Vec<ItemStackWire>,
}

pub struct MockMinecraftServer {
    pub addr: SocketAddr,
    pub schema: ProtocolSchema,
    pub players: Arc<RwLock<HashMap<String, ConnectedMcPlayer>>>,
    pub events: Arc<RwLock<Vec<MockMcEvent>>>,
    pub cmd_tx: broadcast::Sender<MockMcCommand>,
}

impl MockMinecraftServer {
    pub async fn start(mc_version: &str) -> Result<Arc<Self>> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let schema = ProtocolSchema::for_version(mc_version);
        let (cmd_tx, _) = broadcast::channel(128);
        let srv = Arc::new(Self {
            addr,
            schema,
            players: Arc::new(RwLock::new(HashMap::new())),
            events: Arc::new(RwLock::new(Vec::new())),
            cmd_tx,
        });

        let srv_accept = Arc::clone(&srv);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let s = Arc::clone(&srv_accept);
                tokio::spawn(async move {
                    let _ = s.handle_client(stream).await;
                });
            }
        });

        Ok(srv)
    }

    pub fn broadcast_chat(&self, sender: &str, message: &str) {
        let _ = self.cmd_tx.send(MockMcCommand::BroadcastChat {
            sender: sender.to_string(),
            message: message.to_string(),
        });
    }

    async fn handle_client(self: Arc<Self>, mut stream: TcpStream) -> Result<()> {
        let mut comp_thresh: Option<usize> = None;

        // 1. Handshake
        let (_hs_id, hs_body) = read_framed_mc_packet(&mut stream, comp_thresh).await?;
        let mut off = 0usize;
        let _proto = read_mc_varint(&hs_body, &mut off)?;
        let _host = read_mc_string(&hs_body, &mut off)?;
        let _port = if off + 2 <= hs_body.len() {
            off += 2;
            25565
        } else {
            25565
        };
        let next_state = read_mc_varint(&hs_body, &mut off)?;
        if next_state != 2 {
            return Ok(());
        }

        // 2. Login Start
        let (_ls_id, ls_body) = read_framed_mc_packet(&mut stream, comp_thresh).await?;
        let mut l_off = 0usize;
        let username = read_mc_string(&ls_body, &mut l_off)?;

        // Optional Set Compression
        if self.schema.supports_compression && self.schema.s2c_id("set_compression") >= 0 {
            let mut body = Vec::new();
            write_mc_varint(&mut body, 256);
            let pkt = frame_mc_packet(self.schema.s2c_id("set_compression"), &body, comp_thresh)?;
            stream.write_all(&pkt).await?;
            comp_thresh = Some(256);
        }

        // Login Success
        let mut ls_out = Vec::new();
        let uuid_bytes = uuid::Uuid::new_v4();
        ls_out.extend_from_slice(uuid_bytes.as_bytes());
        write_mc_string(&mut ls_out, &username);
        write_mc_varint(&mut ls_out, 0);
        let pkt = frame_mc_packet(self.schema.s2c_id("login_success"), &ls_out, comp_thresh)?;
        stream.write_all(&pkt).await?;

        // 1.20.2+ Configuration phase handshake
        if self.schema.has_configuration_state {
            let _ = read_framed_mc_packet(&mut stream, comp_thresh).await?; // login_acknowledged
            let cfg_fin = frame_mc_packet(self.schema.s2c_id("config_finish"), &[], comp_thresh)?;
            stream.write_all(&cfg_fin).await?;
            let _ = read_framed_mc_packet(&mut stream, comp_thresh).await?; // config_finish ack
        }

        // Join Game + Initial Position Look
        let join_pkt = frame_mc_packet(self.schema.s2c_id("join_game"), &[0, 0, 0, 1], comp_thresh)?;
        stream.write_all(&join_pkt).await?;

        let start_x: f64 = if username.eq_ignore_ascii_case("kyro") {
            -12.5
        } else {
            4.5
        };
        let mut pos_body = Vec::new();
        pos_body.extend_from_slice(&start_x.to_be_bytes());
        pos_body.extend_from_slice(&(64.0f64).to_be_bytes());
        pos_body.extend_from_slice(&(4.5f64).to_be_bytes());
        pos_body.extend_from_slice(&(0.0f32).to_be_bytes());
        pos_body.extend_from_slice(&(0.0f32).to_be_bytes());
        pos_body.push(0);
        write_mc_varint(&mut pos_body, 1);
        let pos_pkt = frame_mc_packet(
            self.schema.s2c_id("player_position_look"),
            &pos_body,
            comp_thresh,
        )?;
        stream.write_all(&pos_pkt).await?;

        self.players.write().insert(
            username.clone(),
            ConnectedMcPlayer {
                username: username.clone(),
                pos: Vec3d::new(start_x, 64.0, 4.5),
                yaw: 0.0,
                pitch: 0.0,
                inventory: Vec::new(),
            },
        );
        self.events.write().push(MockMcEvent::PlayerJoined {
            username: username.clone(),
        });

        // Play loop
        let mut cmd_rx = self.cmd_tx.subscribe();
        let (mut rd, mut wr) = stream.into_split();
        let schema_clone = self.schema.clone();
        let players_ref = Arc::clone(&self.players);
        let events_ref = Arc::clone(&self.events);
        let uname_rd = username.clone();

        let read_task = tokio::spawn(async move {
            loop {
                let Ok((pid, body)) = read_framed_mc_packet(&mut rd, comp_thresh).await else {
                    break;
                };
                if pid == schema_clone.c2s_id("player_position") && body.len() >= 24 {
                    let x = f64::from_be_bytes(body[0..8].try_into().unwrap());
                    let y = f64::from_be_bytes(body[8..16].try_into().unwrap());
                    let z = f64::from_be_bytes(body[16..24].try_into().unwrap());
                    let p = Vec3d::new(x, y, z);
                    if let Some(pl) = players_ref.write().get_mut(&uname_rd) {
                        pl.pos = p;
                    }
                    events_ref.write().push(MockMcEvent::PlayerMoved {
                        username: uname_rd.clone(),
                        pos: p,
                        yaw: 0.0,
                        pitch: 0.0,
                    });
                } else if pid == schema_clone.c2s_id("player_position_look") && body.len() >= 32 {
                    let x = f64::from_be_bytes(body[0..8].try_into().unwrap());
                    let y = f64::from_be_bytes(body[8..16].try_into().unwrap());
                    let z = f64::from_be_bytes(body[16..24].try_into().unwrap());
                    let yaw = f32::from_be_bytes(body[24..28].try_into().unwrap());
                    let pitch = f32::from_be_bytes(body[28..32].try_into().unwrap());
                    let p = Vec3d::new(x, y, z);
                    if let Some(pl) = players_ref.write().get_mut(&uname_rd) {
                        pl.pos = p;
                        pl.yaw = yaw;
                        pl.pitch = pitch;
                    }
                    events_ref.write().push(MockMcEvent::PlayerMoved {
                        username: uname_rd.clone(),
                        pos: p,
                        yaw,
                        pitch,
                    });
                } else if pid == schema_clone.c2s_id("chat_message") {
                    let mut c_off = 0usize;
                    if let Ok(msg) = read_mc_string(&body, &mut c_off) {
                        events_ref.write().push(MockMcEvent::ChatSent {
                            username: uname_rd.clone(),
                            message: msg,
                        });
                    }
                } else if pid == schema_clone.c2s_id("click_window") && body.len() >= 4 {
                    let window_id = body[0] as i32;
                    let slot = i16::from_be_bytes([body[1], body[2]]);
                    events_ref.write().push(MockMcEvent::ContainerClicked {
                        username: uname_rd.clone(),
                        window_id,
                        slot,
                    });
                }
            }
        });

        let chat_pid = self.schema.s2c_id("chat_message");
        let spawn_pid = self.schema.s2c_id("spawn_object");
        while let Ok(cmd) = cmd_rx.recv().await {
            match cmd {
                MockMcCommand::BroadcastChat { sender, message } => {
                    let mut body = Vec::new();
                    write_mc_string(&mut body, &sender);
                    write_mc_string(&mut body, &message);
                    let pkt = frame_mc_packet(chat_pid, &body, comp_thresh)?;
                    if wr.write_all(&pkt).await.is_err() {
                        break;
                    }
                }
                MockMcCommand::SpawnItemDrop { item_id, count, pos } => {
                    let mut body = Vec::new();
                    write_mc_string(&mut body, &item_id);
                    write_mc_varint(&mut body, count as i32);
                    body.extend_from_slice(&pos.x.to_be_bytes());
                    body.extend_from_slice(&pos.y.to_be_bytes());
                    body.extend_from_slice(&pos.z.to_be_bytes());
                    let pkt = frame_mc_packet(spawn_pid, &body, comp_thresh)?;
                    if wr.write_all(&pkt).await.is_err() {
                        break;
                    }
                }
            }
        }
        read_task.abort();
        Ok(())
    }
}

pub async fn read_framed_mc_packet<R: AsyncReadExt + Unpin>(
    reader: &mut R,
    compression_threshold: Option<usize>,
) -> Result<(i32, Vec<u8>)> {
    let mut none_cipher: Option<crate::codec::AesCfb8Cipher> = None;
    read_framed_mc_packet_enc(reader, compression_threshold, &mut none_cipher).await
}

pub async fn read_framed_mc_packet_enc<R: AsyncReadExt + Unpin>(
    reader: &mut R,
    compression_threshold: Option<usize>,
    dec: &mut Option<crate::codec::AesCfb8Cipher>,
) -> Result<(i32, Vec<u8>)> {
    let mut len_num_read = 0u32;
    let mut frame_len = 0u32;
    loop {
        let mut raw_b = [reader.read_u8().await?];
        if let Some(c) = dec.as_mut() {
            c.decrypt_in_place(&mut raw_b);
        }
        let b = raw_b[0];
        frame_len |= ((b & 0x7F) as u32) << (7 * len_num_read);
        len_num_read += 1;
        if (b & 0x80) == 0 {
            break;
        }
        if len_num_read >= 5 {
            anyhow::bail!("frame length VarInt too long");
        }
    }
    let mut buf = vec![0u8; frame_len as usize];
    reader.read_exact(&mut buf).await?;
    if let Some(c) = dec.as_mut() {
        c.decrypt_in_place(&mut buf);
    }
    decode_mc_packet(&buf, compression_threshold)
}

pub async fn write_framed_mc_packet_enc<W: AsyncWriteExt + Unpin>(
    writer: &mut W,
    packet_id: i32,
    body: &[u8],
    compression_threshold: Option<usize>,
    enc: &mut Option<crate::codec::AesCfb8Cipher>,
) -> Result<()> {
    let mut framed = frame_mc_packet(packet_id, body, compression_threshold)?;
    if let Some(c) = enc.as_mut() {
        c.encrypt_in_place(&mut framed);
    }
    writer.write_all(&framed).await?;
    Ok(())
}

