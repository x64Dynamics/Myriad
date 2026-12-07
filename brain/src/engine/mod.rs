pub mod autonomy;
pub mod command_handlers;
pub mod commands;
pub mod contracts;
pub mod lifecycle;
pub mod types;
pub mod universal_ingest;
pub mod wire_ingest;
pub mod world_ctx;

pub use types::{
    CachedVideoFrame, ChatFeedEntry, CommandResponse, ConnectedBotState, DashboardSnapshot,
    PlayerLiveState, UniversalBotStateSnapshot, WorldEnvState,
};

use crate::bridges::llm_client::LlmSidecarClient;
use crate::bridges::messaging::MessagingBridge;
use crate::cnp::Contract;
use crate::community::{AiConfigPublicView, BotSocialState, CommunityConfig, DialogueTurn};
use crate::htn::HtnPlan;
use crate::learning::LearningEngine;
use crate::locks::ResourceLockManager;
use crate::memory::{MemoryStore, PendingApprovalRecord};
use crate::modpack::recipe_graph::RecipeGraph;
use crate::modpack::strategy::ModpackStateSnapshot;
use crate::neural::NeuralEngine;
use crate::nlu::OfflineNlu;
use crate::safety::SafetyConfig;
use crate::spawner::BotSpawner;
use dashmap::DashMap;
use myriad_nav::{ProtectedZone, VoxelWorldCache};
use myriad_wire::{BodyKind, WireMessage};
use parking_lot::RwLock;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::{broadcast, mpsc, oneshot};

pub struct BrainEngine {
    pub world: VoxelWorldCache,
    pub memory: MemoryStore,
    pub learning: LearningEngine,
    pub neural: NeuralEngine,
    pub nlu: RwLock<OfflineNlu>,
    pub recipes: RwLock<RecipeGraph>,
    pub quests: RwLock<Vec<myriad_wire::QuestEntryWire>>,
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
    pub autonomy_cooldown_until_ms: DashMap<String, u64>,
    pub recent_wire_chats: DashMap<(String, String), u64>,
    pub active_mc_server: RwLock<Option<(String, String)>>,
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
        let neural = NeuralEngine::new_or_load(&memory);
        let engine = Arc::new(Self {
            world: VoxelWorldCache::new(),
            memory,
            learning: LearningEngine::new(),
            neural,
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
            autonomy_cooldown_until_ms: DashMap::new(),
            recent_wire_chats: DashMap::new(),
            active_mc_server: RwLock::new(None),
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
                &engine.memory, &engine.world, &mut rec, &mut nlu, Self::now_ms(),
            );
        }
        engine
    }

    pub fn is_non_human_agent_name(&self, name: &str) -> bool {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return false;
        }
        if matches!(trimmed.to_ascii_lowercase().as_str(), "myriad" | "safety gate" | "bot" | "server") {
            return true;
        }
        if self.bots.iter().any(|b| {
            b.body_kind != BodyKind::HumanClient
                && (b.bot_name.eq_ignore_ascii_case(trimmed) || b.bot_id.eq_ignore_ascii_case(trimmed))
        }) {
            return true;
        }
        self.spawner
            .list_spawned()
            .iter()
            .any(|h| h.bot_name.eq_ignore_ascii_case(trimmed))
    }

    pub fn should_ignore_inbound_wire_chat(&self, sender: &str, message: &str) -> bool {
        let s_trim = sender.trim();
        let m_trim = message.trim();
        if s_trim.is_empty() || m_trim.is_empty() {
            return true;
        }
        if self.is_non_human_agent_name(s_trim) {
            return true;
        }
        if let Some(after) = m_trim.strip_prefix('[') {
            if let Some((prefix, _)) = after.split_once(']') {
                let p_low = prefix.trim().to_ascii_lowercase();
                if matches!(p_low.as_str(), "myriad" | "safety gate" | "kyro" | "kingo" | "scoutproto")
                    || self.is_non_human_agent_name(prefix)
                {
                    return true;
                }
            }
        }
        let now = Self::now_ms();
        let key = (s_trim.to_ascii_lowercase(), m_trim.to_string());
        if let Some(prev) = self.recent_wire_chats.get(&key) {
            if now.saturating_sub(*prev) < 800 {
                return true;
            }
        }
        if self.recent_wire_chats.len() > 64 {
            self.recent_wire_chats.retain(|_, ts| now.saturating_sub(*ts) < 5_000);
        }
        self.recent_wire_chats.insert(key, now);
        false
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
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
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

    pub fn deliver_chat_to_world(&self, msg: &str) {
        if msg.starts_with('[') {
            if let Some(close) = msg.find(']') {
                let speaker = &msg[1..close];
                let body_only = msg[close + 1..].trim_start();
                if let Some(canonical) = self.resolve_bot_name(speaker) {
                    if let Some(bot) = self.bots.get(&canonical) {
                        if bot.body_kind != BodyKind::HumanClient && bot.body_kind != BodyKind::ServerPlugin {
                            if let Some(tx) = self.bot_senders.get(&canonical) {
                                let out_text = if bot.body_kind == BodyKind::Protocol && !body_only.is_empty() {
                                    body_only.to_string()
                                } else {
                                    msg.to_string()
                                };
                                let _ = tx.send(WireMessage::SendChatOut { message: out_text });
                                return;
                            }
                        }
                    }
                }
            }
        }
        for kind_target in [BodyKind::ServerPlugin, BodyKind::HumanClient] {
            for entry in self.bots.iter() {
                if entry.body_kind == kind_target {
                    if let Some(tx) = self.bot_senders.get(&entry.bot_name) {
                        let _ = tx.send(WireMessage::SendChatOut { message: msg.to_string() });
                        return;
                    }
                }
            }
        }
    }
}
