use crate::cnp::{Contract, ContractKind, ContractStatus};
use crate::memory::{MemoryStore, StockRuleRecord};
use crate::modpack::recipe_graph::RecipeGraph;
use crate::roles::SkillDomain;
use crate::safety::AutonomyProfile;
use myriad_wire::{QuestEntryWire, Vec3d};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutopilotRecommendation {
    pub reason: String,
    pub contract: Contract,
}

pub struct IdleAutopilot;

impl IdleAutopilot {
    pub fn evaluate_idle_work(
        profile: AutonomyProfile,
        memory: &MemoryStore,
        recipes: &RecipeGraph,
        quests: &[QuestEntryWire],
        base_pos: Vec3d,
        now_ms: u64,
    ) -> Vec<AutopilotRecommendation> {
        if !profile.allows_idle_autopilot() {
            return Vec::new();
        }
        let mut recs = Vec::new();

        // 1. Check Player Kit Chest & Modpack Stock Thresholds (GTNH / Factory buffers)
        let rules = memory.list_stock_rules().unwrap_or_default();
        let stock_map = Self::current_stock_map(memory, &rules);
        for rule in rules {
            let current = stock_map.get(&rule.item_id).copied().unwrap_or(0);
            if current < rule.target_qty {
                let deficit = rule.target_qty - current;
                let has_recipe = !recipes.recipes_for(&rule.item_id).is_empty();
                let (kind, domain, title) = if has_recipe {
                    (
                        ContractKind::CraftAndStock {
                            item_id: rule.item_id.clone(),
                            qty: deficit,
                        },
                        SkillDomain::TechFactory,
                        format!("Restock {} (+{} needed)", rule.item_id, deficit),
                    )
                } else {
                    (
                        ContractKind::MineResource {
                            item_id: rule.item_id.clone(),
                            qty: deficit,
                        },
                        SkillDomain::Mining,
                        format!("Gather {} (+{} needed)", rule.item_id, deficit),
                    )
                };
                recs.push(AutopilotRecommendation {
                    reason: format!(
                        "Stock {} is {}/{} (player_kit={})",
                        rule.item_id, current, rule.target_qty, rule.is_player_kit
                    ),
                    contract: Contract {
                        id: format!("auto-stock-{}-{}", rule.item_id, now_ms),
                        title,
                        kind,
                        required_domain: domain,
                        priority: rule.priority,
                        dimension: "minecraft:overworld".into(),
                        target_pos: base_pos,
                        requester: "Autopilot".into(),
                        preferred_bot: None,
                        requires_inventory_space: true,
                        status: ContractStatus::Open,
                        assigned_bot: None,
                        created_at_ms: now_ms,
                    },
                });
            }
        }

        // 2. Check next unlocked Questbook milestones (GTNH / FTB Quests)
        let completed_ids: std::collections::HashSet<&str> = quests
            .iter()
            .filter(|q| q.completed)
            .map(|q| q.quest_id.as_str())
            .collect();

        for q in quests {
            if q.completed {
                continue;
            }
            let prereqs_met = q
                .prerequisites
                .iter()
                .all(|p| completed_ids.contains(p.as_str()));
            if prereqs_met {
                if let Some((req_item, req_qty)) = q.required_items.first() {
                    let current = memory.total_stock_of(req_item).unwrap_or(0);
                    if current < *req_qty {
                        let missing = *req_qty - current;
                        recs.push(AutopilotRecommendation {
                            reason: format!("Unlocked quest '{}' needs {}x {}", q.title, missing, req_item),
                            contract: Contract {
                                id: format!("auto-quest-{}-{}", q.quest_id, now_ms),
                                title: format!("Quest '{}': produce {}x {}", q.title, missing, req_item),
                                kind: ContractKind::CraftAndStock {
                                    item_id: req_item.clone(),
                                    qty: missing,
                                },
                                required_domain: SkillDomain::TechFactory,
                                priority: 4,
                                dimension: "minecraft:overworld".into(),
                                target_pos: base_pos,
                                requester: "QuestAutopilot".into(),
                                preferred_bot: None,
                                requires_inventory_space: true,
                                status: ContractStatus::Open,
                                assigned_bot: None,
                                created_at_ms: now_ms,
                            },
                        });
                    }
                }
            }
        }

        recs
    }

    fn current_stock_map(memory: &MemoryStore, rules: &[StockRuleRecord]) -> HashMap<String, u32> {
        let mut map = HashMap::new();
        for r in rules {
            map.insert(r.item_id.clone(), memory.total_stock_of(&r.item_id).unwrap_or(0));
        }
        map
    }
}
