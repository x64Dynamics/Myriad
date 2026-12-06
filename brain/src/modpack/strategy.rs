use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StrategyKind {
    BranchMining,
    ChunkQuarry,
    MobOrGolemFarm,
    CreateWashingOrCrushing,
    MysticalAgriculture,
    VillagerTrading,
    PassiveFactoryLine,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModpackStateSnapshot {
    pub unlocked_mods: HashSet<String>,
    pub unlocked_machines: HashSet<String>,
    pub available_fe_per_tick: u32,
    pub bot_count: usize,
    pub has_fortune_pick: bool,
    pub has_villager_hall: bool,
}

impl Default for ModpackStateSnapshot {
    fn default() -> Self {
        Self {
            unlocked_mods: HashSet::new(),
            unlocked_machines: HashSet::new(),
            available_fe_per_tick: 64,
            bot_count: 2,
            has_fortune_pick: false,
            has_villager_hall: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcquisitionStrategy {
    pub id: String,
    pub name: String,
    pub kind: StrategyKind,
    pub target_item: String,
    pub setup_minutes: f32,
    pub yield_per_minute: f32,
    pub setup_cost_score: f32,
    pub power_fe_tick: u32,
    pub risk_score: f32, // 0.0 safe .. 1.0 high hazard
    pub required_mod: Option<String>,
    pub required_machine: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RankedStrategy {
    pub strategy: AcquisitionStrategy,
    pub eligible: bool,
    pub ineligible_reason: Option<String>,
    pub overall_score: f32,
    pub estimated_total_minutes: f32,
    pub summary: String,
}

pub struct StrategyEvaluator;

impl StrategyEvaluator {
    pub fn candidate_strategies_for(item_id: &str) -> Vec<AcquisitionStrategy> {
        let mut list = vec![
            AcquisitionStrategy {
                id: "branch_mine".into(),
                name: "Fortune Branch Mining".into(),
                kind: StrategyKind::BranchMining,
                target_item: item_id.into(),
                setup_minutes: 0.5,
                yield_per_minute: 14.0,
                setup_cost_score: 0.1,
                power_fe_tick: 0,
                risk_score: 0.25,
                required_mod: None,
                required_machine: None,
            },
            AcquisitionStrategy {
                id: "chunk_quarry".into(),
                name: "Automated Quarry / Multi-Bot Strip".into(),
                kind: StrategyKind::ChunkQuarry,
                target_item: item_id.into(),
                setup_minutes: 4.0,
                yield_per_minute: 42.0,
                setup_cost_score: 0.35,
                power_fe_tick: 40,
                risk_score: 0.30,
                required_mod: None,
                required_machine: None,
            },
        ];

        if item_id.contains("iron") {
            list.push(AcquisitionStrategy {
                id: "iron_golem_farm".into(),
                name: "Villager Iron Golem Farm".into(),
                kind: StrategyKind::MobOrGolemFarm,
                target_item: item_id.into(),
                setup_minutes: 8.0,
                yield_per_minute: 35.0,
                setup_cost_score: 0.45,
                power_fe_tick: 0,
                risk_score: 0.05,
                required_mod: None,
                required_machine: None,
            });
            list.push(AcquisitionStrategy {
                id: "create_gravel_wash".into(),
                name: "Create Cobble -> Gravel -> Bulk Washing".into(),
                kind: StrategyKind::CreateWashingOrCrushing,
                target_item: item_id.into(),
                setup_minutes: 6.0,
                yield_per_minute: 55.0,
                setup_cost_score: 0.40,
                power_fe_tick: 0,
                risk_score: 0.05,
                required_mod: Some("create".into()),
                required_machine: None,
            });
        }

        if item_id.contains("diamond") || item_id.contains("emerald") || item_id.contains("enchant") {
            list.push(AcquisitionStrategy {
                id: "villager_trading".into(),
                name: "Villager Trading Hall Emerald Loop".into(),
                kind: StrategyKind::VillagerTrading,
                target_item: item_id.into(),
                setup_minutes: 3.0,
                yield_per_minute: 22.0,
                setup_cost_score: 0.25,
                power_fe_tick: 0,
                risk_score: 0.02,
                required_mod: None,
                required_machine: None,
            });
        }

        list.push(AcquisitionStrategy {
            id: "mystical_ag".into(),
            name: "Mystical Agriculture Seed Farm".into(),
            kind: StrategyKind::MysticalAgriculture,
            target_item: item_id.into(),
            setup_minutes: 7.0,
            yield_per_minute: 48.0,
            setup_cost_score: 0.55,
            power_fe_tick: 0,
            risk_score: 0.02,
            required_mod: Some("mysticalagriculture".into()),
            required_machine: None,
        });

        list.push(AcquisitionStrategy {
            id: "passive_gtnh_line".into(),
            name: "Dedicated Passive Ore-Proc / Chemical Line".into(),
            kind: StrategyKind::PassiveFactoryLine,
            target_item: item_id.into(),
            setup_minutes: 10.0,
            yield_per_minute: 90.0,
            setup_cost_score: 0.65,
            power_fe_tick: 32,
            risk_score: 0.08,
            required_mod: Some("gregtech".into()),
            required_machine: Some("gt:macerator".into()),
        });

        list
    }

    pub fn evaluate(
        item_id: &str,
        desired_qty: u32,
        state: &ModpackStateSnapshot,
    ) -> Vec<RankedStrategy> {
        let mut ranked: Vec<RankedStrategy> = Self::candidate_strategies_for(item_id)
            .into_iter()
            .map(|strat| {
                let mut reason = None;
                if let Some(ref m) = strat.required_mod {
                    if !state.unlocked_mods.contains(m) {
                        reason = Some(format!("mod '{}' not present in pack", m));
                    }
                }
                if reason.is_none() {
                    if let Some(ref mach) = strat.required_machine {
                        if !state.unlocked_machines.contains(mach) {
                            reason = Some(format!("machine '{}' not yet unlocked", mach));
                        }
                    }
                }
                if reason.is_none() && strat.power_fe_tick > state.available_fe_per_tick {
                    reason = Some(format!(
                        "needs {} FE/t (available {} FE/t)",
                        strat.power_fe_tick, state.available_fe_per_tick
                    ));
                }

                let eff_yield = if strat.kind == StrategyKind::BranchMining && state.has_fortune_pick {
                    strat.yield_per_minute * 2.1
                } else if strat.kind == StrategyKind::ChunkQuarry {
                    strat.yield_per_minute * (state.bot_count.max(1) as f32 * 0.7)
                } else {
                    strat.yield_per_minute
                };

                let est_minutes = strat.setup_minutes + (desired_qty as f32 / eff_yield.max(1.0));
                let eligible = reason.is_none();
                let time_score = (30.0 / (est_minutes + 1.0)).min(2.0);
                let raw_score = time_score - strat.setup_cost_score * 0.6 - strat.risk_score * 0.5
                    + if eligible { 1.0 } else { -10.0 };

                let summary = if eligible {
                    format!(
                        "{}: ~{:.1} min total ({:.0}/min, risk {:.0}%)",
                        strat.name,
                        est_minutes,
                        eff_yield,
                        strat.risk_score * 100.0
                    )
                } else {
                    format!(
                        "{}: unavailable ({})",
                        strat.name,
                        reason.as_deref().unwrap_or("missing prereq")
                    )
                };

                RankedStrategy {
                    strategy: strat,
                    eligible,
                    ineligible_reason: reason,
                    overall_score: raw_score,
                    estimated_total_minutes: est_minutes,
                    summary,
                }
            })
            .collect();

        ranked.sort_by(|a, b| {
            b.overall_score
                .partial_cmp(&a.overall_score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        ranked
    }
}
