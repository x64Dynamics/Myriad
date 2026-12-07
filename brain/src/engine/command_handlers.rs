use super::BrainEngine;
use crate::bridges::messaging::AlertMessage;
use crate::cnp::{Contract, ContractKind, ContractStatus, NegotiationOutcome};
use crate::community::{generate_casual_conversation_candidates, DialogueTurn};
use crate::nlu::IntentKind;
use crate::roles::SkillDomain;
use myriad_wire::{BodyKind, Vec3d, WireMessage};

impl BrainEngine {
    pub(crate) fn autonomous_bot_names(&self) -> Vec<String> {
        self.bots
            .iter()
            .filter(|b| b.body_kind != BodyKind::HumanClient && b.body_kind != BodyKind::ServerPlugin)
            .map(|b| b.bot_name.clone())
            .collect()
    }

    pub(crate) fn record_dialogue_turn(&self, sender: &str, text: &str, timestamp_ms: u64) {
        let mut hist = self.dialogue_history.write();
        if hist.len() >= 20 {
            hist.pop_front();
        }
        hist.push_back(DialogueTurn {
            sender: sender.to_string(),
            text: text.to_string(),
            timestamp_ms,
        });
    }

    pub(crate) fn handle_chat_conversation(
        &self,
        sender: &str,
        raw_text: &str,
        message: &str,
        kind: &str,
        target_bot: Option<String>,
        now: u64,
        replies: &mut Vec<String>,
    ) {
        let speaker = target_bot
            .and_then(|t| self.resolve_bot_name(&t))
            .or_else(|| self.autonomous_bot_names().into_iter().next());
        if let Some(bot_name) = speaker {
            if let Some(tx) = self.bot_senders.get(&bot_name) {
                let _ = tx.send(WireMessage::UniversalCommand {
                    action_id: self.next_seq(),
                    action_kind: "bot.look_at".into(),
                    payload_json: serde_json::json!({ "player": sender, "greet": true }).to_string(),
                });
            }
            if kind == "ai_reply" {
                let formatted = if message.starts_with('[') {
                    message.to_string()
                } else {
                    format!("[{}] {}", bot_name, message)
                };
                self.social_states.entry(bot_name).or_default().record_reply(&formatted, now);
                replies.push(formatted);
            } else if let Some(b) = self.bots.get(&bot_name) {
                let env = self.world_env.read().clone();
                let near = self.world.summarize_surroundings(&b.dimension, b.pos.to_block_pos(), 8);
                let mut social = self.social_states.entry(bot_name.clone()).or_default();
                let cands = generate_casual_conversation_candidates(
                    &b.bot_name,
                    &b.role.preset_name,
                    sender,
                    raw_text,
                    (b.pos.x, b.pos.y, b.pos.z),
                    b.active_task.as_deref(),
                    b.health,
                    b.food,
                    &near,
                    env.is_day,
                );
                replies.push(social.pick_unique(&cands, self.next_seq(), now));
            }
        } else {
            replies.push(format!(
                "[Myriad] Hey {}! Connect a companion with '/myriad join Kyro' or the Dashboard to bring the camp to life.",
                sender
            ));
        }
    }

    pub(crate) fn handle_help_or_unknown(
        &self,
        sender: &str,
        raw: &str,
        dimension: &str,
        resolved_pos: Vec3d,
        target_bot: Option<String>,
        replies: &mut Vec<String>,
        negotiation: &mut Option<NegotiationOutcome>,
        now: u64,
    ) {
        let sender_hp = self.player_positions.get(sender).map(|p| p.health).unwrap_or(20.0);
        let low_raw = raw.to_ascii_lowercase();
        if sender_hp < 12.0 || low_raw.contains("help me") || low_raw.contains("danger") {
            let guard_contract = Contract {
                id: format!("c-help-guard-{}", self.next_seq()),
                title: format!("Assist & Guard {}", sender),
                kind: ContractKind::GuardPlayer { player: sender.to_string() },
                required_domain: SkillDomain::Combat,
                priority: 9,
                dimension: dimension.to_string(),
                target_pos: resolved_pos,
                requester: sender.to_string(),
                preferred_bot: target_bot,
                requires_inventory_space: false,
                status: ContractStatus::Open,
                assigned_bot: None,
                created_at_ms: now,
            };
            let outcome = self.dispatch_contract(guard_contract);
            replies.extend(outcome.chat_announcements.clone());
            *negotiation = Some(outcome);
            return;
        }

        let bot_summaries: Vec<String> = self
            .bots
            .iter()
            .filter(|b| b.body_kind != BodyKind::HumanClient && b.body_kind != BodyKind::ServerPlugin)
            .map(|b| format!("{} ({})", b.bot_name, b.active_task.as_deref().unwrap_or("idle")))
            .collect();
        if bot_summaries.is_empty() {
            replies.push("[Myriad] Commands: '/myriad join Kyro', 'come here', 'follow me', 'chop 8 oak logs', 'craft iron pickaxe', 'sort chests', 'stop', 'status'.".into());
        } else {
            replies.push(format!(
                "[Myriad] Active squad: {}. Try: 'come here', 'follow me', 'chop 8 oak logs', 'craft torch', 'sort chests', 'harvest farm', 'stop', 'status'.",
                bot_summaries.join(", ")
            ));
        }
    }

    pub(crate) fn notify_approval_bridges(&self, aid: &str, reason: &str) {
        let bridges = self.messaging_bridges.read().clone();
        if !bridges.is_empty() {
            let alert = AlertMessage {
                severity: "warning".into(),
                title: format!("Safety Approval Required ({})", aid),
                body: format!("{}\nReply 'approve {}' or click Approve in Dashboard.", reason, aid),
            };
            tokio::spawn(async move {
                for br in bridges {
                    let _ = br.send_alert(&alert).await;
                }
            });
        }
    }

    pub(crate) fn maybe_dispatch_collab_support(
        &self,
        sender: &str,
        intent: &IntentKind,
        pos: Vec3d,
        dim: &str,
        winner: &str,
        now: u64,
    ) {
        let support_kind = match intent {
            IntentKind::MineResource { item, qty } if *qty >= 8 => Some((
                format!("Assist {} gathering {}x {}", winner, (*qty / 2).max(2), item),
                ContractKind::MineResource { item_id: item.clone(), qty: (*qty / 2).max(2) },
                SkillDomain::Mining,
            )),
            IntentKind::CraftItem { item, qty } if *qty >= 8 => Some((
                format!("Scout & gather spare materials for {} ({})", winner, item),
                ContractKind::CollectPlayerLoot { player: winner.to_string() },
                SkillDomain::Courier,
            )),
            _ => None,
        };
        let Some((title, kind, domain)) = support_kind else {
            return;
        };
        let second_idle = self
            .bots
            .iter()
            .find(|b| {
                b.body_kind != BodyKind::HumanClient
                    && b.body_kind != BodyKind::ServerPlugin
                    && !b.paused
                    && b.active_task.is_none()
                    && !b.bot_name.eq_ignore_ascii_case(winner)
            })
            .map(|b| b.bot_name.clone());
        if let Some(mate) = second_idle {
            let support = Contract {
                id: format!("c-collab-{}", self.next_seq()),
                title,
                kind,
                required_domain: domain,
                priority: 5,
                dimension: dim.to_string(),
                target_pos: pos,
                requester: sender.to_string(),
                preferred_bot: Some(mate),
                requires_inventory_space: true,
                status: ContractStatus::Open,
                assigned_bot: None,
                created_at_ms: now,
            };
            let _ = self.dispatch_contract(support);
        }
    }
}
