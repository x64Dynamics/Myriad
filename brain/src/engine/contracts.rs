use super::autonomy::build_policy_obs;
use super::BrainEngine;
use crate::bridges::llm_client::ProceduralStepDto;
use crate::cnp::{
    run_contract_negotiation, BotBidSnapshot, Contract, ContractKind, ContractStatus,
    NegotiationOutcome,
};
use crate::htn::{build_bot_nav_capabilities, compute_resilient_waypoints_with_caps, step_htn_plan, HtnPlan, HtnStepContext};
use crate::nlu::{IntentKind, ParsedIntent};
use crate::roles::SkillDomain;
use myriad_wire::{BodyKind, Vec3d, WireMessage};
use std::collections::HashMap;

impl BrainEngine {
    pub fn resolve_approval(&self, approval_id: &str, approved: bool, actor: &str) -> anyhow::Result<String> {
        let mut entry = self
            .pending_approvals
            .get_mut(approval_id)
            .ok_or_else(|| anyhow::anyhow!("Unknown approval id '{}'", approval_id))?;
        if entry.status != "pending" {
            return Ok(format!("[Safety Gate] Approval #{} already resolved as '{}'.", approval_id, entry.status));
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
                    approval_id, summary, actor, out.winner.as_deref().unwrap_or("queued")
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
            for mut old_plan in self.htn_plans.iter_mut() {
                if old_plan.bot_name == *winner_name && old_plan.status == "running" {
                    old_plan.status = "completed".into();
                }
            }

            contract.status = ContractStatus::Assigned;
            contract.assigned_bot = Some(winner_name.clone());

            let base_chest = self.learning.best_base_chest(&contract.dimension, contract.target_pos.to_block_pos(), &self.memory);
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
                    &self.world, &bot.dimension, bot.pos, target_block,
                    if contract.requires_inventory_space { 2 } else { 1 }, &caps,
                );
                bot.active_waypoints = waypoints.clone();

                let mut htn = HtnPlan::compile_from_contract(&contract, &bot, base_chest, now);
                if let Some(ref cplan) = craft_plan_opt {
                    htn.apply_craft_plan(cplan, now);
                }
                if let Ok(pj) = serde_json::to_string(&htn) {
                    let _ = self.memory.upsert_htn_plan(&htn.plan_id, &htn.contract_id, &htn.bot_name, &pj, &htn.status, htn.updated_at_ms);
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
        let fallback_chest = self.memory.search_storage("").ok().and_then(|v| v.first().map(|s| s.pos));
        let now = Self::now_ms();
        let player_map: HashMap<String, (String, Vec3d)> = self
            .player_positions
            .iter()
            .map(|e| (e.name.clone(), (e.dimension.clone(), e.pos)))
            .collect();
        let ctx = HtnStepContext { player_positions: &player_map };

        let mut plan_ids: Vec<String> = self
            .htn_plans
            .iter()
            .filter(|e| e.status == "running")
            .map(|e| e.plan_id.clone())
            .collect();
        plan_ids.sort();

        for pid in plan_ids {
            let Some(mut plan_ref) = self.htn_plans.get_mut(&pid) else { continue };
            let Some(bot_state) = self.bots.get(&plan_ref.bot_name).map(|b| b.clone()) else { continue };
            if bot_state.paused {
                continue;
            }
            let base_chest = self.learning.best_base_chest(&bot_state.dimension, bot_state.pos.to_block_pos(), &self.memory).or(fallback_chest);
            let mut seq_gen = || self.next_seq();
            let (wires, completed) = step_htn_plan(
                plan_ref.value_mut(), &bot_state, &self.world, base_chest, &ctx, &mut seq_gen, now,
            );

            let bot_name = plan_ref.bot_name.clone();
            let contract_id = plan_ref.contract_id.clone();
            let plan_title = plan_ref.title.clone();
            let status = plan_ref.status.clone();
            let plan_json = serde_json::to_string(plan_ref.value()).unwrap_or_default();
            drop(plan_ref);

            let is_protocol = self
                .bots
                .get(&bot_name)
                .map(|b| b.body_kind == BodyKind::Protocol)
                .unwrap_or(false);
            if let Some(tx) = self.bot_senders.get(&bot_name) {
                for w in wires {
                    if let WireMessage::SetWaypointPath { ref nodes, .. } = w {
                        if let Some(mut bot) = self.bots.get_mut(&bot_name) {
                            bot.active_waypoints = nodes.clone();
                        }
                    }
                    if let WireMessage::SendChatOut { mut message } = w {
                        self.push_chat(&bot_name, &message, "bot");
                        self.social_states.entry(bot_name.clone()).or_default().record_reply(&message, now);
                        if is_protocol && message.starts_with('[') {
                            if let Some(close) = message.find(']') {
                                let body = message[close + 1..].trim_start();
                                if !body.is_empty() {
                                    message = body.to_string();
                                }
                            }
                        }
                        let _ = tx.send(WireMessage::SendChatOut { message });
                    } else {
                        let _ = tx.send(w);
                    }
                }
            }

            let _ = self.memory.upsert_htn_plan(&pid, &contract_id, &bot_name, &plan_json, &status, now);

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
                let next_obs = build_policy_obs(&self.world, &bot_state, &self.player_positions, base_chest.is_some(), false);
                self.neural.record_outcome_reward(&bot_name, 1.0, Some(&next_obs), &self.memory, now);
                let _ = self.events_tx.send("contracts".to_string());
            }
        }
    }

