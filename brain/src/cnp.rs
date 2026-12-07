use crate::bridges::llm_client::ProceduralStepDto;
use crate::community::format_contract_ack;
use crate::roles::{BotRoleProfile, SkillDomain};
use myriad_wire::{BlockPos, ItemStackWire, Vec3d};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ContractKind {
    CollectPlayerLoot { player: String },
    PeerLootHandoff { miner_bot: String },
    BringItems { player: String, item_query: String, qty: u32 },
    SortStorage { container_pos: Option<BlockPos>, mode: String },
    MineResource { item_id: String, qty: u32 },
    BuildSchematic { name: String, origin: BlockPos },
    DiagnoseRedstone { origin: BlockPos },
    CraftAndStock { item_id: String, qty: u32 },
    BalanceFactory { area_origin: BlockPos },
    HarvestFarm { crop_filter: Option<String> },
    RollVillager { enchantment: String, min_level: u16 },
    RescueTeammate { fallen_bot: String },
    FollowPlayer { player: String },
    GuardPlayer { player: String },
    MoveTo { pos: Vec3d, label: String },
    ExploreArea { origin: BlockPos, radius: u32 },
    HuntHostiles { radius: u32 },
    DropItems { player: String, item: Option<String>, qty: Option<u32> },
    ProceduralSteps { steps: Vec<ProceduralStepDto> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Contract {
    pub id: String,
    pub title: String,
    pub kind: ContractKind,
    pub required_domain: SkillDomain,
    pub priority: u8,
    pub dimension: String,
    pub target_pos: Vec3d,
    pub requester: String,
    pub preferred_bot: Option<String>,
    pub requires_inventory_space: bool,
    pub status: ContractStatus,
    pub assigned_bot: Option<String>,
    pub created_at_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContractStatus {
    Open,
    Assigned,
    InProgress,
    Completed,
    QueuedBusy,
    BlockedSafety,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotBidSnapshot {
    pub bot_id: String,
    pub bot_name: String,
    pub dimension: String,
    pub pos: Vec3d,
    pub profile: BotRoleProfile,
    pub active_task: Option<String>,
    pub active_priority: u8,
    pub paused: bool,
    pub slots: Vec<ItemStackWire>,
}

impl BotBidSnapshot {
    pub fn free_slot_count(&self) -> usize {
        let occupied = self.slots.iter().filter(|s| s.count > 0 && s.slot >= 0 && s.slot < 36).count();
        36usize.saturating_sub(occupied)
    }

    pub fn has_nested_storage(&self) -> bool {
        self.slots.iter().any(|s| {
            s.item_id.contains("shulker_box")
                || s.item_id.contains("backpack")
                || s.item_id.contains("ender_chest")
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum BidDecision {
    Accept {
        bot_name: String,
        score: f32,
        eta_seconds: f32,
        distance_blocks: f32,
    },
    Decline {
        bot_name: String,
        reason: String,
        distance_blocks: f32,
        ask_for_delegate: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NegotiationOutcome {
    pub contract_id: String,
    pub winner: Option<String>,
    pub bids: Vec<BidDecision>,
    pub chat_announcements: Vec<String>,
}

pub fn evaluate_bid(bot: &BotBidSnapshot, contract: &Contract) -> BidDecision {
    let dist = if bot.dimension == contract.dimension {
        bot.pos.distance(contract.target_pos) as f32
    } else {
        500.0
    };
    let eta = (dist / 4.3).max(0.5);

    if bot.paused {
        return BidDecision::Decline {
            bot_name: bot.bot_name.clone(),
            reason: "currently paused".into(),
            distance_blocks: dist,
            ask_for_delegate: false,
        };
    }

    let explicitly_requested = contract
        .preferred_bot
        .as_deref()
        .map(|p| p.eq_ignore_ascii_case(&bot.bot_name))
        .unwrap_or(false);

    if let Some(ref task) = bot.active_task {
        let suppress_preempt = if explicitly_requested {
            false
        } else {
            (bot.active_priority >= contract.priority
                && bot.active_priority >= bot.profile.interruptible_threshold)
                || bot.active_priority >= contract.priority
        };
        if suppress_preempt {
            return BidDecision::Decline {
                bot_name: bot.bot_name.clone(),
                reason: format!("busy with {}", task),
                distance_blocks: dist,
                ask_for_delegate: true,
            };
        }
    }

    let general_order = matches!(
        contract.kind,
        ContractKind::MoveTo { .. }
            | ContractKind::FollowPlayer { .. }
            | ContractKind::ExploreArea { .. }
            | ContractKind::GuardPlayer { .. }
            | ContractKind::DropItems { .. }
            | ContractKind::ProceduralSteps { .. }
    );
    let role_w = bot.profile.weight_for(contract.required_domain);
    if bot.profile.strict_specialist && role_w < 0.50 && !explicitly_requested && !general_order {
        return BidDecision::Decline {
            bot_name: bot.bot_name.clone(),
            reason: format!(
                "strict {} specialist ({:?} outside role)",
                bot.profile.preset_name, contract.required_domain
            ),
            distance_blocks: dist,
            ask_for_delegate: true,
        };
    }

    let free_slots = bot.free_slot_count();
    if contract.requires_inventory_space && free_slots == 0 && !bot.has_nested_storage() {
        return BidDecision::Decline {
            bot_name: bot.bot_name.clone(),
            reason: "inventory is completely full".into(),
            distance_blocks: dist,
            ask_for_delegate: true,
        };
    }

    let idle_bonus = if bot.active_task.is_none() { 0.32 } else { 0.0 };
    let cap_fit = if contract.requires_inventory_space {
        ((free_slots as f32 / 36.0) + if bot.has_nested_storage() { 0.15 } else { 0.0 }).min(1.0) * 0.20
    } else {
        0.15
    };
    let dist_penalty = (dist / 400.0).min(0.45);
    let preference_bonus = if explicitly_requested { 2.0 } else { 0.0 };
    let score = (role_w * 0.45) + idle_bonus + cap_fit + preference_bonus - dist_penalty;

    BidDecision::Accept {
        bot_name: bot.bot_name.clone(),
        score,
        eta_seconds: eta,
        distance_blocks: dist,
    }
}

pub fn run_contract_negotiation(
    bots: &[BotBidSnapshot],
    contract: &Contract,
) -> NegotiationOutcome {
    let mut bids: Vec<BidDecision> = bots.iter().map(|b| evaluate_bid(b, contract)).collect();

    let mut best_winner: Option<(String, f32, f32, f32)> = None;
    let mut declined_nearest: Option<(String, String, f32, bool)> = None;

    for bid in &bids {
        match bid {
            BidDecision::Accept {
                bot_name,
                score,
                eta_seconds,
                distance_blocks,
            } => {
                if best_winner
                    .as_ref()
                    .map(|(_, best_s, _, _)| *score > *best_s)
                    .unwrap_or(true)
                {
                    best_winner = Some((bot_name.clone(), *score, *eta_seconds, *distance_blocks));
                }
            }
            BidDecision::Decline {
                bot_name,
                reason,
                distance_blocks,
                ask_for_delegate,
            } => {
                if declined_nearest
                    .as_ref()
                    .map(|(_, _, d, _)| *distance_blocks < *d)
                    .unwrap_or(true)
                {
                    declined_nearest = Some((
                        bot_name.clone(),
                        reason.clone(),
                        *distance_blocks,
                        *ask_for_delegate,
                    ));
                }
            }
        }
    }

    let mut human_preempted = false;
    if best_winner.is_none() && contract.priority >= 7 {
        let candidate = contract
            .preferred_bot
            .as_deref()
            .and_then(|pref| {
                bots.iter()
                    .find(|b| !b.paused && b.bot_name.eq_ignore_ascii_case(pref))
            })
            .or_else(|| {
                bots.iter()
                    .filter(|b| !b.paused)
                    .min_by(|a, b| {
                        let da = if a.dimension == contract.dimension {
                            a.pos.distance(contract.target_pos)
                        } else {
                            500.0
                        };
                        let db = if b.dimension == contract.dimension {
                            b.pos.distance(contract.target_pos)
                        } else {
                            500.0
                        };
                        da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                    })
            });
        if let Some(chosen) = candidate {
            let dist = if chosen.dimension == contract.dimension {
                chosen.pos.distance(contract.target_pos) as f32
            } else {
                500.0
            };
            let eta = (dist / 4.3).max(0.5);
            best_winner = Some((chosen.bot_name.clone(), 1.0, eta, dist));
            human_preempted = true;
            for b in &mut bids {
                if let BidDecision::Decline { bot_name, .. } = b {
                    if bot_name == &chosen.bot_name {
                        *b = BidDecision::Accept {
                            bot_name: chosen.bot_name.clone(),
                            score: 1.0,
                            eta_seconds: eta,
                            distance_blocks: dist,
                        };
                    }
                }
            }
        }
    }

    bids.sort_by(|a, b| {
        let sa = match a {
            BidDecision::Accept { score, .. } => *score,
            BidDecision::Decline { .. } => -10.0,
        };
        let sb = match b {
            BidDecision::Accept { score, .. } => *score,
            BidDecision::Decline { .. } => -10.0,
        };
        sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut chat_announcements = Vec::new();
    if !human_preempted && contract.priority < 8 {
        if let Some((ref decl_name, ref reason, decl_dist, ask_delegate)) = declined_nearest {
            let winner_dist = best_winner
                .as_ref()
                .map(|(_, _, _, d)| *d)
                .unwrap_or(f32::INFINITY);

            if ask_delegate && (decl_dist <= winner_dist + 25.0 || best_winner.is_none()) {
                chat_announcements.push(format!(
                    "[{}] I am {} right now - can someone else take this one?",
                    decl_name, reason
                ));
            }
        }
    }

    if let Some((ref w, _, eta, dist)) = best_winner {
        chat_announcements.push(format_contract_ack(
            w,
            contract,
            eta,
            dist,
            contract.created_at_ms,
        ));
    } else if bots.is_empty() {
        chat_announcements.push(
            "[Myriad] No autonomous players are connected yet - click 'Connect Autonomous Player' on Dashboard or run '/myriad join Kyro'.".to_string(),
        );
    } else {
        chat_announcements.push(
            "[Myriad] Everyone is currently paused or offline for this task.".to_string(),
        );
    }

    NegotiationOutcome {
        contract_id: contract.id.clone(),
        winner: best_winner.map(|(n, _, _, _)| n),
        bids,
        chat_announcements,
    }
}
