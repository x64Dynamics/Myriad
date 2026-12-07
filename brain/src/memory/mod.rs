pub mod learning_queries;
pub mod queries;
pub mod schema;

use anyhow::Result;
use myriad_wire::BlockPos;
use parking_lot::Mutex;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZoneRecord {
    pub name: String,
    pub kind: String,
    pub dimension: String,
    pub min: BlockPos,
    pub max: BlockPos,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageEntryRecord {
    pub container_id: String,
    pub container_kind: String,
    pub dimension: String,
    pub pos: BlockPos,
    pub label: String,
    pub item_id: String,
    pub count: u32,
    pub category: String,
    pub mod_id: String,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockRuleRecord {
    pub item_id: String,
    pub target_qty: u32,
    pub priority: u8,
    pub is_player_kit: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeathBeaconRecord {
    pub bot_name: String,
    pub dimension: String,
    pub pos: BlockPos,
    pub cause: String,
    pub died_at_ms: u64,
    pub recovered: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NluTraceRecord {
    pub id: i64,
    pub raw_text: String,
    pub intent_json: String,
    pub target_bot: Option<String>,
    pub confidence: f32,
    pub created_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingApprovalRecord {
    pub approval_id: String,
    pub requester: String,
    pub action_summary: String,
    pub item_id: String,
    pub qty: u32,
    #[serde(skip_serializing)]
    pub contract_json: String,
    pub status: String,
    pub created_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerObservationRecord {
    pub id: i64,
    pub player_name: String,
    pub dimension: String,
    pub pos: BlockPos,
    pub kind: String,
    pub detail: String,
    pub observed_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LearnedTrailRecord {
    pub dimension: String,
    pub pos: BlockPos,
    pub traversals: u32,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FailureEpisodeRecord {
    pub id: i64,
    pub bot_name: String,
    pub dimension: String,
    pub pos: BlockPos,
    pub action_kind: String,
    pub target_desc: String,
    pub reason: String,
    pub penalty: f32,
    pub occurred_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LearnedMacroRecord {
    pub macro_key: String,
    pub trigger_context: String,
    pub sequence_json: String,
    pub support_count: u32,
    pub updated_at_ms: u64,
}

pub struct MemoryStore {
    pub(crate) conn: Mutex<Connection>,
}

impl MemoryStore {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        let store = Self { conn: Mutex::new(conn) };
        schema::init_schema(&store.conn.lock())?;
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let store = Self { conn: Mutex::new(conn) };
        schema::init_schema(&store.conn.lock())?;
        Ok(store)
    }
}
