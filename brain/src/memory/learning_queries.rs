use super::{
    FailureEpisodeRecord, LearnedMacroRecord, LearnedTrailRecord, MemoryStore,
    PlayerObservationRecord,
};
use anyhow::Result;
use myriad_wire::{BlockPos, RecipeEntryWire};
use rusqlite::params;

impl MemoryStore {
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

    pub fn save_neural_weights(&self, model_name: &str, weights_json: &str, now_ms: u64) -> Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO neural_weights (model_name, weights_json, updated_at_ms)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(model_name) DO UPDATE SET
               weights_json=?2, updated_at_ms=?3",
            params![model_name, weights_json, now_ms as i64],
        )?;
        Ok(())
    }

    pub fn load_neural_weights(&self, model_name: &str) -> Result<Option<String>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT weights_json FROM neural_weights WHERE model_name = ?1")?;
        let mut rows = stmt.query([model_name])?;
        if let Some(row) = rows.next()? {
            return Ok(Some(row.get(0)?));
        }
        Ok(None)
    }
}
