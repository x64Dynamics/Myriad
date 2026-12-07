use super::{BrainEngine, PlayerLiveState};
use crate::htn::{build_bot_nav_capabilities, compute_resilient_waypoints_with_caps};
use myriad_nav::BlockProfile;
use myriad_protocol_body::LanWorldEntry;
use myriad_wire::{block_traits, BlockPos, Vec3d, WireMessage};

impl BrainEngine {
    pub(crate) fn handle_universal_state(
        &self,
        bot_name: &str,
        action_id: u64,
        state_kind: &str,
        payload_json: &str,
    ) {
        let parsed: serde_json::Value = serde_json::from_str(payload_json)
            .unwrap_or_else(|_| serde_json::json!({ "raw": payload_json }));
        let now = Self::now_ms();
        match state_kind {
            "server_ready" => {
                let mc_addr = parsed.get("mc_addr").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                let mc_version = parsed.get("mc_version").and_then(|v| v.as_str()).unwrap_or("1.21.1").to_string();
                let auto_spawn = parsed.get("auto_spawn").and_then(|v| v.as_bool()).unwrap_or(true);
                if !mc_addr.is_empty() {
                    *self.active_mc_server.write() = Some((mc_addr.clone(), mc_version.clone()));
                    if auto_spawn && self.autonomous_bot_names().is_empty() {
                        let brain_addr = self.wire_addr_advertised.read().clone();
                        for (bname, brole) in [("Kyro", "miner"), ("Kingo", "scout")] {
                            if self.spawner.spawn_protocol_bot(
                                bname.to_string(),
                                brole.to_string(),
                                mc_addr.clone(),
                                mc_version.clone(),
                                brain_addr.clone(),
                                None,
                            ).is_ok() {
                                self.notify_coordinators_agent(bname, true);
                            }
                        }
                        self.push_chat("Myriad", "[Myriad] Autonomous squad Kyro & Kingo joining world.", "alert");
                    }
                }
            }
            "request_client_join" => {
                let name = parsed.get("name").and_then(|v| v.as_str()).unwrap_or("Kyro").to_string();
                let role = parsed.get("role").and_then(|v| v.as_str()).unwrap_or("miner").to_string();
                let mc_version = parsed.get("mc_version").and_then(|v| v.as_str()).unwrap_or("1.21.1").to_string();
                let mc_addr = parsed.get("mc_addr").and_then(|v| v.as_str()).unwrap_or("127.0.0.1:25565").to_string();
                let brain_addr = self.wire_addr_advertised.read().clone();
                if self.spawner.spawn_protocol_bot(name.clone(), role, mc_addr, mc_version, brain_addr, None).is_ok() {
                    self.notify_coordinators_agent(&name, true);
                    self.push_chat("Myriad", &format!("[Myriad] Autonomous client {} connecting now.", name), "alert");
                }
            }
            "request_client_leave" => {
                if let Some(name) = parsed.get("name").and_then(|v| v.as_str()) {
                    let canonical = self.resolve_bot_name(name).unwrap_or_else(|| name.to_string());
                    let _ = self.spawner.stop_bot(&canonical);
                    self.unregister_bot(&canonical);
                    self.bots.remove(&canonical);
                    self.video_frames.remove(&canonical);
                }
            }
            "player_observation" => {
                if let (Some(player), Some(x), Some(y), Some(z), Some(kind)) = (
                    parsed.get("player").and_then(|v| v.as_str()),
                    parsed.get("x").and_then(|v| v.as_i64()),
                    parsed.get("y").and_then(|v| v.as_i64()),
                    parsed.get("z").and_then(|v| v.as_i64()),
                    parsed.get("kind").and_then(|v| v.as_str()),
                ) {
                    let dim = parsed.get("dimension").and_then(|v| v.as_str()).unwrap_or("minecraft:overworld");
                    let detail = parsed.get("detail").and_then(|v| v.as_str()).unwrap_or("");
                    self.learning.observe_player_event(
                        &self.memory, &self.world, player, dim, BlockPos::new(x as i32, y as i32, z as i32), kind, detail, now,
                    );
                    let _ = self.events_tx.send("learning".to_string());
                }
            }
            "nav_feedback" => {
                let dim = parsed.get("dimension").and_then(|v| v.as_str()).unwrap_or("minecraft:overworld");
                let sx = parsed.get("stuck_x").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                let sy = parsed.get("stuck_y").and_then(|v| v.as_i64()).unwrap_or(64) as i32;
                let sz = parsed.get("stuck_z").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                let tx = parsed.get("target_x").and_then(|v| v.as_i64()).unwrap_or(sx as i64) as i32;
                let ty = parsed.get("target_y").and_then(|v| v.as_i64()).unwrap_or(sy as i64) as i32;
                let tz = parsed.get("target_z").and_then(|v| v.as_i64()).unwrap_or(sz as i64) as i32;
                let reason = parsed.get("reason").and_then(|v| v.as_str()).unwrap_or("waypoint_stalled");
                self.learning.record_mistake(
                    &self.memory, &self.world, bot_name, dim, BlockPos::new(sx, sy, sz),
                    "navigation", &format!("({}, {}, {})", tx, ty, tz), reason, 28.0, now,
                );
                self.neural.record_outcome_reward(bot_name, -0.4, None, &self.memory, now);
                if let Some(bot) = self.bots.get(bot_name).map(|b| b.clone()) {
                    let caps = build_bot_nav_capabilities(&bot, now);
                    let replan = compute_resilient_waypoints_with_caps(
                        &self.world, &bot.dimension, bot.pos, BlockPos::new(tx, ty, tz), 1, &caps,
                    );
                    if !replan.is_empty() {
                        if let Some(sender) = self.bot_senders.get(bot_name) {
                            let _ = sender.send(WireMessage::SetWaypointPath {
                                path_id: self.next_seq(),
                                dimension: bot.dimension.clone(),
                                nodes: replan,
                            });
                        }
                    }
                }
                let _ = self.events_tx.send("learning".to_string());
            }
            "players" => self.ingest_players_payload(&parsed, now),
            "action_result" => {
                if parsed.get("found").and_then(|v| v.as_bool()) == Some(true) {
                    if let (Some(x), Some(y), Some(z), Some(bid)) = (
                        parsed.get("x").and_then(|v| v.as_i64()),
                        parsed.get("y").and_then(|v| v.as_i64()),
                        parsed.get("z").and_then(|v| v.as_i64()),
                        parsed.get("block_id").and_then(|v| v.as_str()),
                    ) {
                        let dim = self.bots.get(bot_name).map(|b| b.dimension.clone()).unwrap_or_else(|| "minecraft:overworld".into());
                        self.world.set_block(&dim, BlockPos::new(x as i32, y as i32, z as i32), BlockProfile {
                            block_id: bid.to_string(),
                            traits: block_traits::SOLID,
                            hardness_millis: 1500,
                            belt_dir: None,
                        });
                    }
                }
            }
            _ => {}
        }

        {
            let mut entry = self.universal_states.entry(bot_name.to_string()).or_default();
            match state_kind {
                "gui" => entry.gui = parsed.clone(),
                "settings" => entry.settings = parsed.clone(),
                "session" => {
                    entry.session = parsed.clone();
                    if let Some(port) = parsed.get("lan_port").or_else(|| parsed.get("port")).and_then(|v| v.as_u64()) {
                        if port > 0 && parsed.get("lan_published").and_then(|v| v.as_bool()).unwrap_or(false) {
                            let motd = parsed.get("lan_motd").and_then(|v| v.as_str()).unwrap_or("Local Myriad LAN").to_string();
                            self.spawner.record_lan_world(LanWorldEntry {
                                motd, address: format!("127.0.0.1:{}", port), port: port as u16, discovered_at_ms: now,
                            });
                        }
                    }
                }
                "worlds" => entry.worlds = parsed.clone(),
                "lan" | "lan_worlds" => {
                    entry.lan_worlds = parsed.clone();
                    let arr_opt = parsed.as_array().or_else(|| parsed.get("servers").and_then(|v| v.as_array()));
                    if let Some(servers) = arr_opt {
                        for s in servers {
                            if let Some(addr) = s.get("address").and_then(|v| v.as_str()) {
                                let motd = s.get("motd").and_then(|v| v.as_str()).unwrap_or(addr);
                                let parsed_port = s.get("port").and_then(|v| v.as_u64()).map(|p| p as u16)
                                    .or_else(|| addr.rsplit_once(':').and_then(|(_, p)| p.parse::<u16>().ok())).unwrap_or(25565);
                                self.spawner.record_lan_world(LanWorldEntry {
                                    motd: motd.to_string(), address: addr.to_string(), port: parsed_port, discovered_at_ms: now,
                                });
                            }
                        }
                    }
                }
                _ => entry.last_result = parsed.clone(),
            }
            if action_id != 0 && !matches!(state_kind, "gui" | "settings" | "session" | "worlds" | "lan" | "lan_worlds" | "players") {
                entry.last_result = parsed.clone();
            }
            entry.updated_at_ms = now;
        }
        if action_id != 0 {
            if let Some((_, ack_tx)) = self.pending_acks.remove(&action_id) {
                let _ = ack_tx.send(parsed);
            }
        }
        let _ = self.events_tx.send(format!("universal:{}", bot_name));
    }

