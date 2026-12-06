use crate::bridges::llm_client::{IntentFallbackRequest, LlmSidecarClient};
use crate::bridges::messaging::{AlertMessage, MessagingBridge};
use crate::cnp::{
    run_contract_negotiation, BotBidSnapshot, Contract, ContractKind, ContractStatus,
    NegotiationOutcome,
};
use crate::domains::inventory_qol::{infer_category, infer_mod_id, plan_nested_storage_overflow};
use crate::htn::{step_htn_plan, HtnPlan};
use crate::locks::ResourceLockManager;
use crate::memory::{
    DeathBeaconRecord, MemoryStore, PendingApprovalRecord, StockRuleRecord, StorageEntryRecord,
    ZoneRecord,
};
use crate::modpack::autopilot::IdleAutopilot;
use crate::modpack::recipe_graph::RecipeGraph;
use crate::modpack::strategy::{ModpackStateSnapshot, RankedStrategy, StrategyEvaluator};
use crate::nlu::{IntentKind, OfflineNlu, ParsedIntent};
use crate::roles::{BotRoleProfile, SkillDomain};
use crate::safety::{SafetyConfig, SafetyVerdict};
use crate::spawner::BotSpawner;
use dashmap::DashMap;
use myriad_nav::{plan_path, GoalBlock, GoalNear, NavCapabilities, NavPlanConfig, ProtectedZone, VoxelWorldCache};
use myriad_protocol_body::LanWorldEntry;
use myriad_wire::{
    BlockPos, BodyKind, HudZoneWire, ItemStackWire, QuestEntryWire, Vec3d, WaypointNode,
    WireMessage,
};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::{broadcast, mpsc, oneshot};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectedBotState {
    pub bot_id: String,
    pub bot_name: String,
    pub body_kind: BodyKind,
    pub mc_version: String,
    pub loader: String,
    pub dimension: String,
    pub pos: Vec3d,
    pub vel: Vec3d,
    pub yaw: f32,
    pub pitch: f32,
    pub health: f32,
    pub food: u16,
    pub role: BotRoleProfile,
    pub active_task: Option<String>,
    pub active_priority: u8,
    pub paused: bool,
    pub slots: Vec<ItemStackWire>,
    pub active_waypoints: Vec<WaypointNode>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UniversalBotStateSnapshot {
    pub gui: serde_json::Value,
    pub settings: serde_json::Value,
    pub session: serde_json::Value,
    pub worlds: serde_json::Value,
    pub lan_worlds: serde_json::Value,
    pub last_result: serde_json::Value,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone)]
