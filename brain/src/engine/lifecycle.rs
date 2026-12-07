use super::{BrainEngine, ConnectedBotState};
use crate::community::BotPersona;
use crate::roles::BotRoleProfile;
use myriad_wire::{BodyKind, MotorKind, Vec3d, WireMessage};
use tokio::sync::{mpsc, oneshot};

impl BrainEngine {
    pub fn register_bot(
        &self,
        bot_id: String,
        bot_name: String,
        body_kind: BodyKind,
        mc_version: String,
        loader: String,
        role_preset: String,
        tx: mpsc::UnboundedSender<WireMessage>,
    ) {
        if body_kind != BodyKind::HumanClient && body_kind != BodyKind::ServerPlugin {
            self.nlu.write().register_bot_name(&bot_name);
        }
        let persona = BotPersona::for_bot(&bot_name, &role_preset);
        let social = self.social_states.entry(bot_name.clone()).or_default().clone();
        let state = ConnectedBotState {
            bot_id,
            bot_name: bot_name.clone(),
            body_kind,
            mc_version,
            loader,
            dimension: "minecraft:overworld".to_string(),
            pos: Vec3d::new(0.5, 64.0, 0.5),
            vel: Vec3d::new(0.0, 0.0, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            health: 20.0,
            food: 20,
            role: BotRoleProfile::from_preset(&role_preset),
            active_task: None,
            active_priority: 0,
            paused: false,
            slots: Vec::new(),
            active_waypoints: Vec::new(),
            mood: social.mood,
            activity: match body_kind {
                BodyKind::HumanClient => "Player Client".into(),
                BodyKind::ServerPlugin => "Server Coordinator".into(),
                _ => social.activity,
            },
            camera_source: "voxel_pov".into(),
            persona: Some(persona),
        };
        self.bots.insert(bot_name.clone(), state);
        self.bot_senders.insert(bot_name.clone(), tx);
        if body_kind == BodyKind::Protocol {
            self.notify_coordinators_agent(&bot_name, true);
        }
        let _ = self.memory.log_audit(
            &bot_name,
            "bot_connected",
            &format!("Connected via {:?} ({})", body_kind, role_preset),
            Self::now_ms(),
        );
        let _ = self.events_tx.send("bots".to_string());
    }

    pub fn unregister_bot(&self, bot_name: &str) {
        let was_proto = self
            .bots
            .get(bot_name)
            .map(|b| b.body_kind == BodyKind::Protocol)
            .unwrap_or(false);
        self.locks.release_all_for_bot(bot_name);
        self.bot_senders.remove(bot_name);
        if was_proto {
            self.bots.remove(bot_name);
            self.notify_coordinators_agent(bot_name, false);
        }
        let _ = self.events_tx.send("bots".to_string());
    }

    pub fn set_bot_busy(&self, bot_name: &str, task: Option<String>, priority: u8) {
        if let Some(mut bot) = self.bots.get_mut(bot_name) {
            bot.active_task = task.clone();
            bot.active_priority = priority;
            if let Some(ref t) = task {
                bot.activity = t.clone();
            }
        }
        let _ = self.events_tx.send("bots".to_string());
    }

    pub fn stop_bot_tasks(&self, bot_name: Option<&str>) -> Vec<String> {
        let now = Self::now_ms();
        let mut stopped = Vec::new();
        let target_names: Vec<String> = match bot_name.and_then(|n| self.resolve_bot_name(n)) {
            Some(canonical) => vec![canonical],
            None => self
                .bots
                .iter()
                .filter(|b| b.body_kind != BodyKind::HumanClient && b.body_kind != BodyKind::ServerPlugin)
                .map(|b| b.bot_name.clone())
                .collect(),
        };

        for name in target_names {
            self.autonomy_cooldown_until_ms.insert(name.clone(), now + 20_000);
            for mut plan in self.htn_plans.iter_mut() {
                if plan.bot_name.eq_ignore_ascii_case(&name) && plan.status == "running" {
                    plan.status = "completed".into();
                }
            }
            {
                let mut guard = self.contracts.write();
                for c in guard.iter_mut() {
                    if c.assigned_bot
                        .as_deref()
                        .map(|a| a.eq_ignore_ascii_case(&name))
                        .unwrap_or(false)
                        && (c.status == crate::cnp::ContractStatus::Assigned
                            || c.status == crate::cnp::ContractStatus::InProgress
                            || c.status == crate::cnp::ContractStatus::QueuedBusy)
                    {
                        c.status = crate::cnp::ContractStatus::Completed;
                    }
                }
            }
            if let Some(mut bot) = self.bots.get_mut(&name) {
                bot.active_task = None;
                bot.active_priority = 0;
                bot.active_waypoints.clear();
                bot.activity = "Standing by cleanly".into();
                if let Some(tx) = self.bot_senders.get(&name) {
                    let _ = tx.send(WireMessage::SetWaypointPath {
                        path_id: self.next_seq(),
                        dimension: bot.dimension.clone(),
                        nodes: vec![],
                    });
                    let _ = tx.send(WireMessage::MotorCommand {
                        action_id: self.next_seq(),
                        kind: MotorKind::Stop,
                        pos: None,
                        face: None,
                        block_state: None,
                        entity_id: None,
                        hotbar_slot: None,
                        look_yaw: bot.yaw,
                        look_pitch: bot.pitch,
                    });
                }
                stopped.push(name);
            }
        }
        let _ = self.events_tx.send("bots".to_string());
        stopped
    }

    pub fn set_bot_paused(&self, bot_name: &str, paused: bool) {
        if let Some(mut bot) = self.bots.get_mut(bot_name) {
            bot.paused = paused;
            if paused {
                bot.active_waypoints.clear();
                bot.activity = "Paused".into();
                if let Some(tx) = self.bot_senders.get(bot_name) {
                    let _ = tx.send(WireMessage::MotorCommand {
                        action_id: self.next_seq(),
                        kind: MotorKind::Stop,
                        pos: None,
                        face: None,
                        block_state: None,
                        entity_id: None,
                        hotbar_slot: None,
                        look_yaw: bot.yaw,
                        look_pitch: bot.pitch,
                    });
                }
            } else {
                bot.activity = "Ready in community".into();
            }
        }
        let _ = self.events_tx.send("bots".to_string());
    }

    pub fn update_bot_role(&self, bot_name: &str, profile: BotRoleProfile) -> bool {
        if let Some(mut bot) = self.bots.get_mut(bot_name) {
            bot.role = profile;
            let _ = self.events_tx.send("bots".to_string());
            return true;
        }
        false
    }

    pub fn resolve_sender_position(&self, sender: &str, explicit: Option<Vec3d>, dim: &str) -> Vec3d {
        if let Some(pos) = explicit {
            return pos;
        }
        if let Some(pl) = self.player_positions.get(sender) {
            if pl.dimension == dim {
                return pl.pos;
            }
        }
        for pl in self.player_positions.iter() {
            if pl.dimension == dim {
                return pl.pos;
            }
        }
        for b in self.bots.iter() {
            if b.body_kind == BodyKind::HumanClient && b.dimension == dim {
                return b.pos;
            }
        }
        Vec3d::new(10.5, 64.0, 4.5)
    }

    pub fn resolve_bot_name(&self, name_or_id: &str) -> Option<String> {
        if self.bot_senders.contains_key(name_or_id) || self.bots.contains_key(name_or_id) {
            return Some(name_or_id.to_string());
        }
        let lower = name_or_id.to_ascii_lowercase();
        let stripped = lower.strip_prefix("fake-").or_else(|| lower.strip_prefix("bot-"));
        self.bots
            .iter()
            .find(|b| {
                b.bot_id.eq_ignore_ascii_case(name_or_id)
                    || b.bot_name.eq_ignore_ascii_case(name_or_id)
                    || stripped.map(|s| b.bot_name.eq_ignore_ascii_case(s)).unwrap_or(false)
            })
            .map(|b| b.bot_name.clone())
    }

    pub async fn send_universal_command(
        &self,
        bot_name: &str,
        action_kind: &str,
        payload: serde_json::Value,
        wait_ms: u64,
    ) -> anyhow::Result<serde_json::Value> {
        let canonical = self
            .resolve_bot_name(bot_name)
            .ok_or_else(|| anyhow::anyhow!("Bot '{}' is not connected", bot_name))?;
        let tx = self
            .bot_senders
            .get(&canonical)
            .ok_or_else(|| anyhow::anyhow!("Bot '{}' has no active wire channel", canonical))?
            .clone();

        let action_id = self.next_seq();
        let rx_opt = if wait_ms > 0 {
            let (ack_tx, ack_rx) = oneshot::channel();
            self.pending_acks.insert(action_id, ack_tx);
            Some(ack_rx)
        } else {
            None
        };

        tx.send(WireMessage::UniversalCommand {
            action_id,
            action_kind: action_kind.to_string(),
            payload_json: payload.to_string(),
        })
        .map_err(|_| anyhow::anyhow!("Failed sending UniversalCommand to '{}'", canonical))?;

        if let Some(ack_rx) = rx_opt {
            match tokio::time::timeout(std::time::Duration::from_millis(wait_ms), ack_rx).await {
                Ok(Ok(val)) => return Ok(val),
                Ok(Err(_)) | Err(_) => {
                    self.pending_acks.remove(&action_id);
                    return Ok(serde_json::json!({
                        "dispatched": true,
                        "bot": canonical,
                        "action_id": action_id,
                        "action_kind": action_kind,
                        "timed_out": true
                    }));
                }
            }
        }
        Ok(serde_json::json!({
            "dispatched": true,
            "bot": canonical,
            "action_id": action_id,
            "action_kind": action_kind
        }))
    }
}
