use super::{BrainEngine, CommandResponse, PlayerLiveState};
use crate::cnp::{Contract, ContractKind, ContractStatus};
use crate::community::generate_casual_conversation_candidates;
use crate::memory::{PendingApprovalRecord, StockRuleRecord};
use crate::modpack::strategy::StrategyEvaluator;
use crate::neural::NeuralIntentClass;
use crate::nlu::rules::{extract_coords, extract_item, extract_quantity};
use crate::nlu::{IntentKind, ParsedIntent};
use crate::safety::SafetyVerdict;
use myriad_wire::{BodyKind, Vec3d};

impl BrainEngine {
    pub async fn process_command(
        &self,
        sender: &str,
        text: &str,
        sender_pos: Option<Vec3d>,
        dimension: &str,
    ) -> CommandResponse {
        let now = Self::now_ms();
        if self.is_non_human_agent_name(sender) {
            return CommandResponse {
                intent: ParsedIntent {
                    intent: IntentKind::StatusReport,
                    confidence: 0.0,
                    target_bot: None,
                    raw_text: text.to_string(),
                    trace_tags: vec!["ignored_agent_sender".into()],
                },
                negotiation: None,
                ranked_strategies: Vec::new(),
                replies: Vec::new(),
            };
        }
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
        self.record_dialogue_turn(sender, text, now);

        let mut parsed = self.nlu.read().parse(text);
        let is_explicit_help = matches!(parsed.intent, IntentKind::HelpOrUnknown { .. })
            && parsed.trace_tags.iter().any(|t| t == "help");

        if !is_explicit_help
            && ((matches!(parsed.intent, IntentKind::HelpOrUnknown { .. }))
                || (matches!(parsed.intent, IntentKind::ChatConversation { .. }) && parsed.confidence < 0.45))
        {
            let (cls, conf) = self.neural.classify_chat(text);
            if conf >= 0.55 && cls != NeuralIntentClass::Help {
                let cleaned = text.trim().to_ascii_lowercase();
                let tokens: Vec<&str> = cleaned.split_whitespace().collect();
                let nlu_guard = self.nlu.read();
                let item = extract_item(&nlu_guard, &cleaned);
                let qty = extract_quantity(&cleaned, &tokens);
                let coords = extract_coords(&tokens);
                drop(nlu_guard);
                parsed.intent = IntentKind::from_neural_class(cls, item, qty, coords, text);
                parsed.confidence = conf;
                parsed.trace_tags.push("neural_intent".into());
            }
        }

        let ai_cfg = self.community_config.read().clone();
        let has_external_llm = ai_cfg.backend == "ollama" || ai_cfg.backend == "openai_compat";
        let is_instant_control = is_explicit_help
            || matches!(
                parsed.intent,
                IntentKind::ApproveAction { .. }
                    | IntentKind::PauseBot
                    | IntentKind::ResumeBot
                    | IntentKind::StopTask
                    | IntentKind::CompareStrategies { .. }
                    | IntentKind::MaintainStock { .. }
            )
            || (matches!(parsed.intent, IntentKind::ComeToPlayer) && parsed.confidence >= 0.90);

        let needs_ai_planner = !is_instant_control
            && (has_external_llm
                || parsed.confidence < 0.85
                || matches!(parsed.intent, IntentKind::ChatConversation { .. } | IntentKind::HelpOrUnknown { .. }));

        if needs_ai_planner {
            if let Some(ai_resp) = self.query_procedural_ai(sender, text, parsed.target_bot.as_deref()).await {
                let has_actionable = ai_resp.steps.iter().any(|s| s.action != "look_at" && s.action != "chat");
                if has_actionable {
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

        if let Some(ncls) = parsed.intent.to_neural_class() {
            self.neural.reinforce_intent(text, ncls, &self.memory, now);
        }

        let _ = self.memory.record_nlu_trace(
            text, &format!("{:?}", parsed.intent), parsed.target_bot.as_deref(), parsed.confidence, now,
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
                    let near = self.world.summarize_surroundings(&b.dimension, b.pos.to_block_pos(), 8);
                    let mut social = self.social_states.entry(b.bot_name.clone()).or_default();
                    let cands = generate_casual_conversation_candidates(
                        &b.bot_name, &b.role.preset_name, sender, text,
                        (b.pos.x, b.pos.y, b.pos.z), b.active_task.as_deref(), b.health, b.food, &near, env.is_day,
                    );
                    replies.push(social.pick_unique(&cands, self.next_seq(), now));
                }
                if count == 0 {
                    replies.push("[Myriad] No autonomous players are connected yet. Click 'Connect Autonomous Player' in Dashboard or run '/myriad join Kyro'.".into());
                }
            }
            IntentKind::StopTask => {
                let stopped = self.stop_bot_tasks(parsed.target_bot.as_deref());
                for name in &stopped {
                    self.neural.record_outcome_reward(name, -0.5, None, &self.memory, now);
                }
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
                    for n in self.autonomous_bot_names() {
                        self.set_bot_paused(&n, true);
                    }
                    replies.push("[Myriad] Paused all bots in the squad.".into());
                }
            }
            IntentKind::ResumeBot => {
                if let Some(ref target) = parsed.target_bot {
                    self.set_bot_paused(target, false);
                    replies.push(format!("[{}] Resumed - back on duty.", target));
                } else {
                    for n in self.autonomous_bot_names() {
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
                    item_id: item.clone(), target_qty: *qty, priority: 4, is_player_kit: false,
                });
                replies.push(format!("[Myriad] Added stock threshold: keep {}x {} buffered at base.", qty, item));
            }
            IntentKind::ApproveAction { approval_id, approved } => {
                if approval_id == "all" {
                    let ids: Vec<String> = self.pending_approvals.iter().filter(|e| e.status == "pending").map(|e| e.approval_id.clone()).collect();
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
                self.handle_chat_conversation(sender, text, message, kind, parsed.target_bot.clone(), now, &mut replies);
            }
            IntentKind::ProceduralPlan { summary, steps, reply } => {
                let mut blocked_step: Option<(String, u32, String)> = None;
                for st in steps {
                    if st.action == "craft" {
                        if let Some(ref item) = st.item {
                            let qty = st.qty.unwrap_or(1);
                            if let SafetyVerdict::RequiresPlayerApproval(reason) =
                                self.safety.read().check_material_spend(item, qty, false)
                            {
                                blocked_step = Some((item.clone(), qty, reason));
                                break;
                            }
                        }
                    }
                }
                let mut contract = Contract {
                    id: format!("c-{}", self.next_seq()),
                    title: summary.clone(),
                    kind: ContractKind::ProceduralSteps { steps: steps.clone() },
                    required_domain: super::contracts::infer_domain_from_steps(steps),
                    priority: 8,
                    dimension: dimension.to_string(),
                    target_pos: resolved_pos,
                    requester: sender.to_string(),
                    preferred_bot: parsed.target_bot.clone(),
                    requires_inventory_space: false,
                    status: ContractStatus::Open,
                    assigned_bot: None,
                    created_at_ms: now,
                };
                if let Some((item_id, qty, reason)) = blocked_step {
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
                    self.pending_approvals.insert(aid.clone(), rec);
                    self.contracts.write().push(contract);
                    self.notify_approval_bridges(&aid, &reason);
                    replies.push(format!(
                        "[Safety Gate] Approval #{} needed ({}) - click Approve on Dashboard or type 'approve {}'.",
                        aid, reason, aid
                    ));
                    let _ = self.events_tx.send("approvals".to_string());
                } else {
                    let outcome = self.dispatch_contract(contract);
                    if let Some(ref w) = outcome.winner {
                        let clean_reply = if reply.starts_with('[') {
                            reply.split_once(']').map(|(_, rest)| rest.trim()).unwrap_or(reply.as_str())
                        } else {
                            reply.as_str()
                        };
                        let final_line = format!("[{}] {}", w, clean_reply);
                        self.social_states.entry(w.clone()).or_default().record_reply(&final_line, now);
                        replies.push(final_line);
                    } else {
                        replies.extend(outcome.chat_announcements.clone());
                    }
                    negotiation = Some(outcome);
                }
            }
            IntentKind::HelpOrUnknown { raw } => {
                self.handle_help_or_unknown(sender, raw, dimension, resolved_pos, parsed.target_bot.clone(), &mut replies, &mut negotiation, now);
            }
            _ => {
                if self.autonomous_bot_names().is_empty() {
                    if let Some((mc_addr, mc_version)) = self.active_mc_server.read().clone() {
                        let join_name = parsed.target_bot.clone().unwrap_or_else(|| "Kyro".to_string());
                        let brain_addr = self.wire_addr_advertised.read().clone();
                        if self.spawner.spawn_protocol_bot(
                            join_name.clone(), "miner".into(), mc_addr, mc_version, brain_addr, None,
                        ).is_ok() {
                            self.notify_coordinators_agent(&join_name, true);
                        }
                    }
                }
                if let Some(mut contract) = self.contract_from_intent(sender, &parsed, Some(resolved_pos), dimension) {
                    let safety_gate = if let IntentKind::CraftItem { item, qty } = &parsed.intent {
                        match self.safety.read().check_material_spend(item, *qty, false) {
                            SafetyVerdict::RequiresPlayerApproval(reason) => Some((item.clone(), *qty, reason)),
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
                        self.pending_approvals.insert(aid.clone(), rec);
                        self.contracts.write().push(contract);
                        self.notify_approval_bridges(&aid, &reason);
                        replies.push(format!(
                            "[Safety Gate] Approval #{} needed ({}) - click Approve on Dashboard or type 'approve {}'.",
                            aid, reason, aid
                        ));
                        let _ = self.events_tx.send("approvals".to_string());
                    } else {
                        let collab_intent = parsed.intent.clone();
                        let outcome = self.dispatch_contract(contract);
                        for ann in &outcome.chat_announcements {
                            replies.push(ann.clone());
                        }
                        if let Some(ref winner) = outcome.winner {
                            self.maybe_dispatch_collab_support(sender, &collab_intent, resolved_pos, dimension, winner, now);
                        }
                        negotiation = Some(outcome);
                    }
                }
            }
        }

        for r in &replies {
            self.push_chat("Myriad", r, "negotiation");
            self.deliver_chat_to_world(r);
            self.record_dialogue_turn("Bot", r, Self::now_ms());
        }

        CommandResponse { intent: parsed, negotiation, ranked_strategies, replies }
    }
}
