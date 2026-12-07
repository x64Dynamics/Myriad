use super::{BrainEngine, ConnectedBotState, DashboardSnapshot, PlayerLiveState};
use crate::bridges::llm_client::{call_direct_llm_planner, PlanAndReplyRequest};
use crate::htn::HtnPlan;
use crate::learning::LearningSnapshot;
use crate::memory::{PendingApprovalRecord, StockRuleRecord, StorageEntryRecord, ZoneRecord};
use crate::modpack::recipe_graph::CraftPlan;
use myriad_nav::ProtectedZone;
use myriad_wire::{BlockPos, BodyKind, HudZoneWire, Vec3d, WireMessage};
use std::collections::HashMap;

impl BrainEngine {
    pub fn build_world_context(&self, sender: &str) -> serde_json::Value {
        let sender_pos = self.player_positions.get(sender).map(|p| p.pos);
        let bots_json: Vec<serde_json::Value> = self
            .bots
            .iter()
            .filter(|b| b.body_kind != BodyKind::HumanClient && b.body_kind != BodyKind::ServerPlugin)
            .map(|b| {
                let near = self.world.summarize_surroundings(&b.dimension, b.pos.to_block_pos(), 8);
                let top_items: Vec<String> = b.slots.iter().filter(|s| s.count > 0 && s.item_id != "minecraft:air")
                    .take(8).map(|s| format!("{} x{}", s.item_id, s.count)).collect();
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
        let players_json: Vec<serde_json::Value> = self.player_positions.iter().map(|p| serde_json::json!({
            "name": p.name, "dimension": p.dimension, "x": p.pos.x, "y": p.pos.y, "z": p.pos.z,
        })).collect();
        let env = self.world_env.read().clone();
        let recent_chat: Vec<serde_json::Value> = self.dialogue_history.read().iter().rev().take(6).cloned().collect::<Vec<_>>()
            .into_iter().rev().map(|t| serde_json::json!({ "sender": t.sender, "text": t.text })).collect();

        let primary_nearby = self.bots.iter()
            .find(|b| b.body_kind != BodyKind::HumanClient && b.body_kind != BodyKind::ServerPlugin)
            .map(|b| self.world.summarize_surroundings(&b.dimension, b.pos.to_block_pos(), 8).into_iter().take(5).map(|(id, _)| id).collect::<Vec<_>>())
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
        let req = PlanAndReplyRequest {
            sender: sender.to_string(),
            message: message.to_string(),
            target_bot: target_bot.map(String::from),
            world_context: self.build_world_context(sender),
        };
        let sidecar = self.llm_sidecar.read().clone();
        if let Some(client) = sidecar {
            if let Ok(resp) = client.plan_and_reply(&req).await {
                return Some(resp);
            }
        }
        let cfg = self.community_config.read().clone();
        if cfg.backend == "ollama" || cfg.backend == "openai_compat" {
            if let Ok(resp) = call_direct_llm_planner(&cfg.backend, &cfg.base_url, &cfg.model, &cfg.api_key, &req).await {
                return Some(resp);
            }
        }
        None
    }

    pub async fn focus_camera_on(&self, bot_name: &str, camera_type: &str) -> serde_json::Value {
        let canonical = self.resolve_bot_name(bot_name).unwrap_or_else(|| bot_name.to_string());
        let target_bot_id = self.bots.get(&canonical).map(|b| b.bot_id.clone())
            .unwrap_or_else(|| format!("entity:{}", canonical.to_ascii_lowercase()));
        let client_name = self.bots.iter().find(|b| b.body_kind == BodyKind::HumanClient)
            .or_else(|| self.bots.iter().find(|b| b.body_kind == BodyKind::HeadlessModdedClient))
            .map(|b| b.bot_name.clone());

        if let Some(cname) = client_name {
            return self.send_universal_command(
                &cname, "camera.focus_entity",
                serde_json::json!({ "entityName": canonical, "botId": target_bot_id, "cameraType": camera_type }),
                1500,
            ).await.unwrap_or_else(|e| serde_json::json!({ "ok": false, "error": e.to_string() }));
        }
        serde_json::json!({ "ok": true, "mode": "voxel_fallback", "focusedEntity": canonical })
    }

    pub async fn clear_camera_focus(&self) -> serde_json::Value {
        let client_name = self.bots.iter().find(|b| b.body_kind == BodyKind::HumanClient)
            .or_else(|| self.bots.iter().find(|b| b.body_kind == BodyKind::HeadlessModdedClient))
            .map(|b| b.bot_name.clone());
        if let Some(cname) = client_name {
            return self.send_universal_command(&cname, "camera.clear_focus", serde_json::json!({}), 1000)
                .await.unwrap_or_else(|e| serde_json::json!({ "ok": false, "error": e.to_string() }));
        }
        serde_json::json!({ "ok": true })
    }

    pub fn push_hud_updates(&self) {
        let summaries: Vec<(String, Vec3d, String)> = self.bots.iter()
            .filter(|b| b.body_kind != BodyKind::HumanClient && b.body_kind != BodyKind::ServerPlugin)
            .map(|b| (b.bot_name.clone(), b.pos, b.active_task.clone().unwrap_or_else(|| "idle".into())))
            .collect();
        let active_path: Vec<BlockPos> = self.bots.iter().flat_map(|b| b.active_waypoints.iter().map(|w| w.pos).collect::<Vec<_>>()).collect();
        let zones: Vec<HudZoneWire> = self.memory.list_zones().unwrap_or_default().into_iter()
            .map(|z| HudZoneWire { name: z.name, kind: z.kind, min: z.min, max: z.max }).collect();
        for b in self.bots.iter() {
            if b.body_kind == BodyKind::HumanClient {
                if let Some(tx) = self.bot_senders.get(&b.bot_name) {
                    let _ = tx.send(WireMessage::HudOverlayUpdate {
                        bot_summaries: summaries.clone(), active_path: active_path.clone(), zones: zones.clone(),
                    });
                }
            }
        }
    }

    pub fn snapshot(&self) -> DashboardSnapshot {
        let now = Self::now_ms();
        let bots: Vec<ConnectedBotState> = self.bots.iter().map(|b| {
            let mut cloned = b.clone();
            cloned.camera_source = match self.video_frames.get(&cloned.bot_name) {
                Some(frame) if now.saturating_sub(frame.timestamp_ms) <= 6000 => "opengl_3d".into(),
                _ => "voxel_pov".into(),
            };
            if let Some(soc) = self.social_states.get(&cloned.bot_name) {
                cloned.mood = soc.mood.clone();
                if cloned.activity.is_empty() { cloned.activity = soc.activity.clone(); }
            }
            cloned
        }).collect();
        let players: Vec<PlayerLiveState> = self.player_positions.iter().map(|p| p.clone()).collect();
        let mut htn_plans: Vec<HtnPlan> = self.htn_plans.iter().map(|h| h.clone()).collect();
        htn_plans.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms));
        let mut pending_approvals: Vec<PendingApprovalRecord> = self.pending_approvals.iter().map(|a| a.clone()).collect();
        pending_approvals.sort_by(|a, b| b.created_at_ms.cmp(&a.created_at_ms));

        DashboardSnapshot {
            bots,
            players,
            world_env: self.world_env.read().clone(),
            contracts: self.contracts.read().clone(),
            chat: self.chat_feed.read().clone(),
            zones: self.memory.list_zones().unwrap_or_default(),
            storage: self.memory.search_storage("").unwrap_or_default(),
            stock_rules: self.memory.list_stock_rules().unwrap_or_default(),
            recipe_count: self.recipes.read().recipe_count(),
            loaded_sections: self.world.section_count(),
            autonomy_profile: self.safety.read().profile.as_str().to_string(),
            ai_config: self.public_ai_config(),
            lan_worlds: self.spawner.list_lan_worlds(now),
            htn_plans,
            pending_approvals,
        }
    }