    pub fn contract_from_intent(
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
            IntentKind::ComeToPlayer => (format!("Come to {}", sender), ContractKind::MoveTo { pos, label: sender.to_string() }, SkillDomain::Courier, 8, false, Some(pos)),
            IntentKind::GoToCoords { pos: target_p, label } => (format!("Walk to {}", label), ContractKind::MoveTo { pos: *target_p, label: label.clone() }, SkillDomain::Courier, 8, false, Some(*target_p)),
            IntentKind::ExploreArea { radius, .. } => (format!("Explore {}m frontier", radius), ContractKind::ExploreArea { origin: pos.to_block_pos(), radius: *radius }, SkillDomain::Courier, 8, false, None),
            IntentKind::HuntHostiles { radius } => (format!("Hunt hostiles ({}m)", radius), ContractKind::HuntHostiles { radius: *radius }, SkillDomain::Combat, 8, false, None),
            IntentKind::DropItems { item, qty } => (format!("Drop items to {}", sender), ContractKind::DropItems { player: sender.to_string(), item: item.clone(), qty: *qty }, SkillDomain::Courier, 8, false, Some(pos)),
            IntentKind::CollectPlayerLoot => (format!("Collect dropped loot from {}", sender), ContractKind::CollectPlayerLoot { player: sender.to_string() }, SkillDomain::Courier, 7, true, Some(pos)),
            IntentKind::BringItems { item, qty } => (format!("Deliver {}x {} to {}", qty, item, sender), ContractKind::BringItems { player: sender.to_string(), item_query: item.clone(), qty: *qty }, SkillDomain::Courier, 8, true, Some(pos)),
            IntentKind::SortStorage { mode } => (format!("Sort base storage ({})", mode), ContractKind::SortStorage { container_pos: None, mode: mode.clone() }, SkillDomain::Courier, 8, false, None),
            IntentKind::MineResource { item, qty } => (format!("Gather {}x {}", qty, item), ContractKind::MineResource { item_id: item.clone(), qty: *qty }, SkillDomain::Mining, 8, true, None),
            IntentKind::QuarryArea { depth_y } => (format!("Excavate quarry (target Y={})", depth_y), ContractKind::BuildSchematic { name: "quarry".into(), origin: pos.to_block_pos() }, SkillDomain::Mining, 8, true, None),
            IntentKind::BuildSchematic { name, origin } => (format!("Build schematic {}", name), ContractKind::BuildSchematic { name: name.clone(), origin: origin.unwrap_or_else(|| pos.to_block_pos()) }, SkillDomain::Building, 8, true, None),
            IntentKind::WireRedstone { circuit, count } => (format!("Wire redstone {} (x{})", circuit, count), ContractKind::BuildSchematic { name: circuit.clone(), origin: pos.to_block_pos() }, SkillDomain::Redstone, 8, true, None),
            IntentKind::DiagnoseRedstone { origin } => ("Diagnose redstone circuit".into(), ContractKind::DiagnoseRedstone { origin: origin.unwrap_or_else(|| pos.to_block_pos()) }, SkillDomain::Redstone, 8, false, None),
            IntentKind::CraftItem { item, qty } => (format!("Craft {}x {}", qty, item), ContractKind::CraftAndStock { item_id: item.clone(), qty: *qty }, SkillDomain::TechFactory, 8, true, None),
            IntentKind::BalanceFactory => ("Balance factory power & inputs".into(), ContractKind::BalanceFactory { area_origin: pos.to_block_pos() }, SkillDomain::TechFactory, 8, false, None),
            IntentKind::HarvestFarm { crop } => ("Harvest & replant farm".into(), ContractKind::HarvestFarm { crop_filter: crop.clone() }, SkillDomain::Farming, 8, true, None),
            IntentKind::RollVillager { enchantment, min_level } => (format!("Roll villager for {} {}", enchantment, min_level), ContractKind::RollVillager { enchantment: enchantment.clone(), min_level: *min_level }, SkillDomain::Building, 8, false, None),
            IntentKind::RescueTeammate { bot_name } => (format!("Rescue {}'s drops", bot_name), ContractKind::RescueTeammate { fallen_bot: bot_name.clone() }, SkillDomain::Combat, 9, true, None),
            IntentKind::FollowPlayer => (format!("Follow {}", sender), ContractKind::FollowPlayer { player: sender.to_string() }, SkillDomain::Courier, 8, false, Some(pos)),
            IntentKind::GuardPlayer => (format!("Guard {}", sender), ContractKind::GuardPlayer { player: sender.to_string() }, SkillDomain::Combat, 8, false, Some(pos)),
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
}

pub fn infer_domain_from_steps(steps: &[ProceduralStepDto]) -> SkillDomain {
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
