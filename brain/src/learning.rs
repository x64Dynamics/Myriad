use crate::memory::{
    FailureEpisodeRecord, LearnedMacroRecord, MemoryStore, PlayerObservationRecord,
};
use crate::modpack::recipe_graph::RecipeGraph;
use crate::nlu::OfflineNlu;
use dashmap::DashMap;
use myriad_nav::VoxelWorldCache;
use myriad_wire::BlockPos;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LandmarkDto {
    pub kind: String,
    pub label: String,
    pub dimension: String,
    pub pos: BlockPos,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LearningSnapshot {
    pub total_trails: usize,
    pub active_penalties: usize,
    pub observations: Vec<PlayerObservationRecord>,
    pub macros: Vec<LearnedMacroRecord>,
    pub failures: Vec<FailureEpisodeRecord>,
    pub landmarks: Vec<LandmarkDto>,
}

#[derive(Default)]
pub struct LearningEngine {
    player_histories: DashMap<String, VecDeque<(String, String, BlockPos, u64)>>,
    base_chests: RwLock<Vec<(String, BlockPos, u64)>>,
    workstations: RwLock<Vec<(String, String, BlockPos, u64)>>,
}

impl LearningEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn observe_player_event(
        &self,
        memory: &MemoryStore,
        world: &VoxelWorldCache,
        player: &str,
        dim: &str,
        pos: BlockPos,
        kind: &str,
        detail: &str,
        now_ms: u64,
    ) {
        let rec = PlayerObservationRecord {
            id: 0,
            player_name: player.to_string(),
            dimension: dim.to_string(),
            pos,
            kind: kind.to_string(),
            detail: detail.to_string(),
            observed_at_ms: now_ms,
        };
        let _ = memory.record_player_observation(&rec);

        if kind == "trail" {
            world.record_learned_trail(dim, pos);
            let _ = memory.increment_learned_trail(dim, pos, now_ms);
            return;
        }

        let low = detail.to_ascii_lowercase();
        if (kind == "interact_block" || kind == "place_block")
            && (low.contains("chest") || low.contains("barrel") || low.contains("shulker"))
        {
            let mut guard = self.base_chests.write();
            guard.retain(|(d, p, _)| !(d == dim && *p == pos));
            guard.push((dim.to_string(), pos, now_ms));
            if guard.len() > 64 {
                guard.remove(0);
            }
        } else if (kind == "interact_block" || kind == "place_block")
            && (low.contains("crafting_table")
                || low.contains("furnace")
                || low.contains("anvil")
                || low.contains("smoker")
                || low.contains("loom")
                || low.contains("machine"))
        {
            let mut guard = self.workstations.write();
            guard.retain(|(d, _, p, _)| !(d == dim && *p == pos));
            guard.push((dim.to_string(), detail.to_string(), pos, now_ms));
            if guard.len() > 64 {
                guard.remove(0);
            }
        }

        // Rolling workflow sequence macro induction per player
        let mut hist = self
            .player_histories
            .entry(player.to_string())
            .or_insert_with(|| VecDeque::with_capacity(8));
        hist.push_back((kind.to_string(), detail.to_string(), pos, now_ms));
        while hist.len() > 6 {
            hist.pop_front();
        }
        if hist.len() >= 2 {
            let n = hist.len();
            let a = &hist[n - 2];
            let b = &hist[n - 1];
            // Only extract macro when two steps are distinct or form an actionable workflow transition
            if a.0 != b.0 || a.1 != b.1 {
                let trigger = format!("{}:{}", a.0, short_label(&a.1));
                let target = format!("{}:{}", b.0, short_label(&b.1));
                let macro_key = format!("{}->{}", trigger, target);
                let seq_json = serde_json::json!([
                    { "kind": a.0, "detail": a.1 },
                    { "kind": b.0, "detail": b.1 }
                ])
                .to_string();
                let _ = memory.upsert_learned_macro(&macro_key, &trigger, &seq_json, now_ms);
            }
        }
    }

    pub fn record_mistake(
        &self,
        memory: &MemoryStore,
        world: &VoxelWorldCache,
        bot_name: &str,
        dim: &str,
        pos: BlockPos,
        action_kind: &str,
        target_desc: &str,
        reason: &str,
        penalty: f32,
        now_ms: u64,
    ) {
        let ep = FailureEpisodeRecord {
            id: 0,
            bot_name: bot_name.to_string(),
            dimension: dim.to_string(),
            pos,
            action_kind: action_kind.to_string(),
            target_desc: target_desc.to_string(),
            reason: reason.to_string(),
            penalty,
            occurred_at_ms: now_ms,
        };
        let _ = memory.record_failure_episode(&ep);
        world.add_spatial_penalty(dim, pos, 2, penalty, now_ms + 600_000);
    }

    pub fn best_base_chest(&self, dim: &str, near: BlockPos, memory: &MemoryStore) -> Option<BlockPos> {
        let learned = self.base_chests.read();
        let best_learned = learned
            .iter()
            .filter(|(d, _, _)| d == dim)
            .min_by_key(|(_, p, _)| p.manhattan(near))
            .map(|(_, p, _)| *p);
        if best_learned.is_some() {
            return best_learned;
        }
        memory
            .search_storage("")
            .ok()
            .and_then(|rows| {
                rows.into_iter()
                    .filter(|s| s.dimension == dim)
                    .min_by_key(|s| s.pos.manhattan(near))
                    .map(|s| s.pos)
            })
    }

    pub fn hydrate_from_memory(
        &self,
        memory: &MemoryStore,
        world: &VoxelWorldCache,
        recipes: &mut RecipeGraph,
        nlu: &mut OfflineNlu,
        now_ms: u64,
    ) {
        if let Ok(trails) = memory.list_learned_trails(4000) {
            for t in trails {
                let reps = t.traversals.clamp(1, 20);
                for _ in 0..reps {
                    world.record_learned_trail(&t.dimension, t.pos);
                }
            }
        }
        if let Ok(failures) = memory.list_failure_episodes(100) {
            for f in failures {
                // Re-apply recent mistakes (< 10 mins old) into nav penalties
                if now_ms.saturating_sub(f.occurred_at_ms) <= 600_000 {
                    world.add_spatial_penalty(&f.dimension, f.pos, 2, f.penalty, f.occurred_at_ms + 600_000);
                }
            }
        }
        if let Ok(obs) = memory.list_recent_player_observations(150) {
            for o in obs {
                let low = o.detail.to_ascii_lowercase();
                if (o.kind == "interact_block" || o.kind == "place_block")
                    && (low.contains("chest") || low.contains("barrel") || low.contains("shulker"))
                {
                    let mut guard = self.base_chests.write();
                    if !guard.iter().any(|(d, p, _)| d == &o.dimension && *p == o.pos) {
                        guard.push((o.dimension, o.pos, o.observed_at_ms));
                    }
                } else if (o.kind == "interact_block" || o.kind == "place_block")
                    && (low.contains("crafting_table")
                        || low.contains("furnace")
                        || low.contains("anvil")
                        || low.contains("smoker")
                        || low.contains("machine"))
                {
                    let mut guard = self.workstations.write();
                    if !guard.iter().any(|(d, _, p, _)| d == &o.dimension && *p == o.pos) {
                        guard.push((o.dimension, o.detail, o.pos, o.observed_at_ms));
                    }
                }
            }
        }
        if let Ok(saved_recipes) = memory.load_all_modpack_recipes() {
            if !saved_recipes.is_empty() {
                recipes.insert_batch(&saved_recipes);
            }
        }
        if let Ok(catalog) = memory.load_all_modpack_catalog() {
            if !catalog.is_empty() {
                nlu.register_registry_items(&catalog);
            }
        }
    }

    pub fn snapshot(&self, memory: &MemoryStore, world: &VoxelWorldCache, now_ms: u64) -> LearningSnapshot {
        let mut landmarks = Vec::new();
        for (dim, pos, ts) in self.base_chests.read().iter() {
            landmarks.push(LandmarkDto {
                kind: "chest".into(),
                label: "Base Storage Chest".into(),
                dimension: dim.clone(),
                pos: *pos,
                updated_at_ms: *ts,
            });
        }
        for (dim, detail, pos, ts) in self.workstations.read().iter() {
            landmarks.push(LandmarkDto {
                kind: "workstation".into(),
                label: detail.clone(),
                dimension: dim.clone(),
                pos: *pos,
                updated_at_ms: *ts,
            });
        }
        LearningSnapshot {
            total_trails: world.learned_trail_count(),
            active_penalties: world.active_penalty_count(now_ms),
            observations: memory.list_recent_player_observations(40).unwrap_or_default(),
            macros: memory.list_learned_macros(24).unwrap_or_default(),
            failures: memory.list_failure_episodes(30).unwrap_or_default(),
            landmarks,
        }
    }

    pub fn build_world_summary(
        &self,
        memory: &MemoryStore,
        world: &VoxelWorldCache,
        now_ms: u64,
    ) -> serde_json::Value {
        let macros: Vec<String> = memory
            .list_learned_macros(5)
            .unwrap_or_default()
            .into_iter()
            .map(|m| format!("{} (x{})", m.macro_key, m.support_count))
            .collect();
        let mistakes: Vec<String> = memory
            .list_failure_episodes(4)
            .unwrap_or_default()
            .into_iter()
            .map(|f| format!("{}@{},{},{}: {}", f.bot_name, f.pos.x, f.pos.y, f.pos.z, f.reason))
            .collect();
        serde_json::json!({
            "learned_trails": world.learned_trail_count(),
            "active_penalties": world.active_penalty_count(now_ms),
            "learned_macros": macros,
            "recent_mistakes": mistakes,
        })
    }
}

fn short_label(id: &str) -> String {
    id.split(':').next_back().unwrap_or(id).to_string()
}