    pub fn learning_snapshot(&self) -> LearningSnapshot {
        self.learning.snapshot(&self.memory, &self.world, Self::now_ms())
    }

    pub fn modpack_overview(&self, query: Option<&str>) -> serde_json::Value {
        let rec = self.recipes.read();
        let catalog_count = self.memory.modpack_catalog_count().unwrap_or(0);
        let quests_count = self.quests.read().len();
        let mods: Vec<serde_json::Value> = rec.mod_breakdown().into_iter().take(24)
            .map(|(mod_id, count)| serde_json::json!({ "mod_id": mod_id, "count": count })).collect();
        let machines: Vec<serde_json::Value> = rec.machine_breakdown().into_iter().take(24)
            .map(|(machine, count)| serde_json::json!({ "machine": machine, "count": count })).collect();
        serde_json::json!({
            "recipe_count": rec.recipe_count(),
            "catalog_count": catalog_count,
            "quests_count": quests_count,
            "mods": mods,
            "machines": machines,
            "sample_recipes": rec.sample_recipes(query, 40),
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
            if b.body_kind == BodyKind::HumanClient || b.body_kind == BodyKind::ServerPlugin { continue; }
            for s in &b.slots {
                if s.count > 0 && s.item_id != "minecraft:air" {
                    *stock.entry(s.item_id.clone()).or_insert(0) += s.count as u32;
                }
            }
        }
        if let Ok(stored) = self.memory.search_storage("") {
            for row in stored {
                if row.count > 0 { *stock.entry(row.item_id).or_insert(0) += row.count; }
            }
        }
        self.recipes.read().solve_crafting_plan(&norm_id, qty, &stock, None)
    }

    pub fn seed_demo_world(&self) {
        self.world.fill_flat_ground("minecraft:overworld", -32, 32, 63, -32, 32);
        let _ = self.memory.upsert_zone(&ZoneRecord {
            name: "MainBase".into(), kind: "base".into(), dimension: "minecraft:overworld".into(),
            min: BlockPos::new(-16, 60, -16), max: BlockPos::new(16, 80, 16),
        });
        let _ = self.memory.upsert_zone(&ZoneRecord {
            name: "PlayerMonument".into(), kind: "protected".into(), dimension: "minecraft:overworld".into(),
            min: BlockPos::new(20, 62, 20), max: BlockPos::new(28, 74, 28),
        });
        self.world.add_protected_zone(ProtectedZone {
            name: "PlayerMonument".into(), dim: "minecraft:overworld".into(),
            min: BlockPos::new(20, 62, 20), max: BlockPos::new(28, 74, 28),
        });
        let _ = self.memory.upsert_storage_entry(&StorageEntryRecord {
            container_id: "base-ores-1".into(), container_kind: "chest".into(), dimension: "minecraft:overworld".into(),
            pos: BlockPos::new(2, 64, 2), label: "[Ores & Metals]".into(), item_id: "minecraft:iron_ingot".into(),
            count: 384, category: "ores_metals".into(), mod_id: "minecraft".into(), updated_at_ms: Self::now_ms(),
        });
        let _ = self.memory.upsert_storage_entry(&StorageEntryRecord {
            container_id: "base-kit-1".into(), container_kind: "chest".into(), dimension: "minecraft:overworld".into(),
            pos: BlockPos::new(-2, 64, 2), label: "[Player Kit Chest]".into(), item_id: "minecraft:torch".into(),
            count: 256, category: "misc".into(), mod_id: "minecraft".into(), updated_at_ms: Self::now_ms(),
        });
        let _ = self.memory.upsert_stock_rule(&StockRuleRecord {
            item_id: "minecraft:torch".into(), target_qty: 256, priority: 5, is_player_kit: true,
        });
        let _ = self.memory.upsert_stock_rule(&StockRuleRecord {
            item_id: "gt:lv_circuit".into(), target_qty: 64, priority: 4, is_player_kit: false,
        });
        let _ = self.events_tx.send("snapshot".to_string());
    }
}
