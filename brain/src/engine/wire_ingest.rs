use super::{BrainEngine, CachedVideoFrame, PlayerLiveState};
use crate::cnp::{Contract, ContractKind, ContractStatus};
use crate::domains::inventory_qol::{infer_category, infer_mod_id, plan_nested_storage_overflow};
use crate::memory::{DeathBeaconRecord, StorageEntryRecord};
use crate::roles::SkillDomain;
use myriad_nav::BlockProfile;
use myriad_wire::{BlockPos, BodyKind, WireMessage};

impl BrainEngine {
    pub fn notify_coordinators_agent(&self, name: &str, active: bool) {
        let payload = serde_json::json!({ "name": name, "active": active }).to_string();
        for b in self.bots.iter() {
            if b.body_kind == BodyKind::ServerPlugin {
                if let Some(tx) = self.bot_senders.get(&b.bot_name) {
                    let _ = tx.send(WireMessage::UniversalCommand {
                        action_id: self.next_seq(),
                        action_kind: "coordinator.mark_network_agent".into(),
                        payload_json: payload.clone(),
                    });
                }
            }
        }
    }

    pub fn handle_wire_message(&self, bot_name: &str, msg: WireMessage) -> Option<Vec<WireMessage>> {
        match msg {
            WireMessage::BotTelemetry { dimension, pos, vel, yaw, pitch, health, food, .. } => {
                let mut is_human_client = false;
                if let Some(mut bot) = self.bots.get_mut(bot_name) {
                    bot.dimension = dimension.clone();
                    bot.pos = pos;
                    bot.vel = vel;
                    bot.yaw = yaw;
                    bot.pitch = pitch;
                    bot.health = health;
                    bot.food = food;
                    is_human_client = bot.body_kind == BodyKind::HumanClient;
                }
                if is_human_client && dimension != "minecraft:menu" {
                    self.player_positions.insert(
                        bot_name.to_string(),
                        PlayerLiveState {
                            name: bot_name.to_string(),
                            dimension,
                            pos,
                            yaw,
                            pitch,
                            health,
                            food,
                            updated_at_ms: Self::now_ms(),
                        },
                    );
                }
                let _ = self.events_tx.send("telemetry".to_string());
            }
            WireMessage::ChunkSectionDelta { dimension, cx, cy, cz, palette, indices } => {
                self.world.apply_section_delta(&dimension, cx, cy, cz, &palette, &indices);
                let _ = self.events_tx.send("map".to_string());
            }
            WireMessage::BlockUpdate { dimension, pos, block_id, traits, hardness_millis } => {
                let entry = myriad_wire::PaletteEntry { block_id, traits, hardness_millis };
                self.world.set_block(&dimension, pos, BlockProfile::from_palette(&entry));
            }
            WireMessage::BlockStateMap { mc_version, ranges } => {
                myriad_protocol_body::state_registry::apply_block_state_map(&mc_version, &ranges);
                let msg_clone = WireMessage::BlockStateMap { mc_version, ranges };
                for b in self.bots.iter() {
                    if b.body_kind == BodyKind::Protocol {
                        if let Some(tx) = self.bot_senders.get(&b.bot_name) {
                            let _ = tx.send(msg_clone.clone());
                        }
                    }
                }
                let _ = self.events_tx.send("modpack".to_string());
            }
            WireMessage::InventorySnapshot { container_id, container_title, player_slots, container_slots, .. } => {
                self.handle_inventory_snapshot(bot_name, container_id, container_title, player_slots, container_slots);
            }
            WireMessage::RegistryCatalogBatch { items } => {
                self.nlu.write().register_registry_items(&items);
                let _ = self.memory.upsert_modpack_catalog_batch(&items, Self::now_ms());
                let _ = self.events_tx.send("modpack".to_string());
            }
            WireMessage::RecipeBatch { recipes } => {
                self.recipes.write().insert_batch(&recipes);
                let _ = self.memory.upsert_modpack_recipes_batch(&recipes, Self::now_ms());
                let _ = self.events_tx.send("modpack".to_string());
            }
            WireMessage::QuestBookBatch { quests } => {
                *self.quests.write() = quests;
            }
            WireMessage::BotDeathEvent { dimension, pos, cause, .. } => {
                let now = Self::now_ms();
                let _ = self.memory.record_death(&DeathBeaconRecord {
                    bot_name: bot_name.to_string(),
                    dimension: dimension.clone(),
                    pos,
                    cause: cause.clone(),
                    died_at_ms: now,
                    recovered: false,
                });
                self.learning.record_mistake(
                    &self.memory, &self.world, bot_name, &dimension, pos, "survival", "bot_death", &cause, 45.0, now,
                );
                self.neural.record_outcome_reward(bot_name, -1.0, None, &self.memory, now);
                let msg = format!(
                    "[Myriad] {} went down at ({},{},{}) in {} ('{}') - sending rescue.",
                    bot_name, pos.x, pos.y, pos.z, dimension, cause
                );
                self.push_chat("Myriad", &msg, "alert");
                self.deliver_chat_to_world(&msg);
                let _ = self.events_tx.send("learning".to_string());
            }
            WireMessage::ActionAck { action_id, success, reason } => {
                if !success {
                    let now = Self::now_ms();
                    self.neural.record_outcome_reward(bot_name, -0.5, None, &self.memory, now);
                    if let Some(bot) = self.bots.get(bot_name) {
                        self.learning.record_mistake(
                            &self.memory, &self.world, bot_name, &bot.dimension, bot.pos.to_block_pos(),
                            "action", "motor_or_container", reason.as_deref().unwrap_or("action_failed"), 15.0, now,
                        );
                    }
                }
                if let Some((_, ack_tx)) = self.pending_acks.remove(&action_id) {
                    let _ = ack_tx.send(serde_json::json!({ "action_id": action_id, "success": success, "reason": reason }));
                }
                self.maybe_clear_after_ack(bot_name, success);
            }
            WireMessage::UniversalState { bot_id: _, action_id, state_kind, payload_json } => {
                self.handle_universal_state(bot_name, action_id, &state_kind, &payload_json);
            }
            WireMessage::VideoFrame { bot_id, width, height, mime, timestamp_ms, frame_bytes } => {
                let target_canonical = if let Some(entity_key) = bot_id.strip_prefix("entity:") {
                    self.resolve_bot_name(entity_key).unwrap_or_else(|| entity_key.to_string())
                } else {
                    self.resolve_bot_name(&bot_id).unwrap_or_else(|| bot_name.to_string())
                };
                if let Some(mut bot) = self.bots.get_mut(&target_canonical) {
                    bot.camera_source = "opengl_3d".into();
                }
                self.video_frames.insert(target_canonical.clone(), CachedVideoFrame {
                    width, height, mime, timestamp_ms: Self::now_ms().max(timestamp_ms), bytes: frame_bytes,
                });
                let _ = self.events_tx.send(format!("frame:{}", target_canonical));
            }
            WireMessage::Heartbeat { timestamp_ms } => {
                return Some(vec![WireMessage::HeartbeatAck { timestamp_ms }]);
            }
            _ => {}
        }
        None
    }