    fn ingest_players_payload(&self, parsed: &serde_json::Value, now: u64) {
        if let Some(players) = parsed.get("players").and_then(|v| v.as_array()) {
            for p in players {
                if let Some(name) = p.get("name").and_then(|v| v.as_str()) {
                    let dim = p.get("dimension").and_then(|v| v.as_str()).unwrap_or("minecraft:overworld").to_string();
                    let pos = Vec3d::new(
                        p.get("x").and_then(|v| v.as_f64()).unwrap_or(0.5),
                        p.get("y").and_then(|v| v.as_f64()).unwrap_or(64.0),
                        p.get("z").and_then(|v| v.as_f64()).unwrap_or(0.5),
                    );
                    let moved_far = self.player_positions.get(name).map(|prev| {
                        let pb = prev.pos.to_block_pos();
                        let cb = pos.to_block_pos();
                        (cb.x - pb.x).abs() + (cb.z - pb.z).abs() >= 2
                    }).unwrap_or(false);
                    if moved_far {
                        self.learning.observe_player_event(&self.memory, &self.world, name, &dim, pos.to_block_pos(), "trail", "player_walk", now);
                    }
                    self.player_positions.insert(name.to_string(), PlayerLiveState {
                        name: name.to_string(),
                        dimension: dim,
                        pos,
                        yaw: p.get("yaw").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                        pitch: p.get("pitch").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                        health: p.get("health").and_then(|v| v.as_f64()).unwrap_or(20.0) as f32,
                        food: p.get("food").and_then(|v| v.as_u64()).unwrap_or(20) as u16,
                        updated_at_ms: now,
                    });
                }
            }
        }
        let mut env = self.world_env.write();
        if let Some(t) = parsed.get("world_time").and_then(|v| v.as_i64()) { env.world_time = t; }
        if let Some(day) = parsed.get("is_day").and_then(|v| v.as_bool()) { env.is_day = day; }
        if let Some(rain) = parsed.get("raining").and_then(|v| v.as_bool()) { env.raining = rain; }
    }
}
