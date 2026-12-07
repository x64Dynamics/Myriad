use crate::cnp::{Contract, NegotiationOutcome};
use crate::community::{AiConfigPublicView, BotPersona};
use crate::htn::HtnPlan;
use crate::memory::{PendingApprovalRecord, StockRuleRecord, StorageEntryRecord, ZoneRecord};
use crate::modpack::strategy::RankedStrategy;
use crate::nlu::ParsedIntent;
use crate::roles::BotRoleProfile;
use myriad_protocol_body::LanWorldEntry;
use myriad_wire::{BodyKind, ItemStackWire, Vec3d, WaypointNode};
use serde::{Deserialize, Serialize};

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
    pub kind: String,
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
