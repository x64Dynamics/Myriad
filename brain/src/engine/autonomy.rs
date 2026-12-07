use super::{BrainEngine, ConnectedBotState, PlayerLiveState};
use crate::cnp::{Contract, ContractKind, ContractStatus};
use crate::community::generate_ambient_banter_candidates;
use crate::htn::{build_bot_nav_capabilities, compute_resilient_waypoints_with_caps};
use crate::modpack::autopilot::IdleAutopilot;
use crate::neural::{AutonomousAction, PolicyStateObservation};
use crate::roles::SkillDomain;
use dashmap::DashMap;
use myriad_nav::VoxelWorldCache;
use myriad_wire::{BlockPos, BodyKind, Vec3d, WireMessage};
use std::sync::atomic::Ordering;

impl BrainEngine {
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
                let cooldown = self.autonomy_cooldown_until_ms.get(&b.bot_name).map(|v| *v).unwrap_or(0);
                b.body_kind != BodyKind::HumanClient
                    && b.body_kind != BodyKind::ServerPlugin
                    && !b.paused
                    && b.active_task.is_none()
                    && now >= cooldown
            })
            .map(|b| b.clone())
            .collect();

        if idle_bots.is_empty() {
            return;
        }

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
            if !env.is_day && chosen.role.preset_name == "combat" {
                let _ = tx.send(WireMessage::UniversalCommand {
                    action_id: self.next_seq(),
                    action_kind: "bot.attack_nearest_hostile".into(),
                    payload_json: serde_json::json!({ "radius": 12.0 }).to_string(),
                });
            }

            let anchor = self
                .player_positions
                .iter()
                .find(|p| p.dimension == chosen.dimension)
                .map(|p| p.pos)
                .unwrap_or(chosen.pos);
            let angle = (((seq * 73) % 360) as f64).to_radians();
            let radius = 6.0 + ((seq % 7) as f64);
            let target = BlockPos::new(
                (anchor.x + angle.cos() * radius).floor() as i32,
                anchor.y.round() as i32,
                (anchor.z + angle.sin() * radius).floor() as i32,
            );
            let caps = build_bot_nav_capabilities(chosen, now);
            let waypoints = compute_resilient_waypoints_with_caps(
                &self.world, &chosen.dimension, chosen.pos, target, 2, &caps,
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

        if cfg.chatter_mode != "off" {
            let cooldown_ms = if cfg.chatter_mode == "lively" { 30_000 } else { 65_000 };
            let last_global = self.last_global_banter_ms.load(Ordering::Relaxed);
            if now.saturating_sub(last_global) >= cooldown_ms && !self.player_positions.is_empty() {
                self.last_global_banter_ms.store(now, Ordering::Relaxed);
                let near = self.world.summarize_surroundings(&chosen.dimension, chosen.pos.to_block_pos(), 8);
                let teammate = idle_bots.iter().find(|b| b.bot_name != chosen.bot_name).map(|b| b.bot_name.as_str());
                let mut social = self.social_states.entry(chosen.bot_name.clone()).or_default();
                let cands = generate_ambient_banter_candidates(&chosen.bot_name, &chosen.role.preset_name, teammate, env.is_day, &near);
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
        let now = Self::now_ms();
        let idle_bots: Vec<ConnectedBotState> = self
            .bots
            .iter()
            .filter(|b| {
                let cooldown = self.autonomy_cooldown_until_ms.get(&b.bot_name).map(|v| *v).unwrap_or(0);
                b.active_task.is_none()
                    && !b.paused
                    && b.body_kind != BodyKind::HumanClient
                    && b.body_kind != BodyKind::ServerPlugin
                    && now >= cooldown
            })
            .map(|b| b.clone())
            .collect();
        if idle_bots.is_empty() {
            return 0;
        }

        let profile = self.safety.read().profile;
        let recipes = self.recipes.read();
        let quests = self.quests.read();
        let recs = IdleAutopilot::evaluate_idle_work(
            profile, &self.memory, &recipes, &quests, Vec3d::new(0.5, 64.0, 0.5), now,
        );
        drop(recipes);
        drop(quests);

        let mut dispatched = 0usize;
        for r in recs.into_iter().take(2) {
            let out = self.dispatch_contract(r.contract);
            if out.winner.is_some() {
                dispatched += 1;
            }
        }

        let any_busy = self.bots.iter().any(|b| b.active_task.is_some());
        let has_chest = self.memory.search_storage("").map(|v| !v.is_empty()).unwrap_or(false);
        for bot in idle_bots {
            if self.bots.get(&bot.bot_name).map(|b| b.active_task.is_some()).unwrap_or(true) {
                continue;
            }
            let obs = build_policy_obs(&self.world, &bot, &self.player_positions, has_chest, any_busy);
            let (action, _conf) = self.neural.choose_autonomous_action(&bot.bot_name, &obs, now);
            let contract = self.contract_for_neural_action(&bot, action, now);
            let out = self.dispatch_contract(contract);
            if out.winner.is_some() {
                dispatched += 1;
            }
        }
        dispatched
    }

    fn contract_for_neural_action(&self, bot: &ConnectedBotState, action: AutonomousAction, now: u64) -> Contract {
        let id = format!("c-neural-{}", self.next_seq());
        let (title, kind, domain) = match action {
            AutonomousAction::GatherWood => ("Gather oak logs for base progression".into(), ContractKind::MineResource { item_id: "minecraft:oak_log".into(), qty: 6 }, SkillDomain::Mining),
            AutonomousAction::CraftPlanksAndTable => ("Craft planks & crafting table".into(), ContractKind::CraftAndStock { item_id: "minecraft:oak_planks".into(), qty: 8 }, SkillDomain::TechFactory),
            AutonomousAction::CraftWoodPickaxe => ("Craft wooden pickaxe".into(), ContractKind::CraftAndStock { item_id: "minecraft:wooden_pickaxe".into(), qty: 1 }, SkillDomain::TechFactory),
            AutonomousAction::MineCobblestone => ("Mine cobblestone for tools".into(), ContractKind::MineResource { item_id: "minecraft:cobblestone".into(), qty: 12 }, SkillDomain::Mining),
            AutonomousAction::CraftStoneTools => ("Craft stone pickaxe upgrade".into(), ContractKind::CraftAndStock { item_id: "minecraft:stone_pickaxe".into(), qty: 1 }, SkillDomain::TechFactory),
            AutonomousAction::MineCoalAndIron => ("Mine coal & iron ore veins".into(), ContractKind::MineResource { item_id: "minecraft:iron_ore".into(), qty: 8 }, SkillDomain::Mining),
            AutonomousAction::SmeltOres => ("Smelt raw ores into ingots".into(), ContractKind::CraftAndStock { item_id: "minecraft:iron_ingot".into(), qty: 4 }, SkillDomain::TechFactory),
            AutonomousAction::HarvestNearbyFood => ("Harvest nearby crops for food".into(), ContractKind::HarvestFarm { crop_filter: None }, SkillDomain::Farming),
            AutonomousAction::OrganizeBaseChest => ("Organize base storage chest".into(), ContractKind::SortStorage { container_pos: None, mode: "by_category".into() }, SkillDomain::Courier),
            AutonomousAction::AssistTeammateContract => ("Assist teammate with supplies".into(), ContractKind::ExploreArea { origin: bot.pos.to_block_pos(), radius: 14 }, SkillDomain::Scout),
            AutonomousAction::ScoutUnexploredChunk => ("Scout nearby frontier".into(), ContractKind::ExploreArea { origin: bot.pos.to_block_pos(), radius: 18 }, SkillDomain::Scout),
            AutonomousAction::PatrolAndClearHostiles => ("Patrol perimeter for hostiles".into(), ContractKind::HuntHostiles { radius: 14 }, SkillDomain::Combat),
        };
        Contract {
            id,
            title,
            kind,
            required_domain: domain,
            priority: 3,
            dimension: bot.dimension.clone(),
            target_pos: bot.pos,
            requester: "NeuralPolicy".into(),
            preferred_bot: Some(bot.bot_name.clone()),
            requires_inventory_space: true,
            status: ContractStatus::Open,
            assigned_bot: None,
            created_at_ms: now,
        }
    }
}

pub fn build_policy_obs(
    world: &VoxelWorldCache,
    bot: &ConnectedBotState,
    players: &DashMap<String, PlayerLiveState>,
    has_chest: bool,
    teammate_busy: bool,
) -> PolicyStateObservation {
    let mut logs = 0u32;
    let mut planks = 0u32;
    let mut cobble = 0u32;
    let mut iron_ore = 0u32;
    let mut ingots = 0u32;
    let mut food_items = 0u32;
    let mut tool_tier = 0.0f32;
    let mut has_table = 0.0f32;
    let mut occupied = 0usize;

    for s in &bot.slots {
        if s.count == 0 || s.item_id == "minecraft:air" {
            continue;
        }
        if s.slot >= 0 && s.slot < 36 {
            occupied += 1;
        }
        let low = s.item_id.to_ascii_lowercase();
        if low.contains("log") { logs += s.count; }
        if low.contains("planks") { planks += s.count; }
        if low.contains("cobblestone") || low == "minecraft:stone" { cobble += s.count; }
        if low.contains("iron_ore") || low.contains("raw_iron") { iron_ore += s.count; }
        if low.contains("ingot") { ingots += s.count; }
        if low.contains("bread") || low.contains("beef") || low.contains("apple") || low.contains("carrot") { food_items += s.count; }
        if low.contains("crafting_table") { has_table = 1.0; }
        if low.contains("netherite_pickaxe") { tool_tier = tool_tier.max(1.0); }
        else if low.contains("diamond_pickaxe") { tool_tier = tool_tier.max(0.8); }
        else if low.contains("iron_pickaxe") { tool_tier = tool_tier.max(0.6); }
        else if low.contains("stone_pickaxe") { tool_tier = tool_tier.max(0.4); }
        else if low.contains("wooden_pickaxe") { tool_tier = tool_tier.max(0.2); }
    }

    let near = world.summarize_surroundings(&bot.dimension, bot.pos.to_block_pos(), 12);
    let has_near = |pat: &str| if near.iter().any(|(id, _)| id.contains(pat)) { 1.0 } else { 0.0 };
    let human_nearby = if players.iter().any(|p| p.dimension == bot.dimension && p.pos.distance(bot.pos) < 32.0) { 1.0 } else { 0.0 };

    PolicyStateObservation {
        health_norm: (bot.health / 20.0).clamp(0.0, 1.0),
        food_norm: (bot.food as f32 / 20.0).clamp(0.0, 1.0),
        free_slots_norm: (36usize.saturating_sub(occupied) as f32 / 36.0).clamp(0.0, 1.0),
        logs_norm: (logs as f32 / 16.0).min(1.0),
        planks_norm: (planks as f32 / 32.0).min(1.0),
        cobble_norm: (cobble as f32 / 32.0).min(1.0),
        iron_ore_norm: (iron_ore as f32 / 16.0).min(1.0),
        ingots_norm: (ingots as f32 / 16.0).min(1.0),
        food_items_norm: (food_items as f32 / 16.0).min(1.0),
        tool_tier_norm: tool_tier,
        has_table,
        near_logs: has_near("_log"),
        near_ores: has_near("_ore"),
        near_crops: has_near("wheat"),
        near_chest: if has_chest || has_near("chest") > 0.5 { 1.0 } else { 0.0 },
        near_hostiles: 0.0,
        human_nearby,
        teammate_busy: if teammate_busy { 1.0 } else { 0.0 },
    }
}
