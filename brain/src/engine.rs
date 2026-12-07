use crate::bridges::llm_client::{
    call_direct_llm_planner, LlmSidecarClient, PlanAndReplyRequest, ProceduralStepDto,
};
use crate::bridges::messaging::{AlertMessage, MessagingBridge};
use crate::cnp::{
    run_contract_negotiation, BotBidSnapshot, Contract, ContractKind, ContractStatus,
    NegotiationOutcome,
};
use crate::community::{
    generate_ambient_banter_candidates, generate_casual_conversation_candidates,
    AiConfigPublicView, BotPersona, BotSocialState, CommunityConfig, DialogueTurn,
};
use crate::domains::inventory_qol::{infer_category, infer_mod_id, plan_nested_storage_overflow};
use crate::htn::{
    build_bot_nav_capabilities, compute_resilient_waypoints_with_caps, step_htn_plan, HtnPlan,
    HtnStepContext,
};
use crate::learning::{LearningEngine, LearningSnapshot};
use crate::locks::ResourceLockManager;
use crate::memory::{
    DeathBeaconRecord, MemoryStore, PendingApprovalRecord, StockRuleRecord, StorageEntryRecord,
    ZoneRecord,
};
use crate::modpack::autopilot::IdleAutopilot;
use crate::modpack::recipe_graph::{CraftPlan, RecipeGraph};
use crate::modpack::strategy::{ModpackStateSnapshot, RankedStrategy, StrategyEvaluator};
use crate::nlu::{IntentKind, OfflineNlu, ParsedIntent};
use crate::roles::{BotRoleProfile, SkillDomain};
use crate::safety::{SafetyConfig, SafetyVerdict};
use crate::spawner::BotSpawner;
use dashmap::DashMap;
use myriad_nav::{BlockProfile, ProtectedZone, VoxelWorldCache};
use myriad_protocol_body::LanWorldEntry;
use myriad_wire::{
    block_traits, BlockPos, BodyKind, HudZoneWire, ItemStackWire, MotorKind, QuestEntryWire,
    Vec3d, WaypointNode, WireMessage,
};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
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
    #[serde(default)]
    pub mood: String,
    #[serde(default)]
    pub activity: String,
    #[serde(default)]
    pub camera_source: String,
    #[serde(default)]
    pub persona: Option<BotPersona>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerLiveState {
    pub name: String,
    pub dimension: String,
    pub pos: Vec3d,
    pub yaw: f32,
    pub pitch: f32,
    pub health: f32,
    pub food: u16,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldEnvState {
    pub world_time: i64,
    pub is_day: bool,
    pub raining: bool,
}

impl Default for WorldEnvState {
    fn default() -> Self {
        Self {
            world_time: 1000,
            is_day: true,
            raining: false,
        }
    }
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
    pub players: Vec<PlayerLiveState>,
    pub world_env: WorldEnvState,
    pub contracts: Vec<Contract>,
    pub chat: Vec<ChatFeedEntry>,
    pub zones: Vec<ZoneRecord>,
    pub storage: Vec<StorageEntryRecord>,
    pub stock_rules: Vec<StockRuleRecord>,
    pub recipe_count: usize,
    pub loaded_sections: usize,
    pub autonomy_profile: String,
    pub ai_config: AiConfigPublicView,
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
    pub learning: LearningEngine,
    pub nlu: RwLock<OfflineNlu>,
    pub recipes: RwLock<RecipeGraph>,
    pub quests: RwLock<Vec<QuestEntryWire>>,
    pub modpack_state: RwLock<ModpackStateSnapshot>,
    pub locks: ResourceLockManager,
    pub safety: RwLock<SafetyConfig>,
    pub bots: DashMap<String, ConnectedBotState>,
    pub bot_senders: DashMap<String, mpsc::UnboundedSender<WireMessage>>,
    pub player_positions: DashMap<String, PlayerLiveState>,
    pub world_env: RwLock<WorldEnvState>,
    pub social_states: DashMap<String, BotSocialState>,
    pub dialogue_history: RwLock<VecDeque<DialogueTurn>>,
    pub community_config: RwLock<CommunityConfig>,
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
    last_global_banter_ms: AtomicU64,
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
            learning: LearningEngine::new(),
            nlu: RwLock::new(OfflineNlu::default()),
            recipes: RwLock::new(RecipeGraph::new()),
            quests: RwLock::new(Vec::new()),
            modpack_state: RwLock::new(ModpackStateSnapshot::default()),
            locks: ResourceLockManager::default(),
            safety: RwLock::new(SafetyConfig::default()),
            bots: DashMap::new(),
            bot_senders: DashMap::new(),
            player_positions: DashMap::new(),
            world_env: RwLock::new(WorldEnvState::default()),
            social_states: DashMap::new(),
            dialogue_history: RwLock::new(VecDeque::with_capacity(24)),
            community_config: RwLock::new(CommunityConfig::default()),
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
            last_global_banter_ms: AtomicU64::new(0),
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
        {
            let mut rec = engine.recipes.write();
            let mut nlu = engine.nlu.write();
            engine.learning.hydrate_from_memory(
                &engine.memory,
                &engine.world,
                &mut rec,
                &mut nlu,
                Self::now_ms(),
            );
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

    pub fn next_seq(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    pub fn public_ai_config(&self) -> AiConfigPublicView {
        let cfg = self.community_config.read();
        AiConfigPublicView {
            backend: cfg.backend.clone(),
            base_url: cfg.base_url.clone(),
            model: cfg.model.clone(),
            api_key_configured: !cfg.api_key.is_empty(),
            autonomy_enabled: cfg.autonomy_enabled,
            chatter_mode: cfg.chatter_mode.clone(),
            sidecar_connected: self.llm_sidecar.read().is_some(),
        }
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

    /// Delivers a reply cleanly to in-game Minecraft chat either from the specific bot socket
    /// or via the active ServerPlugin coordinator without echoing back into inbound prompts.
    pub fn deliver_chat_to_world(&self, msg: &str) {
        if msg.starts_with('[') {
            if let Some(close) = msg.find(']') {
                let speaker = &msg[1..close];
                if let Some(canonical) = self.resolve_bot_name(speaker) {
                    if let Some(bot) = self.bots.get(&canonical) {
                        if bot.body_kind != BodyKind::HumanClient && bot.body_kind != BodyKind::ServerPlugin {
                            if let Some(tx) = self.bot_senders.get(&canonical) {
                                let _ = tx.send(WireMessage::SendChatOut {
                                    message: msg.to_string(),
                                });
                                return;
                            }
                        }
                    }
                }
            }
        }
        for entry in self.bots.iter() {
            if entry.body_kind == BodyKind::ServerPlugin {
                if let Some(tx) = self.bot_senders.get(&entry.bot_name) {
                    let _ = tx.send(WireMessage::SendChatOut {
                        message: msg.to_string(),
                    });
                    return;
                }
            }
        }
        for entry in self.bots.iter() {
            if entry.body_kind == BodyKind::HumanClient {
                if let Some(tx) = self.bot_senders.get(&entry.bot_name) {
                    let _ = tx.send(WireMessage::SendChatOut {
                        message: msg.to_string(),
                    });
                    return;
                }
            }
        }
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
        if body_kind != BodyKind::HumanClient && body_kind != BodyKind::ServerPlugin {
            self.nlu.write().register_bot_name(&bot_name);
        }
        let persona = BotPersona::for_bot(&bot_name, &role_preset);
        let social = self.social_states.entry(bot_name.clone()).or_default().clone();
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
            mood: social.mood,
            activity: if body_kind == BodyKind::HumanClient {
                "Player Client".into()
            } else if body_kind == BodyKind::ServerPlugin {
                "Server Coordinator".into()
            } else {
                social.activity
            },
            camera_source: "voxel_pov".into(),
            persona: Some(persona),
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
            bot.active_task = task.clone();
            bot.active_priority = priority;
            if let Some(ref t) = task {
                bot.activity = t.clone();
            }
        }
        let _ = self.events_tx.send("bots".to_string());
    }

    pub fn stop_bot_tasks(&self, bot_name: Option<&str>) -> Vec<String> {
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
            for mut plan in self.htn_plans.iter_mut() {
                if plan.bot_name.eq_ignore_ascii_case(&name) && plan.status == "running" {
                    plan.status = "completed".into();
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
                let mut is_human_client = false;
                if let Some(mut bot) = self.bots.get_mut(bot_name) {
                    bot.dimension = dimension.clone();
                    bot.pos = pos;
                    bot.vel = vel;
                    bot.yaw = yaw;
                    bot.pitch = pitch;
                    bot.health = health;
                    bot.food = food;
                    if let Some(ref t) = active_task {
                        if bot.active_task.is_none() {
                            bot.active_task = Some(t.clone());
                        }
                    }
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
                    BlockProfile::from_palette(&entry),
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
                            self.deliver_chat_to_world(ann);
                        }
                    }
                }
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
                self.learning.record_mistake(
                    &self.memory,
                    &self.world,
                    bot_name,
                    &dimension,
                    pos,
                    "survival",
                    "bot_death",
                    &cause,
                    45.0,
                    now,
                );
                let msg = format!(
                    "[Myriad] {} went down at ({},{},{}) in {} ('{}') — sending rescue!",
                    bot_name, pos.x, pos.y, pos.z, dimension, cause
                );
                self.push_chat("Myriad", &msg, "alert");
                self.deliver_chat_to_world(&msg);
                let _ = self.events_tx.send("learning".to_string());
            }
            WireMessage::ActionAck {
                action_id,
                success,
                reason,
            } => {
                if !success {
                    if let Some(bot) = self.bots.get(bot_name) {
                        self.learning.record_mistake(
                            &self.memory,
                            &self.world,
                            bot_name,
                            &bot.dimension,
                            bot.pos.to_block_pos(),
                            "action",
                            "motor_or_container",
                            reason.as_deref().unwrap_or("action_failed"),
                            15.0,
                            Self::now_ms(),
                        );
                    }
                }
                if let Some((_, ack_tx)) = self.pending_acks.remove(&action_id) {
                    let _ = ack_tx.send(serde_json::json!({
                        "action_id": action_id,
                        "success": success,
                        "reason": reason,
                    }));
                }
                // IMPORTANT: Only auto-clear task/contract on ActionAck if NO multi-step HtnPlan
                // currently owns this bot; otherwise EquipTool's ack wipes the whole navigation task!
                let owns_running_htn = self
                    .htn_plans
                    .iter()
                    .any(|p| p.bot_name == bot_name && p.status == "running");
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
                                && (c.status == ContractStatus::Assigned
                                    || c.status == ContractStatus::InProgress)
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
                            self.deliver_chat_to_world(ann);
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
                if state_kind == "player_observation" {
                    if let (Some(player), Some(x), Some(y), Some(z), Some(kind)) = (
                        parsed.get("player").and_then(|v| v.as_str()),
                        parsed.get("x").and_then(|v| v.as_i64()),
                        parsed.get("y").and_then(|v| v.as_i64()),
                        parsed.get("z").and_then(|v| v.as_i64()),
                        parsed.get("kind").and_then(|v| v.as_str()),
                    ) {
                        let dim = parsed
                            .get("dimension")
                            .and_then(|v| v.as_str())
                            .unwrap_or("minecraft:overworld");
                        let detail = parsed.get("detail").and_then(|v| v.as_str()).unwrap_or("");
                        self.learning.observe_player_event(
                            &self.memory,
                            &self.world,
                            player,
                            dim,
                            BlockPos::new(x as i32, y as i32, z as i32),
                            kind,
                            detail,
                            now,
                        );
                        let _ = self.events_tx.send("learning".to_string());
                    }
                } else if state_kind == "nav_feedback" {
                    let dim = parsed
                        .get("dimension")
                        .and_then(|v| v.as_str())
                        .unwrap_or("minecraft:overworld");
                    let sx = parsed.get("stuck_x").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                    let sy = parsed.get("stuck_y").and_then(|v| v.as_i64()).unwrap_or(64) as i32;
                    let sz = parsed.get("stuck_z").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                    let tx = parsed.get("target_x").and_then(|v| v.as_i64()).unwrap_or(sx as i64) as i32;
                    let ty = parsed.get("target_y").and_then(|v| v.as_i64()).unwrap_or(sy as i64) as i32;
                    let tz = parsed.get("target_z").and_then(|v| v.as_i64()).unwrap_or(sz as i64) as i32;
                    let reason = parsed.get("reason").and_then(|v| v.as_str()).unwrap_or("waypoint_stalled");
                    self.learning.record_mistake(
                        &self.memory,
                        &self.world,
                        bot_name,
                        dim,
                        BlockPos::new(sx, sy, sz),
                        "navigation",
                        &format!("({}, {}, {})", tx, ty, tz),
                        reason,
                        28.0,
                        now,
                    );
                    if let Some(bot) = self.bots.get(bot_name).map(|b| b.clone()) {
                        let caps = build_bot_nav_capabilities(&bot, now);
                        let replan = compute_resilient_waypoints_with_caps(
                            &self.world,
                            &bot.dimension,
                            bot.pos,
                            BlockPos::new(tx, ty, tz),
                            1,
                            &caps,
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
                } else if state_kind == "players" {
                    if let Some(players) = parsed.get("players").and_then(|v| v.as_array()) {
                        for p in players {
                            if let Some(name) = p.get("name").and_then(|v| v.as_str()) {
                                let dim = p
                                    .get("dimension")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("minecraft:overworld")
                                    .to_string();
                                let pos = Vec3d::new(
                                    p.get("x").and_then(|v| v.as_f64()).unwrap_or(0.5),
                                    p.get("y").and_then(|v| v.as_f64()).unwrap_or(64.0),
                                    p.get("z").and_then(|v| v.as_f64()).unwrap_or(0.5),
                                );
                                let moved_far = self
                                    .player_positions
                                    .get(name)
                                    .map(|prev| {
                                        let pb = prev.pos.to_block_pos();
                                        let cb = pos.to_block_pos();
                                        (cb.x - pb.x).abs() + (cb.z - pb.z).abs() >= 2
                                    })
                                    .unwrap_or(false);
                                if moved_far {
                                    self.learning.observe_player_event(
                                        &self.memory,
                                        &self.world,
                                        name,
                                        &dim,
                                        pos.to_block_pos(),
                                        "trail",
                                        "player_walk",
                                        now,
                                    );
                                }
                                self.player_positions.insert(
                                    name.to_string(),
                                    PlayerLiveState {
                                        name: name.to_string(),
                                        dimension: dim,
                                        pos,
                                        yaw: p.get("yaw").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                                        pitch: p.get("pitch").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                                        health: p.get("health").and_then(|v| v.as_f64()).unwrap_or(20.0) as f32,
                                        food: p.get("food").and_then(|v| v.as_u64()).unwrap_or(20) as u16,
                                        updated_at_ms: now,
                                    },
                                );
                            }
                        }
                    }
                    let mut env = self.world_env.write();
                    if let Some(t) = parsed.get("world_time").and_then(|v| v.as_i64()) {
                        env.world_time = t;
                    }
                    if let Some(day) = parsed.get("is_day").and_then(|v| v.as_bool()) {
                        env.is_day = day;
                    }
                    if let Some(rain) = parsed.get("raining").and_then(|v| v.as_bool()) {
                        env.raining = rain;
                    }
                } else if state_kind == "action_result" {
                    // Cache blocks discovered live on ServerLevel by FakePlayer's bot.gather_nearest!
                    if parsed.get("found").and_then(|v| v.as_bool()) == Some(true) {
                        if let (Some(x), Some(y), Some(z), Some(bid)) = (
                            parsed.get("x").and_then(|v| v.as_i64()),
                            parsed.get("y").and_then(|v| v.as_i64()),
                            parsed.get("z").and_then(|v| v.as_i64()),
                            parsed.get("block_id").and_then(|v| v.as_str()),
                        ) {
                            let dim = self
                                .bots
                                .get(bot_name)
                                .map(|b| b.dimension.clone())
                                .unwrap_or_else(|| "minecraft:overworld".into());
                            self.world.set_block(
                                &dim,
                                BlockPos::new(x as i32, y as i32, z as i32),
                                BlockProfile {
                                    block_id: bid.to_string(),
                                    traits: block_traits::SOLID,
                                    hardness_millis: 1500,
                                    belt_dir: None,
                                },
                            );
                        }
                    }
                }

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
                    if action_id != 0
                        && !matches!(state_kind.as_str(), "gui" | "settings" | "session" | "worlds" | "lan" | "lan_worlds" | "players")
                    {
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
                bot_id,
                width,
                height,
                mime,
                timestamp_ms,
                frame_bytes,
            } => {
                // Route entity:<name> or matching fake/protocol botId frames to that target entity's camera slot!
                let target_canonical = if let Some(entity_key) = bot_id.strip_prefix("entity:") {
                    self.resolve_bot_name(entity_key)
                        .unwrap_or_else(|| entity_key.to_string())
                } else {
                    self.resolve_bot_name(&bot_id)
                        .unwrap_or_else(|| bot_name.to_string())
                };
                if let Some(mut bot) = self.bots.get_mut(&target_canonical) {
                    bot.camera_source = "opengl_3d".into();
                }
                self.video_frames.insert(
                    target_canonical.clone(),
                    CachedVideoFrame {
                        width,
                        height,
                        mime,
                        timestamp_ms: Self::now_ms().max(timestamp_ms),
                        bytes: frame_bytes,
                    },
                );
                let _ = self.events_tx.send(format!("frame:{}", target_canonical));
            }
            WireMessage::Heartbeat { timestamp_ms } => {
                return Some(vec![WireMessage::HeartbeatAck { timestamp_ms }]);
            }
            _ => {}
        }
        None
    }

    pub fn build_world_context(&self, sender: &str) -> serde_json::Value {
        let sender_pos = self.player_positions.get(sender).map(|p| p.pos);
        let bots_json: Vec<serde_json::Value> = self
            .bots
            .iter()
            .filter(|b| b.body_kind != BodyKind::HumanClient && b.body_kind != BodyKind::ServerPlugin)
            .map(|b| {
                let near = self
                    .world
                    .summarize_surroundings(&b.dimension, b.pos.to_block_pos(), 8);
                let top_items: Vec<String> = b
                    .slots
                    .iter()
                    .filter(|s| s.count > 0 && s.item_id != "minecraft:air")
                    .take(8)
                    .map(|s| format!("{} x{}", s.item_id, s.count))
                    .collect();
                let dist_to_sender = sender_pos.map(|sp| (b.pos.distance(sp) * 10.0).round() / 10.0);
                serde_json::json!({
                    "name": b.bot_name,
                    "role": b.role.preset_name,
                    "persona": b.persona.as_ref().map(|p| serde_json::json!({
                        "archetype": p.archetype,
                        "traits": p.traits,
                    })),
                    "pos": { "x": b.pos.x, "y": b.pos.y, "z": b.pos.z },
                    "distance_to_sender": dist_to_sender,
                    "health": b.health,
                    "food": b.food,
                    "active_task": b.active_task,
                    "activity": b.activity,
                    "nearby_blocks": near.into_iter().take(6).map(|(id, _)| id).collect::<Vec<_>>(),
                    "inventory_count": b.slots.len(),
                    "inventory": top_items,
                })
            })
            .collect();
        let players_json: Vec<serde_json::Value> = self
            .player_positions
            .iter()
            .map(|p| {
                serde_json::json!({
                    "name": p.name,
                    "dimension": p.dimension,
                    "x": p.pos.x,
                    "y": p.pos.y,
                    "z": p.pos.z,
                })
            })
            .collect();
        let env = self.world_env.read().clone();
        let recent_chat: Vec<serde_json::Value> = self
            .dialogue_history
            .read()
            .iter()
            .rev()
            .take(6)
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|t| serde_json::json!({ "sender": t.sender, "text": t.text }))
            .collect();

        let primary_nearby = self
            .bots
            .iter()
            .find(|b| b.body_kind != BodyKind::HumanClient && b.body_kind != BodyKind::ServerPlugin)
            .map(|b| {
                self.world
                    .summarize_surroundings(&b.dimension, b.pos.to_block_pos(), 8)
                    .into_iter()
                    .take(5)
                    .map(|(id, _)| id)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        serde_json::json!({
            "sender": sender,
            "bots": bots_json,
            "players": players_json,
            "nearby_blocks": primary_nearby,
            "is_day": env.is_day,
            "raining": env.raining,
            "world_time": env.world_time,
            "recent_chat": recent_chat,
            "recipe_count": self.recipes.read().recipe_count(),
            "learning": self.learning.build_world_summary(&self.memory, &self.world, Self::now_ms()),
        })
    }

    pub async fn query_procedural_ai(
        &self,
        sender: &str,
        message: &str,
        target_bot: Option<&str>,
    ) -> Option<crate::bridges::llm_client::PlanAndReplyResponse> {
        let world_ctx = self.build_world_context(sender);
        let req = PlanAndReplyRequest {
            sender: sender.to_string(),
            message: message.to_string(),
            target_bot: target_bot.map(String::from),
            world_context: world_ctx,
        };

        let sidecar = self.llm_sidecar.read().clone();
        if let Some(client) = sidecar {
            if let Ok(resp) = client.plan_and_reply(&req).await {
                return Some(resp);
            }
        }

        let cfg = self.community_config.read().clone();
        if cfg.backend == "ollama" || cfg.backend == "openai_compat" {
            if let Ok(resp) =
                call_direct_llm_planner(&cfg.backend, &cfg.base_url, &cfg.model, &cfg.api_key, &req).await
            {
                return Some(resp);
            }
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
        let now = Self::now_ms();
        if let Some(pos) = sender_pos {
            self.player_positions.insert(
                sender.to_string(),
                PlayerLiveState {
                    name: sender.to_string(),
                    dimension: dimension.to_string(),
                    pos,
                    yaw: 0.0,
                    pitch: 0.0,
                    health: 20.0,
                    food: 20,
                    updated_at_ms: now,
                },
            );
        }
        let resolved_pos = self.resolve_sender_position(sender, sender_pos, dimension);
        self.push_chat(sender, text, "player");
        {
            let mut hist = self.dialogue_history.write();
            if hist.len() >= 20 {
                hist.pop_front();
            }
            hist.push_back(DialogueTurn {
                sender: sender.to_string(),
                text: text.to_string(),
                timestamp_ms: now,
            });
        }

        let mut parsed = self.nlu.read().parse(text);
        let ai_cfg = self.community_config.read().clone();
        let has_external_llm = ai_cfg.backend == "ollama" || ai_cfg.backend == "openai_compat";
        let has_sidecar = self.llm_sidecar.read().is_some();
        let is_instant_control = matches!(
            parsed.intent,
            IntentKind::ApproveAction { .. }
                | IntentKind::PauseBot
                | IntentKind::ResumeBot
                | IntentKind::StopTask
                | IntentKind::CompareStrategies { .. }
                | IntentKind::MaintainStock { .. }
        );
        let needs_ai_planner = !is_instant_control
            && (has_external_llm
                || has_sidecar
                || parsed.confidence < 0.45
                || matches!(
                    parsed.intent,
                    IntentKind::ChatConversation { .. } | IntentKind::HelpOrUnknown { .. }
                ));
        if needs_ai_planner {
            if let Some(ai_resp) = self
                .query_procedural_ai(sender, text, parsed.target_bot.as_deref())
                .await
            {
                let has_actionable_steps = ai_resp
                    .steps
                    .iter()
                    .any(|s| s.action != "look_at" && s.action != "chat");
                if has_actionable_steps {
                    parsed.intent = IntentKind::ProceduralPlan {
                        summary: text.to_string(),
                        steps: ai_resp.steps,
                        reply: ai_resp.reply,
                    };
                    parsed.confidence = ai_resp.confidence.max(0.85);
                    if !ai_resp.speaking_bot.is_empty() && parsed.target_bot.is_none() {
                        parsed.target_bot = self.resolve_bot_name(&ai_resp.speaking_bot);
                    }
                } else {
                    let speaker = self
                        .resolve_bot_name(&ai_resp.speaking_bot)
                        .or_else(|| parsed.target_bot.clone())
                        .unwrap_or_else(|| ai_resp.speaking_bot.clone());
                    parsed.target_bot = Some(speaker);
                    parsed.intent = IntentKind::ChatConversation {
                        message: ai_resp.reply,
                        kind: "ai_reply".into(),
                    };
                    parsed.confidence = ai_resp.confidence.max(0.85);
                }
            }
        }

        let _ = self.memory.record_nlu_trace(
            text,
            &format!("{:?}", parsed.intent),
            parsed.target_bot.as_deref(),
            parsed.confidence,
            now,
        );

        let mut replies = Vec::new();
        let mut negotiation = None;
        let mut ranked_strategies = Vec::new();

        match &parsed.intent {
            IntentKind::StatusReport => {
                let env = self.world_env.read().clone();
                let mut count = 0;
                for b in self.bots.iter() {
                    if b.body_kind == BodyKind::HumanClient || b.body_kind == BodyKind::ServerPlugin {
                        continue;
                    }
                    count += 1;
                    let near = self
                        .world
                        .summarize_surroundings(&b.dimension, b.pos.to_block_pos(), 8);
                    let mut social = self.social_states.entry(b.bot_name.clone()).or_default();
                    let cands = generate_casual_conversation_candidates(
                        &b.bot_name,
                        &b.role.preset_name,
                        sender,
                        text,
                        (b.pos.x, b.pos.y, b.pos.z),
                        b.active_task.as_deref(),
                        b.health,
                        b.food,
                        &near,
                        env.is_day,
                    );
                    let line = social.pick_unique(&cands, self.next_seq(), now);
                    replies.push(line);
                }
                if count == 0 {
                    replies.push("[Myriad] No autonomous bots are currently spawned in-world. Click 'Spawn FakePlayer' in Dashboard or run '/myriad spawn Kyro'!".into());
                }
            }
            IntentKind::StopTask => {
                let stopped = self.stop_bot_tasks(parsed.target_bot.as_deref());
                if stopped.is_empty() {
                    replies.push("[Myriad] Everyone is already standing by.".into());
                } else {
                    for name in stopped {
                        replies.push(format!("[{}] Stopping here and standing by.", name));
                    }
                }
            }
            IntentKind::PauseBot => {
                if let Some(ref target) = parsed.target_bot {
                    self.set_bot_paused(target, true);
                    replies.push(format!("[{}] Paused right where I am.", target));
                } else {
                    let names: Vec<String> = self
                        .bots
                        .iter()
                        .filter(|b| b.body_kind != BodyKind::HumanClient && b.body_kind != BodyKind::ServerPlugin)
                        .map(|b| b.bot_name.clone())
                        .collect();
                    for n in names {
                        self.set_bot_paused(&n, true);
                    }
                    replies.push("[Myriad] Paused all bots in the squad.".into());
                }
            }
            IntentKind::ResumeBot => {
                if let Some(ref target) = parsed.target_bot {
                    self.set_bot_paused(target, false);
                    replies.push(format!("[{}] Resumed — back on duty!", target));
                } else {
                    let names: Vec<String> = self
                        .bots
                        .iter()
                        .filter(|b| b.body_kind != BodyKind::HumanClient && b.body_kind != BodyKind::ServerPlugin)
                        .map(|b| b.bot_name.clone())
                        .collect();
                    for n in names {
                        self.set_bot_paused(&n, false);
                    }
                    replies.push("[Myriad] Resumed all bots in the squad.".into());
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
            IntentKind::ChatConversation { message, kind } => {
                let speaker = parsed
                    .target_bot
                    .clone()
                    .and_then(|t| self.resolve_bot_name(&t))
                    .or_else(|| {
                        self.bots
                            .iter()
                            .find(|b| b.body_kind != BodyKind::HumanClient && b.body_kind != BodyKind::ServerPlugin)
                            .map(|b| b.bot_name.clone())
                    });

                if let Some(bot_name) = speaker {
                    // Make responding bot turn & crouch-greet the player smoothly!
                    if let Some(tx) = self.bot_senders.get(&bot_name) {
                        let _ = tx.send(WireMessage::UniversalCommand {
                            action_id: self.next_seq(),
                            action_kind: "bot.look_at".into(),
                            payload_json: serde_json::json!({ "player": sender, "greet": true }).to_string(),
                        });
                    }
                    if kind == "ai_reply" {
                        let formatted = if message.starts_with('[') {
                            message.clone()
                        } else {
                            format!("[{}] {}", bot_name, message)
                        };
                        let mut social = self.social_states.entry(bot_name).or_default();
                        social.record_reply(&formatted, now);
                        replies.push(formatted);
                    } else if let Some(b) = self.bots.get(&bot_name) {
                        let env = self.world_env.read().clone();
                        let near = self
                            .world
                            .summarize_surroundings(&b.dimension, b.pos.to_block_pos(), 8);
                        let mut social = self.social_states.entry(bot_name.clone()).or_default();
                        let cands = generate_casual_conversation_candidates(
                            &b.bot_name,
                            &b.role.preset_name,
                            sender,
                            text,
                            (b.pos.x, b.pos.y, b.pos.z),
                            b.active_task.as_deref(),
                            b.health,
                            b.food,
                            &near,
                            env.is_day,
                        );
                        replies.push(social.pick_unique(&cands, self.next_seq(), now));
                    }
                } else {
                    replies.push(format!(
                        "[Myriad] Hey {}! Spawn a companion with '/myriad spawn Kyro' or the Dashboard to bring the camp to life.",
                        sender
                    ));
                }
            }
            IntentKind::ProceduralPlan {
                summary,
                steps,
                reply,
            } => {
                let target_hint = parsed.target_bot.clone();
                let contract = Contract {
                    id: format!("c-{}", self.next_seq()),
                    title: summary.clone(),
                    kind: ContractKind::ProceduralSteps {
                        steps: steps.clone(),
                    },
                    required_domain: infer_domain_from_steps(steps),
                    priority: 7,
                    dimension: dimension.to_string(),
                    target_pos: resolved_pos,
                    requester: sender.to_string(),
                    preferred_bot: target_hint,
                    requires_inventory_space: false,
                    status: ContractStatus::Open,
                    assigned_bot: None,
                    created_at_ms: now,
                };
                let outcome = self.dispatch_contract(contract);
                if let Some(ref w) = outcome.winner {
                    let clean_reply = if reply.starts_with('[') {
                        reply
                            .split_once(']')
                            .map(|(_, rest)| rest.trim())
                            .unwrap_or(reply.as_str())
                    } else {
                        reply.as_str()
                    };
                    let final_line = format!("[{}] {}", w, clean_reply);
                    let mut social = self.social_states.entry(w.clone()).or_default();
                    social.record_reply(&final_line, now);
                    replies.push(final_line);
                } else {
                    replies.extend(outcome.chat_announcements.clone());
                }
                negotiation = Some(outcome);
            }
            IntentKind::HelpOrUnknown { raw } => {
                // Always respond conversationally rather than printing rigid boilerplate error!
                let bot_opt = parsed
                    .target_bot
                    .clone()
                    .and_then(|t| self.resolve_bot_name(&t))
                    .or_else(|| {
                        self.bots
                            .iter()
                            .find(|b| b.body_kind != BodyKind::HumanClient && b.body_kind != BodyKind::ServerPlugin)
                            .map(|b| b.bot_name.clone())
                    });
                if let Some(bname) = bot_opt {
                    if let Some(b) = self.bots.get(&bname) {
                        let env = self.world_env.read().clone();
                        let near = self
                            .world
                            .summarize_surroundings(&b.dimension, b.pos.to_block_pos(), 8);
                        let mut social = self.social_states.entry(bname.clone()).or_default();
                        let cands = generate_casual_conversation_candidates(
                            &b.bot_name,
                            &b.role.preset_name,
                            sender,
                            raw,
                            (b.pos.x, b.pos.y, b.pos.z),
                            b.active_task.as_deref(),
                            b.health,
                            b.food,
                            &near,
                            env.is_day,
                        );
                        replies.push(social.pick_unique(&cands, self.next_seq(), now));
                    }
                } else {
                    replies.push(format!(
                        "[Myriad] Got '{}', {} — spawn a bot or try 'come here', 'chop oak logs', 'go to X Y Z', or 'follow me'!",
                        raw, sender
                    ));
                }
            }
            _ => {
                if let Some(mut contract) = self.contract_from_intent(sender, &parsed, Some(resolved_pos), dimension) {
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
                            created_at_ms: now,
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
                            "[Safety Gate] Approval #{} needed ({}) — click Approve on the Dashboard or type 'approve {}'.",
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
            self.deliver_chat_to_world(r);
            let mut hist = self.dialogue_history.write();
            if hist.len() >= 20 {
                hist.pop_front();
            }
            hist.push_back(DialogueTurn {
                sender: "Bot".into(),
                text: r.clone(),
                timestamp_ms: Self::now_ms(),
            });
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
        self.push_chat("Safety Gate", &msg, "alert");
        self.deliver_chat_to_world(&msg);
        let _ = self.events_tx.send("approvals".to_string());
        Ok(msg)
    }

    pub fn dispatch_contract(&self, mut contract: Contract) -> NegotiationOutcome {
        // NEVER let human player clients or ServerCoord win autonomous bot contracts!
        let snapshots: Vec<BotBidSnapshot> = self
            .bots
            .iter()
            .filter(|b| b.body_kind != BodyKind::HumanClient && b.body_kind != BodyKind::ServerPlugin)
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
            // Cancel any older active HTN plan for this winner bot when superseded by a new order
            for mut old_plan in self.htn_plans.iter_mut() {
                if old_plan.bot_name == *winner_name && old_plan.status == "running" {
                    old_plan.status = "completed".into();
                }
            }

            contract.status = ContractStatus::Assigned;
            contract.assigned_bot = Some(winner_name.clone());

            let base_chest = self.learning.best_base_chest(
                &contract.dimension,
                contract.target_pos.to_block_pos(),
                &self.memory,
            );
            let craft_plan_opt = if let ContractKind::CraftAndStock { item_id, qty } = &contract.kind {
                Some(self.plan_modpack_craft(item_id, *qty))
            } else {
                None
            };

            if let Some(mut bot) = self.bots.get_mut(winner_name) {
                let now = Self::now_ms();
                bot.active_task = Some(contract.title.clone());
                bot.active_priority = contract.priority;
                bot.activity = contract.title.clone();

                let target_block = contract.target_pos.to_block_pos();
                let caps = build_bot_nav_capabilities(&bot, now);
                let waypoints = compute_resilient_waypoints_with_caps(
                    &self.world,
                    &bot.dimension,
                    bot.pos,
                    target_block,
                    if contract.requires_inventory_space { 2 } else { 1 },
                    &caps,
                );
                bot.active_waypoints = waypoints.clone();

                let mut htn = HtnPlan::compile_from_contract(&contract, &bot, base_chest, now);
                if let Some(ref cplan) = craft_plan_opt {
                    htn.apply_craft_plan(cplan, now);
                }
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
                        nodes: waypoints,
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
        let fallback_chest = self
            .memory
            .search_storage("")
            .ok()
            .and_then(|v| v.first().map(|s| s.pos));
        let now = Self::now_ms();
        let player_map: HashMap<String, (String, Vec3d)> = self
            .player_positions
            .iter()
            .map(|e| (e.name.clone(), (e.dimension.clone(), e.pos)))
            .collect();
        let ctx = HtnStepContext {
            player_positions: &player_map,
        };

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
            let base_chest = self
                .learning
                .best_base_chest(&bot_state.dimension, bot_state.pos.to_block_pos(), &self.memory)
                .or(fallback_chest);
            let mut seq_gen = || self.next_seq();
            let (wires, completed) = step_htn_plan(
                plan_ref.value_mut(),
                &bot_state,
                &self.world,
                base_chest,
                &ctx,
                &mut seq_gen,
                now,
            );

            let bot_name = plan_ref.bot_name.clone();
            let contract_id = plan_ref.contract_id.clone();
            let plan_title = plan_ref.title.clone();
            let status = plan_ref.status.clone();
            let plan_json = serde_json::to_string(plan_ref.value()).unwrap_or_default();
            drop(plan_ref);

            if let Some(tx) = self.bot_senders.get(&bot_name) {
                for w in wires {
                    if let WireMessage::SetWaypointPath { ref nodes, .. } = w {
                        if let Some(mut bot) = self.bots.get_mut(&bot_name) {
                            bot.active_waypoints = nodes.clone();
                        }
                    }
                    if let WireMessage::SendChatOut { ref message } = w {
                        self.push_chat(&bot_name, message, "bot");
                        let mut social = self.social_states.entry(bot_name.clone()).or_default();
                        social.record_reply(message, now);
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
                    if bot.active_task.as_deref() == Some(plan_title.as_str()) {
                        bot.active_task = None;
                        bot.active_priority = 0;
                        bot.active_waypoints.clear();
                        bot.activity = "Ready in community".into();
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

    /// Lifelike autonomous community tick: gently explores/patrols/looks around for idle bots
    /// and emits tasteful, anti-spam contextual community banter (never repetitive!).
    pub fn step_community_life(&self) {
        let cfg = self.community_config.read().clone();
        if !cfg.autonomy_enabled {
            return;
        }
        let now = Self::now_ms();
        let env = self.world_env.read().clone();

        let idle_bots: Vec<ConnectedBotState> = self
            .bots
            .iter()
            .filter(|b| {
                b.body_kind != BodyKind::HumanClient
                    && b.body_kind != BodyKind::ServerPlugin
                    && !b.paused
                    && b.active_task.is_none()
            })
            .map(|b| b.clone())
            .collect();

        if idle_bots.is_empty() {
            return;
        }

        // Pick one idle bot per tick to stroll/patrol naturally around camp or near player
        let seq = self.next_seq();
        let chosen = &idle_bots[(seq as usize) % idle_bots.len()];
        if let Some(tx) = self.bot_senders.get(&chosen.bot_name) {
            if chosen.food < 16 || chosen.health < 16.0 {
                let _ = tx.send(WireMessage::UniversalCommand {
                    action_id: self.next_seq(),
                    action_kind: "bot.eat".into(),
                    payload_json: "{}".into(),
                });
            }

            // At night, check around camp for nearby hostiles
            if !env.is_day && chosen.role.preset_name == "combat" {
                let _ = tx.send(WireMessage::UniversalCommand {
                    action_id: self.next_seq(),
                    action_kind: "bot.attack_nearest_hostile".into(),
                    payload_json: serde_json::json!({ "radius": 12.0 }).to_string(),
                });
            }

            // Occasional short friendly patrol step around camp or near player so world feels alive
            let anchor = self
                .player_positions
                .iter()
                .find(|p| p.dimension == chosen.dimension)
                .map(|p| p.pos)
                .unwrap_or(chosen.pos);
            let angle = (((seq * 73) % 360) as f64).to_radians();
            let radius = 6.0 + ((seq % 7) as f64);
            let tx_x = (anchor.x + angle.cos() * radius).floor() as i32;
            let tx_z = (anchor.z + angle.sin() * radius).floor() as i32;
            let target = BlockPos::new(tx_x, anchor.y.round() as i32, tx_z);

            let caps = build_bot_nav_capabilities(chosen, now);
            let waypoints = compute_resilient_waypoints_with_caps(
                &self.world,
                &chosen.dimension,
                chosen.pos,
                target,
                2,
                &caps,
            );
            if !waypoints.is_empty() {
                if let Some(mut bot_mut) = self.bots.get_mut(&chosen.bot_name) {
                    bot_mut.activity = format!("Exploring camp ({}, {})", target.x, target.z);
                    bot_mut.active_waypoints = waypoints.clone();
                }
                let _ = tx.send(WireMessage::SetWaypointPath {
                    path_id: self.next_seq(),
                    dimension: chosen.dimension.clone(),
                    nodes: waypoints,
                });
            }
        }

        // Strict anti-spam community chatter cap (60s in natural mode, 30s in lively mode)
        if cfg.chatter_mode != "off" {
            let cooldown_ms = if cfg.chatter_mode == "lively" { 30_000 } else { 65_000 };
            let last_global = self.last_global_banter_ms.load(Ordering::Relaxed);
            if now.saturating_sub(last_global) >= cooldown_ms && !self.player_positions.is_empty() {
                self.last_global_banter_ms.store(now, Ordering::Relaxed);
                let near = self
                    .world
                    .summarize_surroundings(&chosen.dimension, chosen.pos.to_block_pos(), 8);
                let teammate = idle_bots
                    .iter()
                    .find(|b| b.bot_name != chosen.bot_name)
                    .map(|b| b.bot_name.as_str());
                let mut social = self.social_states.entry(chosen.bot_name.clone()).or_default();
                let cands = generate_ambient_banter_candidates(
                    &chosen.bot_name,
                    &chosen.role.preset_name,
                    teammate,
                    env.is_day,
                    &near,
                );
                let line = social.pick_unique(&cands, seq, now);
                if !line.is_empty() {
                    self.push_chat(&chosen.bot_name, &line, "bot");
                    self.deliver_chat_to_world(&line);
                }
            }
        }
    }

    pub fn evaluate_and_dispatch_autopilot(&self) -> usize {
        if !self.community_config.read().autonomy_enabled {
            return 0;
        }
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
        let has_idle = self.bots.iter().any(|b| {
            b.active_task.is_none()
                && !b.paused
                && b.body_kind != BodyKind::HumanClient
                && b.body_kind != BodyKind::ServerPlugin
        });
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

    pub async fn focus_camera_on(&self, bot_name: &str, camera_type: &str) -> serde_json::Value {
        let canonical = self.resolve_bot_name(bot_name).unwrap_or_else(|| bot_name.to_string());
        let target_bot_id = self
            .bots
            .get(&canonical)
            .map(|b| b.bot_id.clone())
            .unwrap_or_else(|| format!("entity:{}", canonical.to_ascii_lowercase()));

        let client_name = self
            .bots
            .iter()
            .find(|b| b.body_kind == BodyKind::HumanClient)
            .or_else(|| {
                self.bots
                    .iter()
                    .find(|b| b.body_kind == BodyKind::HeadlessModdedClient)
            })
            .map(|b| b.bot_name.clone());

        if let Some(cname) = client_name {
            let res = self
                .send_universal_command(
                    &cname,
                    "camera.focus_entity",
                    serde_json::json!({
                        "entityName": canonical,
                        "botId": target_bot_id,
                        "cameraType": camera_type,
                    }),
                    1500,
                )
                .await
                .unwrap_or_else(|e| serde_json::json!({ "ok": false, "error": e.to_string() }));
            return res;
        }
        serde_json::json!({
            "ok": true,
            "mode": "voxel_fallback",
            "focusedEntity": canonical,
        })
    }

    pub async fn clear_camera_focus(&self) -> serde_json::Value {
        let client_name = self
            .bots
            .iter()
            .find(|b| b.body_kind == BodyKind::HumanClient)
            .or_else(|| {
                self.bots
                    .iter()
                    .find(|b| b.body_kind == BodyKind::HeadlessModdedClient)
            })
            .map(|b| b.bot_name.clone());
        if let Some(cname) = client_name {
            return self
                .send_universal_command(&cname, "camera.clear_focus", serde_json::json!({}), 1000)
                .await
                .unwrap_or_else(|e| serde_json::json!({ "ok": false, "error": e.to_string() }));
        }
        serde_json::json!({ "ok": true })
    }

    pub fn push_hud_updates(&self) {
        let summaries: Vec<(String, Vec3d, String)> = self
            .bots
            .iter()
            .filter(|b| b.body_kind != BodyKind::HumanClient && b.body_kind != BodyKind::ServerPlugin)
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

    pub fn snapshot(&self) -> DashboardSnapshot {
        let now = Self::now_ms();
        let bots: Vec<ConnectedBotState> = self
            .bots
            .iter()
            .map(|b| {
                let mut cloned = b.clone();
                if let Some(frame) = self.video_frames.get(&cloned.bot_name) {
                    if now.saturating_sub(frame.timestamp_ms) <= 6000 {
                        cloned.camera_source = "opengl_3d".into();
                    } else {
                        cloned.camera_source = "voxel_pov".into();
                    }
                } else {
                    cloned.camera_source = "voxel_pov".into();
                }
                if let Some(soc) = self.social_states.get(&cloned.bot_name) {
                    cloned.mood = soc.mood.clone();
                    if cloned.activity.is_empty() {
                        cloned.activity = soc.activity.clone();
                    }
                }
                cloned
            })
            .collect();
        let players: Vec<PlayerLiveState> = self.player_positions.iter().map(|p| p.clone()).collect();
        let world_env = self.world_env.read().clone();
        let contracts = self.contracts.read().clone();
        let chat = self.chat_feed.read().clone();
        let zones = self.memory.list_zones().unwrap_or_default();
        let storage = self.memory.search_storage("").unwrap_or_default();
        let stock_rules = self.memory.list_stock_rules().unwrap_or_default();
        let recipe_count = self.recipes.read().recipe_count();
        let loaded_sections = self.world.section_count();
        let autonomy_profile = self.safety.read().profile.as_str().to_string();
        let ai_config = self.public_ai_config();
        let lan_worlds = self.spawner.list_lan_worlds(now);
        let mut htn_plans: Vec<HtnPlan> = self.htn_plans.iter().map(|h| h.clone()).collect();
        htn_plans.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms));
        let mut pending_approvals: Vec<PendingApprovalRecord> =
            self.pending_approvals.iter().map(|a| a.clone()).collect();
        pending_approvals.sort_by(|a, b| b.created_at_ms.cmp(&a.created_at_ms));

        DashboardSnapshot {
            bots,
            players,
            world_env,
            contracts,
            chat,
            zones,
            storage,
            stock_rules,
            recipe_count,
            loaded_sections,
            autonomy_profile,
            ai_config,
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
        let pos = self.resolve_sender_position(sender, sender_pos, dim);
        let now = Self::now_ms();
        let id = format!("c-{}", self.next_seq());
        let (title, kind, domain, prio, req_space, override_target) = match &parsed.intent {
            IntentKind::ComeToPlayer => (
                format!("Come to {}", sender),
                ContractKind::MoveTo {
                    pos,
                    label: sender.to_string(),
                },
                SkillDomain::Courier,
                7,
                false,
                Some(pos),
            ),
            IntentKind::GoToCoords { pos: target_p, label } => (
                format!("Walk to {}", label),
                ContractKind::MoveTo {
                    pos: *target_p,
                    label: label.clone(),
                },
                SkillDomain::Courier,
                7,
                false,
                Some(*target_p),
            ),
            IntentKind::ExploreArea { radius, .. } => (
                format!("Explore {}m frontier", radius),
                ContractKind::ExploreArea {
                    origin: pos.to_block_pos(),
                    radius: *radius,
                },
                SkillDomain::Courier,
                5,
                false,
                None,
            ),
            IntentKind::HuntHostiles { radius } => (
                format!("Hunt hostiles ({}m)", radius),
                ContractKind::HuntHostiles { radius: *radius },
                SkillDomain::Combat,
                8,
                false,
                None,
            ),
            IntentKind::DropItems { item, qty } => (
                format!("Drop items to {}", sender),
                ContractKind::DropItems {
                    player: sender.to_string(),
                    item: item.clone(),
                    qty: *qty,
                },
                SkillDomain::Courier,
                7,
                false,
                Some(pos),
            ),
            IntentKind::CollectPlayerLoot => (
                format!("Collect dropped loot from {}", sender),
                ContractKind::CollectPlayerLoot {
                    player: sender.to_string(),
                },
                SkillDomain::Courier,
                7,
                true,
                Some(pos),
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
                Some(pos),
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
                None,
            ),
            IntentKind::MineResource { item, qty } => (
                format!("Gather {}x {}", qty, item),
                ContractKind::MineResource {
                    item_id: item.clone(),
                    qty: *qty,
                },
                SkillDomain::Mining,
                6,
                true,
                None,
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
                None,
            ),
            IntentKind::DiagnoseRedstone { origin } => (
                "Diagnose redstone circuit".into(),
                ContractKind::DiagnoseRedstone {
                    origin: origin.unwrap_or_else(|| pos.to_block_pos()),
                },
                SkillDomain::Redstone,
                6,
                false,
                None,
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
                None,
            ),
            IntentKind::BalanceFactory => (
                "Balance factory power & inputs".into(),
                ContractKind::BalanceFactory {
                    area_origin: pos.to_block_pos(),
                },
                SkillDomain::TechFactory,
                6,
                false,
                None,
            ),
            IntentKind::HarvestFarm { crop } => (
                "Harvest & replant farm".into(),
                ContractKind::HarvestFarm {
                    crop_filter: crop.clone(),
                },
                SkillDomain::Farming,
                5,
                true,
                None,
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
                None,
            ),
            IntentKind::RescueTeammate { bot_name } => (
                format!("Rescue {}'s drops", bot_name),
                ContractKind::RescueTeammate {
                    fallen_bot: bot_name.clone(),
                },
                SkillDomain::Combat,
                9,
                true,
                None,
            ),
            IntentKind::FollowPlayer => (
                format!("Follow {}", sender),
                ContractKind::FollowPlayer {
                    player: sender.to_string(),
                },
                SkillDomain::Courier,
                7,
                false,
                Some(pos),
            ),
            IntentKind::GuardPlayer => (
                format!("Guard {}", sender),
                ContractKind::GuardPlayer {
                    player: sender.to_string(),
                },
                SkillDomain::Combat,
                8,
                false,
                Some(pos),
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
            target_pos: override_target.unwrap_or(pos),
            requester: sender.to_string(),
            preferred_bot: parsed.target_bot.clone(),
            requires_inventory_space: req_space,
            status: ContractStatus::Open,
            assigned_bot: None,
            created_at_ms: now,
        })
    }

    pub fn learning_snapshot(&self) -> LearningSnapshot {
        self.learning
            .snapshot(&self.memory, &self.world, Self::now_ms())
    }

    pub fn modpack_overview(&self, query: Option<&str>) -> serde_json::Value {
        let rec = self.recipes.read();
        let catalog_count = self.memory.modpack_catalog_count().unwrap_or(0);
        let quests_count = self.quests.read().len();
        let mods: Vec<serde_json::Value> = rec
            .mod_breakdown()
            .into_iter()
            .take(24)
            .map(|(mod_id, count)| serde_json::json!({ "mod_id": mod_id, "count": count }))
            .collect();
        let machines: Vec<serde_json::Value> = rec
            .machine_breakdown()
            .into_iter()
            .take(24)
            .map(|(machine, count)| serde_json::json!({ "machine": machine, "count": count }))
            .collect();
        let sample_recipes = rec.sample_recipes(query, 40);
        serde_json::json!({
            "recipe_count": rec.recipe_count(),
            "catalog_count": catalog_count,
            "quests_count": quests_count,
            "mods": mods,
            "machines": machines,
            "sample_recipes": sample_recipes,
        })
    }

    pub fn plan_modpack_craft(&self, item_id: &str, qty: u32) -> CraftPlan {
        let norm_id = if item_id.contains(':') {
            item_id.to_ascii_lowercase()
        } else {
            format!("minecraft:{}", item_id.trim().to_ascii_lowercase().replace(' ', "_"))
        };
        let mut stock: HashMap<String, u32> = HashMap::new();
        for b in self.bots.iter() {
            if b.body_kind == BodyKind::HumanClient || b.body_kind == BodyKind::ServerPlugin {
                continue;
            }
            for s in &b.slots {
                if s.count > 0 && s.item_id != "minecraft:air" {
                    *stock.entry(s.item_id.clone()).or_insert(0) += s.count as u32;
                }
            }
        }
        if let Ok(stored) = self.memory.search_storage("") {
            for row in stored {
                if row.count > 0 {
                    *stock.entry(row.item_id).or_insert(0) += row.count;
                }
            }
        }
        self.recipes
            .read()
            .solve_crafting_plan(&norm_id, qty, &stock, None)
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

fn infer_domain_from_steps(steps: &[ProceduralStepDto]) -> SkillDomain {
    for s in steps {
        match s.action.as_str() {
            "gather_block" => return SkillDomain::Mining,
            "guard" | "attack_hostiles" => return SkillDomain::Combat,
            "craft" => return SkillDomain::TechFactory,
            _ => {}
        }
    }
    SkillDomain::Courier
}