    fn handle_inventory_snapshot(
        &self,
        bot_name: &str,
        container_id: i32,
        container_title: Option<String>,
        player_slots: Vec<myriad_wire::ItemStackWire>,
        container_slots: Vec<myriad_wire::ItemStackWire>,
    ) {
        let peer_callout = {
            if let Some(mut bot) = self.bots.get_mut(bot_name) {
                bot.slots = player_slots.clone();
                let occupied_main = player_slots.iter().filter(|s| s.count > 0 && s.slot >= 0 && s.slot < 36).count();
                let overflow = plan_nested_storage_overflow(&player_slots);
                if bot.body_kind != BodyKind::HumanClient
                    && bot.body_kind != BodyKind::ServerPlugin
                    && bot.active_task.is_some()
                    && bot.role.preset_name != "courier"
                    && occupied_main >= 36
                    && !overflow.has_nested_container
                {
                    Some((bot.dimension.clone(), bot.pos))
                } else {
                    None
                }
            } else {
                None
            }
        };

        if let Some((dim, bpos)) = peer_callout {
            let already_pending = self.contracts.read().iter().any(|c| {
                matches!(&c.kind, ContractKind::PeerLootHandoff { miner_bot } if miner_bot == bot_name)
                    && c.status != ContractStatus::Completed
            });
            if !already_pending {
                let call_msg = format!(
                    "[{}] My inventory is full at ({:.0},{:.0},{:.0}) - calling a free teammate to grab my haul.",
                    bot_name, bpos.x, bpos.y, bpos.z
                );
                self.push_chat(bot_name, &call_msg, "negotiation");
                let contract = Contract {
                    id: format!("peer-handoff-{}", self.next_seq()),
                    title: format!("Collect mined loot from {}", bot_name),
                    kind: ContractKind::PeerLootHandoff { miner_bot: bot_name.to_string() },
                    required_domain: SkillDomain::Courier,
                    priority: 7,
                    dimension: dim,
                    target_pos: bpos,
                    requester: bot_name.to_string(),
                    preferred_bot: None,
                    requires_inventory_space: true,
                    status: ContractStatus::Open,
                    assigned_bot: None,
                    created_at_ms: Self::now_ms(),
                };
                let outcome = self.dispatch_contract(contract);
                for ann in &outcome.chat_announcements {
                    self.push_chat("Myriad", ann, "negotiation");
                    self.deliver_chat_to_world(ann);
                }
            }
        }
        if container_id != 0 && !container_slots.is_empty() {
            let bot_pos = self.bots.get(bot_name).map(|b| (b.dimension.clone(), b.pos.to_block_pos()))
                .unwrap_or_else(|| ("minecraft:overworld".into(), BlockPos::new(0, 64, 0)));
            let cid = format!("{}:{},{},{}", bot_pos.0, bot_pos.1.x, bot_pos.1.y, bot_pos.1.z);
            let label = container_title.unwrap_or_else(|| "Container".into());
            for s in &container_slots {
                if s.count > 0 && s.item_id != "minecraft:air" {
                    let _ = self.memory.upsert_storage_entry(&StorageEntryRecord {
                        container_id: cid.clone(),
                        container_kind: if label.to_ascii_lowercase().contains("shulker") { "shulker".into() } else { "chest".into() },
                        dimension: bot_pos.0.clone(),
                        pos: bot_pos.1,
                        label: label.clone(),
                        item_id: s.item_id.clone(),
                        count: s.count,
                        category: infer_category(&s.item_id),
                        mod_id: infer_mod_id(&s.item_id),
                        updated_at_ms: Self::now_ms(),
                    });
                }
            }
            let _ = self.events_tx.send("storage".to_string());
        }
    }

    fn maybe_clear_after_ack(&self, bot_name: &str, success: bool) {
        let owns_running_htn = self.htn_plans.iter().any(|p| p.bot_name == bot_name && p.status == "running");
        if success && !owns_running_htn {
            if let Some(mut bot) = self.bots.get_mut(bot_name) {
                bot.active_task = None;
                bot.active_priority = 0;
                bot.active_waypoints.clear();
            }
            let next_queued: Option<Contract> = {
                let mut guard = self.contracts.write();
                for c in guard.iter_mut() {
                    if c.assigned_bot.as_deref() == Some(bot_name)
                        && (c.status == ContractStatus::Assigned || c.status == ContractStatus::InProgress)
                    {
                        c.status = ContractStatus::Completed;
                    }
                }
                guard.iter().position(|c| c.status == ContractStatus::QueuedBusy).map(|pos| guard.remove(pos))
            };
            if let Some(queued) = next_queued {
                let out = self.dispatch_contract(queued);
                for ann in &out.chat_announcements {
                    self.push_chat("Myriad", ann, "negotiation");
                    self.deliver_chat_to_world(ann);
                }
            }
            let _ = self.events_tx.send("contracts".to_string());
        }
    }
}