pub struct CachedVideoFrame {
    pub width: u16,
    pub height: u16,
    pub mime: String,
    pub timestamp_ms: u64,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatFeedEntry {
    pub id: u64,
    pub sender: String,
    pub text: String,
    pub kind: String, // "player", "bot", "negotiation", "alert"
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardSnapshot {
    pub bots: Vec<ConnectedBotState>,
    pub contracts: Vec<Contract>,
    pub chat: Vec<ChatFeedEntry>,
    pub zones: Vec<ZoneRecord>,
    pub storage: Vec<StorageEntryRecord>,
    pub stock_rules: Vec<StockRuleRecord>,
    pub recipe_count: usize,
    pub loaded_sections: usize,
    pub autonomy_profile: String,
    pub lan_worlds: Vec<LanWorldEntry>,
    pub htn_plans: Vec<HtnPlan>,
    pub pending_approvals: Vec<PendingApprovalRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandResponse {
    pub intent: ParsedIntent,
    pub negotiation: Option<NegotiationOutcome>,
    pub ranked_strategies: Vec<RankedStrategy>,
    pub replies: Vec<String>,
}

pub struct BrainEngine {
    pub world: VoxelWorldCache,
    pub memory: MemoryStore,
    pub nlu: RwLock<OfflineNlu>,
    pub recipes: RwLock<RecipeGraph>,
    pub quests: RwLock<Vec<QuestEntryWire>>,
    pub modpack_state: RwLock<ModpackStateSnapshot>,
    pub locks: ResourceLockManager,
    pub safety: RwLock<SafetyConfig>,
    pub bots: DashMap<String, ConnectedBotState>,
    pub bot_senders: DashMap<String, mpsc::UnboundedSender<WireMessage>>,
    pub universal_states: DashMap<String, UniversalBotStateSnapshot>,
    pub video_frames: DashMap<String, CachedVideoFrame>,
    pub pending_acks: DashMap<u64, oneshot::Sender<serde_json::Value>>,
    pub htn_plans: DashMap<String, HtnPlan>,
    pub pending_approvals: DashMap<String, PendingApprovalRecord>,
    pub messaging_bridges: RwLock<Vec<Arc<dyn MessagingBridge>>>,
    pub spawner: Arc<BotSpawner>,
    pub wire_addr_advertised: RwLock<String>,
    pub contracts: RwLock<Vec<Contract>>,
    pub chat_feed: RwLock<Vec<ChatFeedEntry>>,
    pub sync_root: PathBuf,
    pub llm_sidecar: RwLock<Option<LlmSidecarClient>>,
    pub events_tx: broadcast::Sender<String>,
    next_id: AtomicU64,
}

impl BrainEngine {
    pub fn new_in_memory() -> anyhow::Result<Arc<Self>> {
        let mem = MemoryStore::open_in_memory()?;
        Ok(Self::from_memory(mem, PathBuf::from("./data/sync")))
    }

    pub fn open(db_path: &std::path::Path, sync_root: PathBuf) -> anyhow::Result<Arc<Self>> {
        let mem = MemoryStore::open(db_path)?;
        Ok(Self::from_memory(mem, sync_root))
    }

    fn from_memory(memory: MemoryStore, sync_root: PathBuf) -> Arc<Self> {
        let (events_tx, _) = broadcast::channel(256);
        let engine = Arc::new(Self {
            world: VoxelWorldCache::new(),
            memory,
            nlu: RwLock::new(OfflineNlu::default()),
            recipes: RwLock::new(RecipeGraph::new()),
            quests: RwLock::new(Vec::new()),
            modpack_state: RwLock::new(ModpackStateSnapshot::default()),
            locks: ResourceLockManager::default(),
            safety: RwLock::new(SafetyConfig::default()),
            bots: DashMap::new(),
            bot_senders: DashMap::new(),
            universal_states: DashMap::new(),
            video_frames: DashMap::new(),
            pending_acks: DashMap::new(),
            htn_plans: DashMap::new(),
            pending_approvals: DashMap::new(),
            messaging_bridges: RwLock::new(Vec::new()),
            spawner: Arc::new(BotSpawner::default()),
            wire_addr_advertised: RwLock::new("127.0.0.1:9400".to_string()),
            contracts: RwLock::new(Vec::new()),
            chat_feed: RwLock::new(Vec::new()),
            sync_root,
            llm_sidecar: RwLock::new(None),
            events_tx,
            next_id: AtomicU64::new(1),
        });

        // Reload protected zones from SQLite into VoxelWorldCache
        if let Ok(zones) = engine.memory.list_zones() {
            for z in zones {
                if z.kind == "protected" {
                    engine.world.add_protected_zone(ProtectedZone {
                        name: z.name,
                        dim: z.dimension,
                        min: z.min,
                        max: z.max,
                    });
                }
            }
        }
        // Reload active multi-stage HTN plans & pending safety approvals across restarts
        if let Ok(plan_jsons) = engine.memory.list_active_htn_plans() {
            for pj in plan_jsons {
                if let Ok(plan) = serde_json::from_str::<HtnPlan>(&pj) {
                    engine.htn_plans.insert(plan.plan_id.clone(), plan);
                }
            }
        }
        if let Ok(approvals) = engine.memory.list_pending_approvals() {
            for ap in approvals {
                engine.pending_approvals.insert(ap.approval_id.clone(), ap);
            }
        }
        engine
    }

    pub fn add_messaging_bridge(&self, bridge: Arc<dyn MessagingBridge>) {
        self.messaging_bridges.write().push(bridge);
    }

    pub fn set_llm_sidecar(&self, url: Option<String>) {
        *self.llm_sidecar.write() = url.map(LlmSidecarClient::new);
    }

    pub fn set_wire_addr(&self, addr: &str) {
        *self.wire_addr_advertised.write() = addr.to_string();
    }

    pub fn now_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    fn next_seq(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    pub fn push_chat(&self, sender: &str, text: &str, kind: &str) {
        let entry = ChatFeedEntry {
            id: self.next_seq(),
            sender: sender.to_string(),
            text: text.to_string(),
            kind: kind.to_string(),
            timestamp_ms: Self::now_ms(),
        };
        let mut guard = self.chat_feed.write();
        guard.push(entry);
        if guard.len() > 200 {
            let drain = guard.len() - 200;
            guard.drain(0..drain);
        }
        let _ = self.events_tx.send("chat".to_string());
    }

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
        self.nlu.write().register_bot_name(&bot_name);
        let state = ConnectedBotState {
            bot_id: bot_id.clone(),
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
        };
        self.bots.insert(bot_name.clone(), state);
        self.bot_senders.insert(bot_name.clone(), tx);
        let _ = self.memory.log_audit(
            &bot_name,
            "bot_connected",
            &format!("Connected via {:?} ({})", body_kind, role_preset),
            Self::now_ms(),
        );
        let _ = self.events_tx.send("bots".to_string());
    }

    pub fn unregister_bot(&self, bot_name: &str) {
        self.locks.release_all_for_bot(bot_name);
        self.bot_senders.remove(bot_name);
        let _ = self.events_tx.send("bots".to_string());
    }

    pub fn set_bot_busy(&self, bot_name: &str, task: Option<String>, priority: u8) {
        if let Some(mut bot) = self.bots.get_mut(bot_name) {
            bot.active_task = task;
            bot.active_priority = priority;
        }
        let _ = self.events_tx.send("bots".to_string());
    }

    pub fn set_bot_paused(&self, bot_name: &str, paused: bool) {
        if let Some(mut bot) = self.bots.get_mut(bot_name) {
            bot.paused = paused;
            if paused {
                bot.active_waypoints.clear();
                if let Some(tx) = self.bot_senders.get(bot_name) {
                    let _ = tx.send(WireMessage::MotorCommand {
                        action_id: self.next_seq(),
                        kind: myriad_wire::MotorKind::Stop,
                        pos: None,
                        face: None,
                        block_state: None,
                        entity_id: None,
                        hotbar_slot: None,
                        look_yaw: bot.yaw,
                        look_pitch: bot.pitch,
                    });
                }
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

    pub fn handle_wire_message(&self, bot_name: &str, msg: WireMessage) -> Option<Vec<WireMessage>> {
        match msg {
            WireMessage::BotTelemetry {
                dimension,
                pos,
                vel,
                yaw,
                pitch,
                health,
                food,
                active_task,
                ..
            } => {
                if let Some(mut bot) = self.bots.get_mut(bot_name) {
                    bot.dimension = dimension;
                    bot.pos = pos;
                    bot.vel = vel;
                    bot.yaw = yaw;
                    bot.pitch = pitch;
                    bot.health = health;
                    bot.food = food;
                    if active_task.is_some() {
                        bot.active_task = active_task;
                    }
                }
                let _ = self.events_tx.send("telemetry".to_string());
            }
            WireMessage::ChunkSectionDelta {
                dimension,
                cx,
                cy,
                cz,
                palette,
                indices,
            } => {
                self.world
                    .apply_section_delta(&dimension, cx, cy, cz, &palette, &indices);
                let _ = self.events_tx.send("map".to_string());
            }
            WireMessage::BlockUpdate {
                dimension,
                pos,
                block_id,
                traits,
                hardness_millis,
            } => {
                let entry = myriad_wire::PaletteEntry {
                    block_id,
                    traits,
                    hardness_millis,
                };
                self.world.set_block(
                    &dimension,
                    pos,
                    myriad_nav::BlockProfile::from_palette(&entry),
                );
            }
            WireMessage::InventorySnapshot {
                container_id,
                container_title,
                player_slots,
                container_slots,
                ..
            } => {
                let peer_callout = {
                    if let Some(mut bot) = self.bots.get_mut(bot_name) {
                        bot.slots = player_slots.clone();
                        let occupied_main = player_slots
                            .iter()
                            .filter(|s| s.count > 0 && s.slot >= 0 && s.slot < 36)
                            .count();
                        let overflow = plan_nested_storage_overflow(&player_slots);
                        if bot.active_task.is_some()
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
                            "[{}] My inventory is full at ({:.0},{:.0},{:.0}) — calling a free teammate to grab my haul!",
                            bot_name, bpos.x, bpos.y, bpos.z
                        );
                        self.push_chat(bot_name, &call_msg, "negotiation");
                        let contract = Contract {
                            id: format!("peer-handoff-{}", self.next_seq()),
                            title: format!("Collect mined loot from {}", bot_name),
                            kind: ContractKind::PeerLootHandoff {
                                miner_bot: bot_name.to_string(),
                            },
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
                            for sender_tx in self.bot_senders.iter() {
                                if ann.starts_with(&format!("[{}]", sender_tx.key())) {
                                    let _ = sender_tx.value().send(WireMessage::SendChatOut {
                                        message: ann.clone(),
                                    });
                                }
                            }
                        }
                    }
                }
                // Index opened chest/container automatically into SQLite Storage Index
                if container_id != 0 && !container_slots.is_empty() {
                    let bot_pos = self
                        .bots
                        .get(bot_name)
                        .map(|b| (b.dimension.clone(), b.pos.to_block_pos()))
                        .unwrap_or_else(|| ("minecraft:overworld".into(), BlockPos::new(0, 64, 0)));
                    let cid = format!("{}:{},{},{}", bot_pos.0, bot_pos.1.x, bot_pos.1.y, bot_pos.1.z);
                    let label = container_title.unwrap_or_else(|| "Container".into());
                    for s in &container_slots {
                        if s.count > 0 && s.item_id != "minecraft:air" {
                            let _ = self.memory.upsert_storage_entry(&StorageEntryRecord {
                                container_id: cid.clone(),
                                container_kind: if label.to_ascii_lowercase().contains("shulker") {
                                    "shulker".into()
                                } else {
                                    "chest".into()
                                },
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
            WireMessage::RegistryCatalogBatch { items } => {
                self.nlu.write().register_registry_items(&items);
            }
            WireMessage::RecipeBatch { recipes } => {
                self.recipes.write().insert_batch(&recipes);
            }
            WireMessage::QuestBookBatch { quests } => {
                *self.quests.write() = quests;
            }
            WireMessage::BotDeathEvent {
                dimension,
                pos,
                cause,
                ..
            } => {
                let now = Self::now_ms();
                let _ = self.memory.record_death(&DeathBeaconRecord {
                    bot_name: bot_name.to_string(),
                    dimension: dimension.clone(),
                    pos,
                    cause: cause.clone(),
                    died_at_ms: now,
                    recovered: false,
                });
                self.push_chat(
                    "Myriad",
                    &format!(
                        "ALERT: {} died at ({},{},{}) in {} due to '{}' — dispatching rescue!",
                        bot_name, pos.x, pos.y, pos.z, dimension, cause
                    ),
                    "alert",
                );
            }
            WireMessage::ActionAck { action_id, success, reason } => {
                if let Some((_, ack_tx)) = self.pending_acks.remove(&action_id) {
                    let _ = ack_tx.send(serde_json::json!({
                        "action_id": action_id,
                        "success": success,
                        "reason": reason,
                    }));
                }
                if success {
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
                        if let Some(pos) = guard.iter().position(|c| c.status == ContractStatus::QueuedBusy) {
                            Some(guard.remove(pos))
                        } else {
                            None
                        }
                    };
                    if let Some(queued) = next_queued {
                        let out = self.dispatch_contract(queued);
                        for ann in &out.chat_announcements {
                            self.push_chat("Myriad", ann, "negotiation");
                            for sender_tx in self.bot_senders.iter() {
                                if ann.starts_with(&format!("[{}]", sender_tx.key())) {
                                    let _ = sender_tx.value().send(WireMessage::SendChatOut {
                                        message: ann.clone(),
                                    });
                                }
                            }
                        }
                    }
                    let _ = self.events_tx.send("contracts".to_string());
                }
            }
            WireMessage::UniversalState {
                bot_id: _,
                action_id,
                state_kind,
                payload_json,
            } => {
                let parsed: serde_json::Value = serde_json::from_str(&payload_json)
                    .unwrap_or_else(|_| serde_json::json!({ "raw": payload_json }));
                let now = Self::now_ms();
                {
                    let mut entry = self.universal_states.entry(bot_name.to_string()).or_default();
                    match state_kind.as_str() {
                        "gui" => entry.gui = parsed.clone(),
                        "settings" => entry.settings = parsed.clone(),
                        "session" => {
                            entry.session = parsed.clone();
                            if let Some(port) = parsed
                                .get("lan_port")
                                .or_else(|| parsed.get("port"))
                                .and_then(|v| v.as_u64())
                            {
                                if port > 0 && parsed.get("lan_published").and_then(|v| v.as_bool()).unwrap_or(false) {
                                    let motd = parsed
                                        .get("lan_motd")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("Local Myriad LAN")
                                        .to_string();
                                    self.spawner.record_lan_world(LanWorldEntry {
                                        motd,
                                        address: format!("127.0.0.1:{}", port),
                                        port: port as u16,
                                        discovered_at_ms: now,
                                    });
                                }
                            }
                        }
                        "worlds" => entry.worlds = parsed.clone(),
                        "lan" | "lan_worlds" => {
                            entry.lan_worlds = parsed.clone();
                            let arr_opt = parsed
                                .as_array()
                                .or_else(|| parsed.get("servers").and_then(|v| v.as_array()));
                            if let Some(servers) = arr_opt {
                                for s in servers {
                                    if let Some(addr) = s.get("address").and_then(|v| v.as_str()) {
                                        let motd = s.get("motd").and_then(|v| v.as_str()).unwrap_or(addr);
                                        let parsed_port = s
                                            .get("port")
                                            .and_then(|v| v.as_u64())
                                            .map(|p| p as u16)
                                            .or_else(|| addr.rsplit_once(':').and_then(|(_, p)| p.parse::<u16>().ok()))
                                            .unwrap_or(25565);
                                        self.spawner.record_lan_world(LanWorldEntry {
                                            motd: motd.to_string(),
                                            address: addr.to_string(),
                                            port: parsed_port,
                                            discovered_at_ms: now,
                                        });
                                    }
                                }
                            }
                        }
                        _ => entry.last_result = parsed.clone(),
                    }
                    if action_id != 0 && !matches!(state_kind.as_str(), "gui" | "settings" | "session" | "worlds" | "lan" | "lan_worlds") {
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
            WireMessage::VideoFrame {
                bot_id: _,
                width,
                height,
                mime,
                timestamp_ms,
                frame_bytes,
            } => {
                self.video_frames.insert(
                    bot_name.to_string(),
                    CachedVideoFrame {
                        width,
                        height,
                        mime,
                        timestamp_ms,
                        bytes: frame_bytes,
                    },
                );
                let _ = self.events_tx.send(format!("frame:{}", bot_name));
            }
            WireMessage::Heartbeat { timestamp_ms } => {
                return Some(vec![WireMessage::HeartbeatAck { timestamp_ms }]);
            }
            _ => {}
        }
        None
    }

    pub async fn process_command(
        &self,
        sender: &str,
        text: &str,
        sender_pos: Option<Vec3d>,
        dimension: &str,
    ) -> CommandResponse {
        self.push_chat(sender, text, "player");

        let mut parsed = self.nlu.read().parse(text);
        if parsed.confidence < 0.40 {
            let sidecar = self.llm_sidecar.read().clone();
            if let Some(client) = sidecar {
                let available_bots: Vec<String> =
                    self.bots.iter().map(|b| b.bot_name.clone()).collect();
                if let Ok(fallback) = client
                    .intent_fallback(&IntentFallbackRequest {
                        text: text.to_string(),
                        available_bots,
                        sample_items: vec!["minecraft:iron_ingot".into(), "minecraft:torch".into()],
                    })
                    .await
                {
                    if let Some(mapped) = map_llm_intent(&fallback.intent_type, fallback.item.clone(), fallback.qty) {
                        parsed.intent = mapped;
                        parsed.confidence = 0.78;
                        parsed.target_bot = fallback.target_bot.or(parsed.target_bot);
                    }
                }
            }
        }

        let _ = self.memory.record_nlu_trace(
            text,
            &format!("{:?}", parsed.intent),
            parsed.target_bot.as_deref(),
            parsed.confidence,
            Self::now_ms(),
        );

        let mut replies = Vec::new();
        let mut negotiation = None;
        let mut ranked_strategies = Vec::new();

        match &parsed.intent {
            IntentKind::StatusReport => {
                for b in self.bots.iter() {
                    let msg = format!(
                        "[{}] pos=({:.0},{:.0},{:.0}) hp={:.0} role={} task={}",
                        b.bot_name,
                        b.pos.x,
                        b.pos.y,
                        b.pos.z,
                        b.health,
                        b.role.preset_name,
                        b.active_task.as_deref().unwrap_or("idle")
                    );
                    replies.push(msg);
                }
            }
            IntentKind::PauseBot => {
                if let Some(ref target) = parsed.target_bot {
                    self.set_bot_paused(target, true);
                    replies.push(format!("[{}] Paused.", target));
                } else {
                    let names: Vec<String> = self.bots.iter().map(|b| b.bot_name.clone()).collect();
                    for n in names {
                        self.set_bot_paused(&n, true);
                    }
                    replies.push("[Myriad] Paused all connected bots.".into());
                }
            }
            IntentKind::ResumeBot => {
                if let Some(ref target) = parsed.target_bot {
                    self.set_bot_paused(target, false);
                    replies.push(format!("[{}] Resumed.", target));
                } else {
                    let names: Vec<String> = self.bots.iter().map(|b| b.bot_name.clone()).collect();
                    for n in names {
                        self.set_bot_paused(&n, false);
                    }
                    replies.push("[Myriad] Resumed all connected bots.".into());
                }
            }
            IntentKind::CompareStrategies { item } => {
                let state = self.modpack_state.read().clone();
                ranked_strategies = StrategyEvaluator::evaluate(item, 128, &state);
                for r in ranked_strategies.iter().take(4) {
                    replies.push(r.summary.clone());
                }
            }
            IntentKind::MaintainStock { item, qty } => {
                let _ = self.memory.upsert_stock_rule(&StockRuleRecord {
                    item_id: item.clone(),
                    target_qty: *qty,
                    priority: 4,
                    is_player_kit: false,
                });
                replies.push(format!(
                    "[Myriad] Added stock threshold: keep {}x {} buffered at base.",
                    qty, item
                ));
            }
            IntentKind::ApproveAction {
                approval_id,
                approved,
            } => {
                if approval_id == "all" {
                    let ids: Vec<String> = self
                        .pending_approvals
                        .iter()
                        .filter(|e| e.status == "pending")
                        .map(|e| e.approval_id.clone())
                        .collect();
                    if ids.is_empty() {
                        replies.push("[Safety Gate] No pending approvals in queue.".into());
                    } else {
                        for aid in ids {
                            match self.resolve_approval(&aid, *approved, sender) {
                                Ok(msg) => replies.push(msg),
                                Err(e) => replies.push(format!("[Safety Gate] {e}")),
                            }
                        }
                    }
                } else {
                    match self.resolve_approval(approval_id, *approved, sender) {
                        Ok(msg) => replies.push(msg),
                        Err(e) => replies.push(format!("[Safety Gate] {e}")),
                    }
                }
            }
            IntentKind::Greeting => {
                let speaker = parsed.target_bot.clone().or_else(|| {
                    self.bots
                        .iter()
                        .find(|b| {
                            b.body_kind != BodyKind::HumanClient
                                && b.body_kind != BodyKind::ServerPlugin
                        })
                        .map(|b| b.bot_name.clone())
                });
                if let Some(bot_name) = speaker {
                    replies.push(format!(
                        "[{}] Hey {}! I'm online — tell me to 'come here', 'follow me', 'mine iron', 'sort chests', or 'my inventory is full'.",
                        bot_name, sender
                    ));
                } else {
                    replies.push(format!(
                        "[Myriad] Hey {}! Spawn a bot with /myriad spawn Kyro, then tell it what to do.",
                        sender
                    ));
                }
            }
            IntentKind::HelpOrUnknown { raw } => {
                replies.push(format!(
                    "[Myriad] Didn't match a deterministic command for '{}' (connect optional llm/ sidecar or try 'sort base chests', 'my inventory is full', 'compare strategies for iron').",
                    raw
                ));
            }
            _ => {
                if let Some(mut contract) = self.contract_from_intent(sender, &parsed, sender_pos, dimension) {
                    // Check rare item safety approval gate for rare crafts / builds
                    let safety_gate = if let IntentKind::CraftItem { item, qty } = &parsed.intent {
                        match self.safety.read().check_material_spend(item, *qty, false) {
                            SafetyVerdict::RequiresPlayerApproval(reason) => {
                                Some((item.clone(), *qty, reason))
                            }
                            _ => None,
                        }
                    } else {
                        None
                    };
                    if let Some((item_id, qty, reason)) = safety_gate {
                        contract.status = ContractStatus::BlockedSafety;
                        let aid = format!("apr-{}", self.next_seq());
                        let rec = PendingApprovalRecord {
                            approval_id: aid.clone(),
                            requester: sender.to_string(),
                            action_summary: contract.title.clone(),
                            item_id,
                            qty,
                            contract_json: serde_json::to_string(&contract).unwrap_or_default(),
                            status: "pending".into(),
                            created_at_ms: Self::now_ms(),
                        };
                        let _ = self.memory.upsert_pending_approval(&rec);
                        self.pending_approvals.insert(aid.clone(), rec.clone());
                        self.contracts.write().push(contract);
                        let bridges = self.messaging_bridges.read().clone();
                        if !bridges.is_empty() {
                            let alert = AlertMessage {
                                severity: "warning".into(),
                                title: format!("Safety Approval Required ({})", aid),
                                body: format!("{}\nReply 'approve {}' or click Approve in Dashboard.", reason, aid),
                            };
                            tokio::spawn(async move {
                                for br in bridges {
                                    let _ = br.send_alert(&alert).await;
                                }
                            });
                        }
                        replies.push(format!(
                            "[Safety Gate] Approval #{} required: {}. Click Approve on Dashboard or send 'approve {}'.",
                            aid, reason, aid
                        ));
                        let _ = self.events_tx.send("approvals".to_string());
                    } else {
                        let outcome = self.dispatch_contract(contract);
                        for ann in &outcome.chat_announcements {
                            replies.push(ann.clone());
                        }
                        negotiation = Some(outcome);
                    }
                }
            }
        }

        for r in &replies {
            self.push_chat("Myriad", r, "negotiation");
            let mut routed = false;
            for sender_tx in self.bot_senders.iter() {
                if r.starts_with(&format!("[{}]", sender_tx.key())) {
                    let _ = sender_tx.value().send(WireMessage::SendChatOut {
                        message: r.clone(),
                    });
                    routed = true;
                }
            }
            if !routed {
                for b in self.bots.iter() {
                    if b.body_kind == BodyKind::ServerPlugin || b.body_kind == BodyKind::HumanClient {
                        if let Some(tx) = self.bot_senders.get(&b.bot_name) {
                            let _ = tx.send(WireMessage::SendChatOut {
                                message: r.clone(),
                            });
                        }
                    }
                }
            }
        }

        CommandResponse {
            intent: parsed,
            negotiation,
            ranked_strategies,
            replies,
        }
    }

    pub fn resolve_approval(&self, approval_id: &str, approved: bool, actor: &str) -> anyhow::Result<String> {
        let mut entry = self
            .pending_approvals
            .get_mut(approval_id)
            .ok_or_else(|| anyhow::anyhow!("Unknown approval id '{}'", approval_id))?;
        if entry.status != "pending" {
            return Ok(format!(
                "[Safety Gate] Approval #{} already resolved as '{}'.",
                approval_id, entry.status
            ));
        }
        let next_status = if approved { "approved" } else { "denied" };
        entry.status = next_status.to_string();
        let summary = entry.action_summary.clone();
        let contract_json = entry.contract_json.clone();
        drop(entry);

        let _ = self.memory.resolve_pending_approval_db(approval_id, next_status);
        let _ = self.memory.log_audit(actor, "safety_approval", &format!("{}: {}", approval_id, next_status), Self::now_ms());

        let msg = if approved {
            if let Ok(mut contract) = serde_json::from_str::<Contract>(&contract_json) {
                contract.status = ContractStatus::Open;
                let out = self.dispatch_contract(contract);
                format!(
                    "[Safety Gate] Approved #{} ('{}') by {} -> dispatched (winner: {}).",
                    approval_id,
                    summary,
                    actor,
                    out.winner.as_deref().unwrap_or("queued")
                )
            } else {
                format!("[Safety Gate] Approved #{} ('{}') by {}.", approval_id, summary, actor)
            }
        } else {
            format!("[Safety Gate] Denied #{} ('{}') by {}.", approval_id, summary, actor)
        };
        self.push_chat("Myriad", &msg, "alert");
        let _ = self.events_tx.send("approvals".to_string());
        Ok(msg)
    }

    pub fn dispatch_contract(&self, mut contract: Contract) -> NegotiationOutcome {
        let snapshots: Vec<BotBidSnapshot> = self
            .bots
            .iter()
            .filter(|b| {
                b.body_kind != BodyKind::HumanClient
                    && b.body_kind != BodyKind::ServerPlugin
                    && self.bot_senders.contains_key(&b.bot_name)
            })
            .map(|b| BotBidSnapshot {
                bot_id: b.bot_id.clone(),
                bot_name: b.bot_name.clone(),
                dimension: b.dimension.clone(),
                pos: b.pos,
                profile: b.role.clone(),
                active_task: b.active_task.clone(),
                active_priority: b.active_priority,
                paused: b.paused,
                slots: b.slots.clone(),
            })
            .collect();

        let outcome = run_contract_negotiation(&snapshots, &contract);
        if let Some(ref winner_name) = outcome.winner {
            contract.status = ContractStatus::Assigned;
            contract.assigned_bot = Some(winner_name.clone());

            let base_chest = self
                .memory
                .search_storage("")
                .ok()
                .and_then(|v| v.first().map(|s| s.pos));

            // Plan 3D MyriadNav path, compile persistent multi-stage HtnPlan, & stream waypoints to winner bot
            if let Some(mut bot) = self.bots.get_mut(winner_name) {
                bot.active_task = Some(contract.title.clone());
                bot.active_priority = contract.priority;

                let start_block = bot.pos.to_block_pos();
                let target_block = contract.target_pos.to_block_pos();
                let goal: Box<dyn myriad_nav::Goal> = if contract.requires_inventory_space {
                    Box::new(GoalNear::new(contract.dimension.clone(), target_block, 2))
                } else {
                    Box::new(GoalBlock::new(contract.dimension.clone(), target_block))
                };
                let caps = NavCapabilities {
                    bot_id: bot.bot_id.clone(),
                    now_ms: Self::now_ms(),
                    ..Default::default()
                };
                let plan = plan_path(
                    &self.world,
                    &bot.dimension,
                    start_block,
                    goal.as_ref(),
                    &caps,
                    &NavPlanConfig::default(),
                );
                bot.active_waypoints = plan.waypoints.clone();

                let htn = HtnPlan::compile_from_contract(&contract, &bot, base_chest, Self::now_ms());
                if let Ok(pj) = serde_json::to_string(&htn) {
                    let _ = self.memory.upsert_htn_plan(
                        &htn.plan_id,
                        &htn.contract_id,
                        &htn.bot_name,
                        &pj,
                        &htn.status,
                        htn.updated_at_ms,
                    );
                }
                self.htn_plans.insert(htn.plan_id.clone(), htn);

                if let Some(tx) = self.bot_senders.get(winner_name) {
                    let _ = tx.send(WireMessage::SetWaypointPath {
                        path_id: self.next_seq(),
                        dimension: contract.dimension.clone(),
                        nodes: plan.waypoints.clone(),
                    });
                }
            }
            self.push_hud_updates();
        } else {
            contract.status = ContractStatus::QueuedBusy;
        }

        self.contracts.write().push(contract);
        let _ = self.events_tx.send("contracts".to_string());
        outcome
    }

    pub fn step_all_htn_plans(&self) {
        let base_chest = self
            .memory
            .search_storage("")
            .ok()
            .and_then(|v| v.first().map(|s| s.pos));
        let now = Self::now_ms();
        let mut plan_ids: Vec<String> = self
            .htn_plans
            .iter()
            .filter(|e| e.status == "running")
            .map(|e| e.plan_id.clone())
            .collect();
        plan_ids.sort();

        for pid in plan_ids {
            let Some(mut plan_ref) = self.htn_plans.get_mut(&pid) else {
                continue;
            };
            let bot_opt = self.bots.get(&plan_ref.bot_name).map(|b| b.clone());
            let Some(bot_state) = bot_opt else {
                continue;
            };
            if bot_state.paused {
                continue;
            }
            let mut seq_gen = || self.next_seq();
            let (wires, completed) = step_htn_plan(
                plan_ref.value_mut(),
                &bot_state,
                &self.world,
                base_chest,
                &mut seq_gen,
                now,
            );

            let bot_name = plan_ref.bot_name.clone();
            let contract_id = plan_ref.contract_id.clone();
            let status = plan_ref.status.clone();
            let plan_json = serde_json::to_string(plan_ref.value()).unwrap_or_default();
            drop(plan_ref);

            if let Some(tx) = self.bot_senders.get(&bot_name) {
                for w in wires {
                    if let WireMessage::SendChatOut { ref message } = w {
                        self.push_chat(&bot_name, message, "bot");
                    }
                    let _ = tx.send(w);
                }
            }

            let _ = self.memory.upsert_htn_plan(
                &pid,
                &contract_id,
                &bot_name,
                &plan_json,
                &status,
                now,
            );

            if completed {
                if let Some(mut bot) = self.bots.get_mut(&bot_name) {
                    if bot.active_task.as_deref() == Some(
                        self.htn_plans.get(&pid).map(|p| p.title.clone()).unwrap_or_default().as_str()
                    ) || bot.active_waypoints.is_empty() {
                        bot.active_task = None;
                        bot.active_priority = 0;
                    }
                }
                {
                    let mut guard = self.contracts.write();
                    if let Some(c) = guard.iter_mut().find(|c| c.id == contract_id) {
                        c.status = ContractStatus::Completed;
                    }
                }
                let _ = self.events_tx.send("contracts".to_string());
            }
        }
    }

    pub fn evaluate_and_dispatch_autopilot(&self) -> usize {
        let profile = self.safety.read().profile;
        let recipes = self.recipes.read();
        let quests = self.quests.read();
        let recs = IdleAutopilot::evaluate_idle_work(
            profile,
            &self.memory,
            &recipes,
            &quests,
            Vec3d::new(0.5, 64.0, 0.5),
            Self::now_ms(),
        );
        let mut dispatched = 0usize;
        let has_idle = self.bots.iter().any(|b| b.active_task.is_none() && !b.paused);
        if has_idle {
            for r in recs.into_iter().take(2) {
                let out = self.dispatch_contract(r.contract);
                if out.winner.is_some() {
                    dispatched += 1;
                }
            }
        }
        dispatched
    }

    pub fn push_hud_updates(&self) {
        let summaries: Vec<(String, Vec3d, String)> = self
            .bots
            .iter()
            .map(|b| {
                (
                    b.bot_name.clone(),
                    b.pos,
                    b.active_task.clone().unwrap_or_else(|| "idle".into()),
                )
            })
            .collect();
        let active_path: Vec<BlockPos> = self
            .bots
            .iter()
            .flat_map(|b| b.active_waypoints.iter().map(|w| w.pos).collect::<Vec<_>>())
            .collect();
        let zones: Vec<HudZoneWire> = self
            .memory
            .list_zones()
            .unwrap_or_default()
            .into_iter()
            .map(|z| HudZoneWire {
                name: z.name,
                kind: z.kind,
                min: z.min,
                max: z.max,
            })
            .collect();

        for b in self.bots.iter() {
            if b.body_kind == BodyKind::HumanClient {
                if let Some(tx) = self.bot_senders.get(&b.bot_name) {
                    let _ = tx.send(WireMessage::HudOverlayUpdate {
                        bot_summaries: summaries.clone(),
                        active_path: active_path.clone(),
                        zones: zones.clone(),
                    });
                }
            }
        }
    }

    pub fn resolve_bot_name(&self, name_or_id: &str) -> Option<String> {
        if self.bot_senders.contains_key(name_or_id) || self.bots.contains_key(name_or_id) {
            return Some(name_or_id.to_string());
        }
        self.bots
            .iter()
            .find(|b| b.bot_id == name_or_id || b.bot_name.eq_ignore_ascii_case(name_or_id))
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

    pub fn snapshot(&self) -> DashboardSnapshot {
        let bots: Vec<ConnectedBotState> = self.bots.iter().map(|b| b.clone()).collect();
        let contracts = self.contracts.read().clone();
        let chat = self.chat_feed.read().clone();
        let zones = self.memory.list_zones().unwrap_or_default();
        let storage = self.memory.search_storage("").unwrap_or_default();
        let stock_rules = self.memory.list_stock_rules().unwrap_or_default();
        let recipe_count = self.recipes.read().recipe_count();
        let loaded_sections = self.world.section_count();
        let autonomy_profile = self.safety.read().profile.as_str().to_string();
        let lan_worlds = self.spawner.list_lan_worlds(Self::now_ms());
        let mut htn_plans: Vec<HtnPlan> = self.htn_plans.iter().map(|h| h.clone()).collect();
        htn_plans.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms));
        let mut pending_approvals: Vec<PendingApprovalRecord> =
            self.pending_approvals.iter().map(|a| a.clone()).collect();
        pending_approvals.sort_by(|a, b| b.created_at_ms.cmp(&a.created_at_ms));

        DashboardSnapshot {
            bots,
            contracts,
            chat,
            zones,
            storage,
            stock_rules,
            recipe_count,
            loaded_sections,
            autonomy_profile,
            lan_worlds,
            htn_plans,
            pending_approvals,
        }
    }

    fn contract_from_intent(
        &self,
        sender: &str,
        parsed: &ParsedIntent,
        sender_pos: Option<Vec3d>,
        dim: &str,
    ) -> Option<Contract> {
        let pos = sender_pos.unwrap_or(Vec3d::new(10.5, 64.0, 4.5));
        let now = Self::now_ms();
        let id = format!("c-{}", self.next_seq());
        let (title, kind, domain, prio, req_space) = match &parsed.intent {
            IntentKind::CollectPlayerLoot => (
                format!("Collect dropped loot from {}", sender),
                ContractKind::CollectPlayerLoot {
                    player: sender.to_string(),
                },
                SkillDomain::Courier,
                7,
                true,
            ),
            IntentKind::BringItems { item, qty } => (
                format!("Deliver {}x {} to {}", qty, item, sender),
                ContractKind::BringItems {
                    player: sender.to_string(),
                    item_query: item.clone(),
                    qty: *qty,
                },
                SkillDomain::Courier,
                7,
                true,
            ),
            IntentKind::SortStorage { mode } => (
                format!("Sort base storage ({})", mode),
                ContractKind::SortStorage {
                    container_pos: None,
                    mode: mode.clone(),
                },
                SkillDomain::Courier,
                5,
                false,
            ),
            IntentKind::MineResource { item, qty } => (
                format!("Mine {}x {}", qty, item),
                ContractKind::MineResource {
                    item_id: item.clone(),
                    qty: *qty,
                },
                SkillDomain::Mining,
                6,
                true,
            ),
            IntentKind::BuildSchematic { name, origin } => (
                format!("Build schematic {}", name),
                ContractKind::BuildSchematic {
                    name: name.clone(),
                    origin: origin.unwrap_or_else(|| pos.to_block_pos()),
                },
                SkillDomain::Building,
                6,
                true,
            ),
            IntentKind::DiagnoseRedstone { origin } => (
                "Diagnose redstone circuit".into(),
                ContractKind::DiagnoseRedstone {
                    origin: origin.unwrap_or_else(|| pos.to_block_pos()),
                },
                SkillDomain::Redstone,
                6,
                false,
            ),
            IntentKind::CraftItem { item, qty } => (
                format!("Craft {}x {}", qty, item),
                ContractKind::CraftAndStock {
                    item_id: item.clone(),
                    qty: *qty,
                },
                SkillDomain::TechFactory,
                6,
                true,
            ),
            IntentKind::BalanceFactory => (
                "Balance factory power & inputs".into(),
                ContractKind::BalanceFactory {
                    area_origin: pos.to_block_pos(),
                },
                SkillDomain::TechFactory,
                6,
                false,
            ),
            IntentKind::HarvestFarm { crop } => (
                "Harvest & replant farm".into(),
                ContractKind::HarvestFarm {
                    crop_filter: crop.clone(),
                },
                SkillDomain::Farming,
                5,
                true,
            ),
            IntentKind::RollVillager {
                enchantment,
                min_level,
            } => (
                format!("Roll villager for {} {}", enchantment, min_level),
                ContractKind::RollVillager {
                    enchantment: enchantment.clone(),
                    min_level: *min_level,
                },
                SkillDomain::Building,
                5,
                false,
            ),
            IntentKind::RescueTeammate { bot_name } => (
                format!("Rescue {}'s drops", bot_name),
                ContractKind::RescueTeammate {
                    fallen_bot: bot_name.clone(),
                },
                SkillDomain::Combat,
                9,
                true,
            ),
            IntentKind::FollowPlayer => (
                format!("Follow {} (Concierge)", sender),
                ContractKind::FollowPlayer {
                    player: sender.to_string(),
                },
                SkillDomain::Courier,
                6,
                true,
            ),
            IntentKind::GuardPlayer => (
                format!("Guard {}", sender),
                ContractKind::GuardPlayer {
                    player: sender.to_string(),
                },
                SkillDomain::Combat,
                8,
                false,
            ),
            _ => return None,
        };

        Some(Contract {
            id,
            title,
            kind,
            required_domain: domain,
            priority: prio,
            dimension: dim.to_string(),
            target_pos: pos,
            requester: sender.to_string(),
            preferred_bot: parsed.target_bot.clone(),
            requires_inventory_space: req_space,
            status: ContractStatus::Open,
            assigned_bot: None,
            created_at_ms: now,
        })
    }

    pub fn seed_demo_world(&self) {
        self.world
            .fill_flat_ground("minecraft:overworld", -32, 32, 63, -32, 32);
        let _ = self.memory.upsert_zone(&ZoneRecord {
            name: "MainBase".into(),
            kind: "base".into(),
            dimension: "minecraft:overworld".into(),
            min: BlockPos::new(-16, 60, -16),
            max: BlockPos::new(16, 80, 16),
        });
        let _ = self.memory.upsert_zone(&ZoneRecord {
            name: "PlayerMonument".into(),
            kind: "protected".into(),
            dimension: "minecraft:overworld".into(),
            min: BlockPos::new(20, 62, 20),
            max: BlockPos::new(28, 74, 28),
        });
        self.world.add_protected_zone(ProtectedZone {
            name: "PlayerMonument".into(),
            dim: "minecraft:overworld".into(),
            min: BlockPos::new(20, 62, 20),
            max: BlockPos::new(28, 74, 28),
        });
        let _ = self.memory.upsert_storage_entry(&StorageEntryRecord {
            container_id: "base-ores-1".into(),
            container_kind: "chest".into(),
            dimension: "minecraft:overworld".into(),
            pos: BlockPos::new(2, 64, 2),
            label: "[Ores & Metals]".into(),
            item_id: "minecraft:iron_ingot".into(),
            count: 384,
            category: "ores_metals".into(),
            mod_id: "minecraft".into(),
            updated_at_ms: Self::now_ms(),
        });
        let _ = self.memory.upsert_storage_entry(&StorageEntryRecord {
            container_id: "base-kit-1".into(),
            container_kind: "chest".into(),
            dimension: "minecraft:overworld".into(),
            pos: BlockPos::new(-2, 64, 2),
            label: "[Player Kit Chest]".into(),
            item_id: "minecraft:torch".into(),
            count: 256,
            category: "misc".into(),
            mod_id: "minecraft".into(),
            updated_at_ms: Self::now_ms(),
        });
        let _ = self.memory.upsert_stock_rule(&StockRuleRecord {
            item_id: "minecraft:torch".into(),
            target_qty: 256,
            priority: 5,
            is_player_kit: true,
        });
        let _ = self.memory.upsert_stock_rule(&StockRuleRecord {
            item_id: "gt:lv_circuit".into(),
            target_qty: 64,
            priority: 4,
            is_player_kit: false,
        });
        let _ = self.events_tx.send("snapshot".to_string());
    }
}

fn map_llm_intent(intent_type: &str, item: Option<String>, qty: Option<u32>) -> Option<IntentKind> {
    match intent_type {
        "CollectPlayerLoot" => Some(IntentKind::CollectPlayerLoot),
        "BringItems" => Some(IntentKind::BringItems {
            item: item.unwrap_or_else(|| "minecraft:torch".into()),
            qty: qty.unwrap_or(64),
        }),
        "SortStorage" => Some(IntentKind::SortStorage {
            mode: "by_category".into(),
        }),
        "CompareStrategies" => Some(IntentKind::CompareStrategies {
            item: item.unwrap_or_else(|| "minecraft:iron_ingot".into()),
        }),
        "CraftItem" => Some(IntentKind::CraftItem {
            item: item.unwrap_or_else(|| "gt:lv_circuit".into()),
            qty: qty.unwrap_or(1),
        }),
        _ => None,
    }
}
