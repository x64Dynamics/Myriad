use anyhow::Result;
use myriad_wire::{BlockPos, RecipeEntryWire};
use parking_lot::Mutex;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZoneRecord {
    pub name: String,
    pub kind: String, // "base", "work", "protected", "danger"
    pub dimension: String,
    pub min: BlockPos,
    pub max: BlockPos,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageEntryRecord {
    pub container_id: String,
    pub container_kind: String, // "chest", "barrel", "drawer", "shulker", "ae2"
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
    pub status: String, // "pending" | "approved" | "denied"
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
    conn: Mutex<Connection>,
}

impl MemoryStore {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        let store = Self {
            conn: Mutex::new(conn),
        };
        store.init_schema()?;
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let store = Self {
            conn: Mutex::new(conn),
        };
        store.init_schema()?;
        Ok(store)
    }

    fn init_schema(&self) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS zones (
                name TEXT PRIMARY KEY,
                kind TEXT NOT NULL,
                dimension TEXT NOT NULL,
                min_x INTEGER NOT NULL, min_y INTEGER NOT NULL, min_z INTEGER NOT NULL,
                max_x INTEGER NOT NULL, max_y INTEGER NOT NULL, max_z INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS storage_index (
                container_id TEXT NOT NULL,
                container_kind TEXT NOT NULL,
                dimension TEXT NOT NULL,
                x INTEGER NOT NULL, y INTEGER NOT NULL, z INTEGER NOT NULL,
                label TEXT NOT NULL,
                item_id TEXT NOT NULL,
                count INTEGER NOT NULL,
                category TEXT NOT NULL,
                mod_id TEXT NOT NULL,
                updated_at_ms INTEGER NOT NULL,
                PRIMARY KEY (container_id, item_id)
            );
            CREATE TABLE IF NOT EXISTS stock_rules (
                item_id TEXT PRIMARY KEY,
                target_qty INTEGER NOT NULL,
                priority INTEGER NOT NULL,
                is_player_kit INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS probed_machines (
                block_id TEXT PRIMARY KEY,
                schema_json TEXT NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS death_beacons (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                bot_name TEXT NOT NULL,
                dimension TEXT NOT NULL,
                x INTEGER NOT NULL, y INTEGER NOT NULL, z INTEGER NOT NULL,
                cause TEXT NOT NULL,
                died_at_ms INTEGER NOT NULL,
                recovered INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS audit_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                actor TEXT NOT NULL,
                event_type TEXT NOT NULL,
                detail TEXT NOT NULL,
                created_at_ms INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS nlu_traces (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                raw_text TEXT NOT NULL,
                intent_json TEXT NOT NULL,
                target_bot TEXT,
                confidence REAL NOT NULL,
                created_at_ms INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS htn_plans (
                plan_id TEXT PRIMARY KEY,
                contract_id TEXT NOT NULL,
                bot_name TEXT NOT NULL,
                plan_json TEXT NOT NULL,
                status TEXT NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS pending_approvals (
                approval_id TEXT PRIMARY KEY,
                requester TEXT NOT NULL,
                action_summary TEXT NOT NULL,
                item_id TEXT NOT NULL,
                qty INTEGER NOT NULL,
                contract_json TEXT NOT NULL,
                status TEXT NOT NULL,
                created_at_ms INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS player_observations (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                player_name TEXT NOT NULL,
                dimension TEXT NOT NULL,
                x INTEGER NOT NULL, y INTEGER NOT NULL, z INTEGER NOT NULL,
                kind TEXT NOT NULL,
                detail TEXT NOT NULL,
                observed_at_ms INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS learned_trails (
                dimension TEXT NOT NULL,
                x INTEGER NOT NULL, y INTEGER NOT NULL, z INTEGER NOT NULL,
                traversals INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL,
                PRIMARY KEY (dimension, x, y, z)
            );
            CREATE TABLE IF NOT EXISTS failure_episodes (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                bot_name TEXT NOT NULL,
                dimension TEXT NOT NULL,
                x INTEGER NOT NULL, y INTEGER NOT NULL, z INTEGER NOT NULL,
                action_kind TEXT NOT NULL,
                target_desc TEXT NOT NULL,
                reason TEXT NOT NULL,
                penalty REAL NOT NULL,
                occurred_at_ms INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS learned_macros (
                macro_key TEXT PRIMARY KEY,
                trigger_context TEXT NOT NULL,
                sequence_json TEXT NOT NULL,
                support_count INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS modpack_recipes (
                recipe_id TEXT PRIMARY KEY,
                machine_type TEXT NOT NULL,
                recipe_json TEXT NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS modpack_catalog (
                item_id TEXT PRIMARY KEY,
                display_name TEXT NOT NULL,
                mod_id TEXT NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );
            ",
        )?;
        Ok(())
    }

    pub fn upsert_zone(&self, z: &ZoneRecord) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO zones (name, kind, dimension, min_x, min_y, min_z, max_x, max_y, max_z)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(name) DO UPDATE SET kind=?2, dimension=?3, min_x=?4, min_y=?5, min_z=?6, max_x=?7, max_y=?8, max_z=?9",
            params![z.name, z.kind, z.dimension, z.min.x, z.min.y, z.min.z, z.max.x, z.max.y, z.max.z],
        )?;
        Ok(())
    }

    pub fn list_zones(&self) -> Result<Vec<ZoneRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT name, kind, dimension, min_x, min_y, min_z, max_x, max_y, max_z FROM zones",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(ZoneRecord {
                name: r.get(0)?,
                kind: r.get(1)?,
                dimension: r.get(2)?,
                min: BlockPos::new(r.get(3)?, r.get(4)?, r.get(5)?),
                max: BlockPos::new(r.get(6)?, r.get(7)?, r.get(8)?),
            })
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn upsert_storage_entry(&self, e: &StorageEntryRecord) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO storage_index
             (container_id, container_kind, dimension, x, y, z, label, item_id, count, category, mod_id, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(container_id, item_id) DO UPDATE SET
               container_kind=?2, dimension=?3, x=?4, y=?5, z=?6, label=?7, count=?9, category=?10, mod_id=?11, updated_at_ms=?12",
            params![
                e.container_id,
                e.container_kind,
                e.dimension,
                e.pos.x,
                e.pos.y,
                e.pos.z,
                e.label,
                e.item_id,
                e.count,
                e.category,
                e.mod_id,
                e.updated_at_ms as i64
            ],
        )?;
        Ok(())
    }

    pub fn search_storage(&self, query: &str) -> Result<Vec<StorageEntryRecord>> {
        let conn = self.conn.lock();
        let pattern = format!("%{}%", query.to_ascii_lowercase());
        let mut stmt = conn.prepare(
            "SELECT container_id, container_kind, dimension, x, y, z, label, item_id, count, category, mod_id, updated_at_ms
             FROM storage_index
             WHERE lower(item_id) LIKE ?1 OR lower(category) LIKE ?1 OR lower(mod_id) LIKE ?1 OR lower(label) LIKE ?1
             ORDER BY count DESC",
        )?;
        let rows = stmt.query_map([pattern], |r| {
            Ok(StorageEntryRecord {
                container_id: r.get(0)?,
                container_kind: r.get(1)?,
                dimension: r.get(2)?,
                pos: BlockPos::new(r.get(3)?, r.get(4)?, r.get(5)?),
                label: r.get(6)?,
                item_id: r.get(7)?,
                count: r.get::<_, i64>(8)? as u32,
                category: r.get(9)?,
                mod_id: r.get(10)?,
                updated_at_ms: r.get::<_, i64>(11)? as u64,
            })
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn total_stock_of(&self, item_id: &str) -> Result<u32> {
        let conn = self.conn.lock();
        let sum: Option<i64> = conn.query_row(
            "SELECT SUM(count) FROM storage_index WHERE item_id = ?1",
            [item_id],
            |r| r.get(0),
        )?;
        Ok(sum.unwrap_or(0).max(0) as u32)
    }

    pub fn upsert_stock_rule(&self, rule: &StockRuleRecord) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO stock_rules (item_id, target_qty, priority, is_player_kit)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(item_id) DO UPDATE SET target_qty=?2, priority=?3, is_player_kit=?4",
            params![rule.item_id, rule.target_qty, rule.priority, if rule.is_player_kit { 1 } else { 0 }],
        )?;
        Ok(())
    }

    pub fn list_stock_rules(&self) -> Result<Vec<StockRuleRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT item_id, target_qty, priority, is_player_kit FROM stock_rules")?;
        let rows = stmt.query_map([], |r| {
            Ok(StockRuleRecord {
                item_id: r.get(0)?,
                target_qty: r.get::<_, i64>(1)? as u32,
                priority: r.get::<_, i64>(2)? as u8,
                is_player_kit: r.get::<_, i64>(3)? != 0,
            })
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn save_probed_machine(&self, block_id: &str, schema_json: &str, updated_at_ms: u64) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO probed_machines (block_id, schema_json, updated_at_ms) VALUES (?1, ?2, ?3)
             ON CONFLICT(block_id) DO UPDATE SET schema_json=?2, updated_at_ms=?3",
            params![block_id, schema_json, updated_at_ms as i64],
        )?;
        Ok(())
    }

    pub fn get_probed_machine(&self, block_id: &str) -> Result<Option<String>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT schema_json FROM probed_machines WHERE block_id = ?1")?;
        let mut rows = stmt.query([block_id])?;
        if let Some(row) = rows.next()? {
            return Ok(Some(row.get(0)?));
        }
        Ok(None)
    }

    pub fn record_death(&self, d: &DeathBeaconRecord) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO death_beacons (bot_name, dimension, x, y, z, cause, died_at_ms, recovered)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![d.bot_name, d.dimension, d.pos.x, d.pos.y, d.pos.z, d.cause, d.died_at_ms as i64, if d.recovered { 1 } else { 0 }],
        )?;
        Ok(())
    }

    pub fn log_audit(&self, actor: &str, event_type: &str, detail: &str, created_at_ms: u64) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO audit_events (actor, event_type, detail, created_at_ms) VALUES (?1, ?2, ?3, ?4)",
            params![actor, event_type, detail, created_at_ms as i64],
        )?;
        Ok(())
    }

    pub fn record_nlu_trace(
        &self,
        raw_text: &str,
        intent_json: &str,
        target_bot: Option<&str>,
        confidence: f32,
        created_at_ms: u64,
    ) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO nlu_traces (raw_text, intent_json, target_bot, confidence, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![raw_text, intent_json, target_bot, confidence, created_at_ms as i64],
        )?;
        Ok(())
    }

    pub fn export_nlu_traces(&self) -> Result<Vec<NluTraceRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, raw_text, intent_json, target_bot, confidence, created_at_ms FROM nlu_traces ORDER BY id ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(NluTraceRecord {
                id: r.get(0)?,
                raw_text: r.get(1)?,
                intent_json: r.get(2)?,
                target_bot: r.get(3)?,
                confidence: r.get::<_, f64>(4)? as f32,
                created_at_ms: r.get::<_, i64>(5)? as u64,
            })
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn upsert_htn_plan(
        &self,
        plan_id: &str,
        contract_id: &str,
        bot_name: &str,
        plan_json: &str,
        status: &str,
        updated_at_ms: u64,
    ) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO htn_plans (plan_id, contract_id, bot_name, plan_json, status, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(plan_id) DO UPDATE SET
               contract_id=?2, bot_name=?3, plan_json=?4, status=?5, updated_at_ms=?6",
            params![plan_id, contract_id, bot_name, plan_json, status, updated_at_ms as i64],
        )?;
        Ok(())
    }

    pub fn list_active_htn_plans(&self) -> Result<Vec<String>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT plan_json FROM htn_plans WHERE status != 'completed' ORDER BY updated_at_ms DESC",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn delete_htn_plan(&self, plan_id: &str) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM htn_plans WHERE plan_id = ?1", [plan_id])?;
        Ok(())
    }

    pub fn upsert_pending_approval(&self, rec: &PendingApprovalRecord) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO pending_approvals (approval_id, requester, action_summary, item_id, qty, contract_json, status, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(approval_id) DO UPDATE SET
               requester=?2, action_summary=?3, item_id=?4, qty=?5, contract_json=?6, status=?7",
            params![
                rec.approval_id,
                rec.requester,
                rec.action_summary,
                rec.item_id,
                rec.qty,
                rec.contract_json,
                rec.status,
                rec.created_at_ms as i64
            ],
        )?;
        Ok(())
    }

    pub fn list_pending_approvals(&self) -> Result<Vec<PendingApprovalRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT approval_id, requester, action_summary, item_id, qty, contract_json, status, created_at_ms
             FROM pending_approvals ORDER BY created_at_ms DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(PendingApprovalRecord {
                approval_id: r.get(0)?,
                requester: r.get(1)?,
                action_summary: r.get(2)?,
                item_id: r.get(3)?,
                qty: r.get::<_, i64>(4)? as u32,
                contract_json: r.get(5)?,
                status: r.get(6)?,
                created_at_ms: r.get::<_, i64>(7)? as u64,
            })
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn resolve_pending_approval_db(&self, approval_id: &str, status: &str) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE pending_approvals SET status = ?2 WHERE approval_id = ?1",
            params![approval_id, status],
        )?;
        Ok(())
    }

    pub fn record_player_observation(&self, rec: &PlayerObservationRecord) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO player_observations (player_name, dimension, x, y, z, kind, detail, observed_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                rec.player_name,
                rec.dimension,
                rec.pos.x,
                rec.pos.y,
                rec.pos.z,
                rec.kind,
                rec.detail,
                rec.observed_at_ms as i64
            ],
        )?;
        Ok(())
    }

    pub fn list_recent_player_observations(&self, limit: usize) -> Result<Vec<PlayerObservationRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, player_name, dimension, x, y, z, kind, detail, observed_at_ms
             FROM player_observations ORDER BY observed_at_ms DESC, id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit as i64], |r| {
            Ok(PlayerObservationRecord {
                id: r.get(0)?,
                player_name: r.get(1)?,
                dimension: r.get(2)?,
                pos: BlockPos::new(r.get(3)?, r.get(4)?, r.get(5)?),
                kind: r.get(6)?,
                detail: r.get(7)?,
                observed_at_ms: r.get::<_, i64>(8)? as u64,
            })
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn increment_learned_trail(&self, dim: &str, pos: BlockPos, now_ms: u64) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO learned_trails (dimension, x, y, z, traversals, updated_at_ms)
             VALUES (?1, ?2, ?3, ?4, 1, ?5)
             ON CONFLICT(dimension, x, y, z) DO UPDATE SET
               traversals = MIN(1000, learned_trails.traversals + 1),
               updated_at_ms = ?5",
            params![dim, pos.x, pos.y, pos.z, now_ms as i64],
        )?;
        Ok(())
    }

    pub fn list_learned_trails(&self, limit: usize) -> Result<Vec<LearnedTrailRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT dimension, x, y, z, traversals, updated_at_ms
             FROM learned_trails ORDER BY traversals DESC, updated_at_ms DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit as i64], |r| {
            Ok(LearnedTrailRecord {
                dimension: r.get(0)?,
                pos: BlockPos::new(r.get(1)?, r.get(2)?, r.get(3)?),
                traversals: r.get::<_, i64>(4)? as u32,
                updated_at_ms: r.get::<_, i64>(5)? as u64,
            })
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn record_failure_episode(&self, f: &FailureEpisodeRecord) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO failure_episodes (bot_name, dimension, x, y, z, action_kind, target_desc, reason, penalty, occurred_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                f.bot_name,
                f.dimension,
                f.pos.x,
                f.pos.y,
                f.pos.z,
                f.action_kind,
                f.target_desc,
                f.reason,
                f.penalty as f64,
                f.occurred_at_ms as i64
            ],
        )?;
        Ok(())
    }

    pub fn list_failure_episodes(&self, limit: usize) -> Result<Vec<FailureEpisodeRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, bot_name, dimension, x, y, z, action_kind, target_desc, reason, penalty, occurred_at_ms
             FROM failure_episodes ORDER BY occurred_at_ms DESC, id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit as i64], |r| {
            Ok(FailureEpisodeRecord {
                id: r.get(0)?,
                bot_name: r.get(1)?,
                dimension: r.get(2)?,
                pos: BlockPos::new(r.get(3)?, r.get(4)?, r.get(5)?),
                action_kind: r.get(6)?,
                target_desc: r.get(7)?,
                reason: r.get(8)?,
                penalty: r.get::<_, f64>(9)? as f32,
                occurred_at_ms: r.get::<_, i64>(10)? as u64,
            })
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn upsert_learned_macro(
        &self,
        macro_key: &str,
        trigger_context: &str,
        sequence_json: &str,
        now_ms: u64,
    ) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO learned_macros (macro_key, trigger_context, sequence_json, support_count, updated_at_ms)
             VALUES (?1, ?2, ?3, 1, ?4)
             ON CONFLICT(macro_key) DO UPDATE SET
               support_count = learned_macros.support_count + 1,
               updated_at_ms = ?4",
            params![macro_key, trigger_context, sequence_json, now_ms as i64],
        )?;
        Ok(())
    }

    pub fn list_learned_macros(&self, limit: usize) -> Result<Vec<LearnedMacroRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT macro_key, trigger_context, sequence_json, support_count, updated_at_ms
             FROM learned_macros ORDER BY support_count DESC, updated_at_ms DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit as i64], |r| {
            Ok(LearnedMacroRecord {
                macro_key: r.get(0)?,
                trigger_context: r.get(1)?,
                sequence_json: r.get(2)?,
                support_count: r.get::<_, i64>(3)? as u32,
                updated_at_ms: r.get::<_, i64>(4)? as u64,
            })
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn upsert_modpack_recipes_batch(&self, batch: &[RecipeEntryWire], now_ms: u64) -> Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO modpack_recipes (recipe_id, machine_type, recipe_json, updated_at_ms)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(recipe_id) DO UPDATE SET
                   machine_type=?2, recipe_json=?3, updated_at_ms=?4",
            )?;
            for r in batch {
                if let Ok(json) = serde_json::to_string(r) {
                    stmt.execute(params![r.recipe_id, r.machine_type, json, now_ms as i64])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn load_all_modpack_recipes(&self) -> Result<Vec<RecipeEntryWire>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT recipe_json FROM modpack_recipes")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for json_res in rows.flatten() {
            if let Ok(r) = serde_json::from_str::<RecipeEntryWire>(&json_res) {
                out.push(r);
            }
        }
        Ok(out)
    }

    pub fn upsert_modpack_catalog_batch(&self, items: &[(String, String)], now_ms: u64) -> Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO modpack_catalog (item_id, display_name, mod_id, updated_at_ms)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(item_id) DO UPDATE SET
                   display_name=?2, mod_id=?3, updated_at_ms=?4",
            )?;
            for (id, name) in items {
                let mod_id = id.split(':').next().unwrap_or("minecraft");
                stmt.execute(params![id, name, mod_id, now_ms as i64])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn load_all_modpack_catalog(&self) -> Result<Vec<(String, String)>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT item_id, display_name FROM modpack_catalog")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn modpack_catalog_count(&self) -> Result<usize> {
        let conn = self.conn.lock();
        let cnt: i64 = conn.query_row("SELECT COUNT(*) FROM modpack_catalog", [], |r| r.get(0))?;
        Ok(cnt.max(0) as usize)
    }
}
