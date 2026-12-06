use crate::cnp::ContractStatus;
use crate::domains::combat::{decide_combat_action, CombatDecision};
use crate::engine::BrainEngine;
use myriad_nav::{plan_path, GoalBlock, NavCapabilities, NavPlanConfig};
use myriad_wire::WireMessage;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

/// Continuously steps active contracts, monitors bot movement progress & health reflexes,
/// re-plans stale navigation paths, and triggers IdleAutopilot checks every 250ms (4 Hz).
pub fn spawn_executor_loop(engine: Arc<BrainEngine>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut last_positions: HashMap<String, (f64, f64, f64, u32)> = HashMap::new();
        let mut ticks: u64 = 0;

        loop {
            tokio::time::sleep(Duration::from_millis(250)).await;
            ticks += 1;

            // 0. Step active multi-stage HTN plans at 4 Hz (auto detouring if inv full)
            engine.step_all_htn_plans();

            // 1. Check bot health / stuck states
            for bot_entry in engine.bots.iter() {
                let bot = bot_entry.value();
                if bot.paused || bot.body_kind == myriad_wire::BodyKind::HumanClient {
                    continue;
                }

                // Low-health reflex -> notify dashboard & issue brief stop/retreat pause
                if bot.health > 0.0 && bot.health < 6.0 && bot.active_task.is_some() {
                    if matches!(
                        decide_combat_action(bot.pos, bot.health, false, false, &[]),
                        CombatDecision::UseTotemOrEat | CombatDecision::RetreatToSafety
                    ) {
                        if let Some(tx) = engine.bot_senders.get(&bot.bot_name) {
                            let _ = tx.send(WireMessage::SendChatOut {
                                message: format!("[{}] Low HP ({:.1}) — initiating safety retreat!", bot.bot_name, bot.health),
                            });
                        }
                    }
                }

                // Detect stuck navigating bot -> re-plan path after ~4s without progress
                if !bot.active_waypoints.is_empty() {
                    let prev = last_positions
                        .get(&bot.bot_name)
                        .copied()
                        .unwrap_or((bot.pos.x, bot.pos.y, bot.pos.z, 0));
                    let moved = ((bot.pos.x - prev.0).powi(2)
                        + (bot.pos.y - prev.1).powi(2)
                        + (bot.pos.z - prev.2).powi(2))
                    .sqrt();
                    let stuck_ticks = if moved < 0.08 { prev.3 + 1 } else { 0 };
                    last_positions.insert(bot.bot_name.clone(), (bot.pos.x, bot.pos.y, bot.pos.z, stuck_ticks));

                    if stuck_ticks == 16 {
                        if let Some(goal_wp) = bot.active_waypoints.last() {
                            let goal = GoalBlock::new(bot.dimension.clone(), goal_wp.pos);
                            let caps = NavCapabilities {
                                bot_id: bot.bot_id.clone(),
                                now_ms: BrainEngine::now_ms(),
                                ..Default::default()
                            };
                            let replan = plan_path(
                                &engine.world,
                                &bot.dimension,
                                bot.pos.to_block_pos(),
                                &goal,
                                &caps,
                                &NavPlanConfig::default(),
                            );
                            if !replan.waypoints.is_empty() {
                                if let Some(tx) = engine.bot_senders.get(&bot.bot_name) {
                                    let _ = tx.send(WireMessage::SetWaypointPath {
                                        path_id: BrainEngine::now_ms(),
                                        dimension: bot.dimension.clone(),
                                        nodes: replan.waypoints,
                                    });
                                }
                            }
                        }
                    }
                }
            }

            // 2. Promote any completed active waypoints or dispatch queued contracts every 2 seconds
            if ticks % 8 == 0 {
                let queued_contracts = {
                    let guard = engine.contracts.read();
                    guard
                        .iter()
                        .filter(|c| c.status == ContractStatus::QueuedBusy)
                        .cloned()
                        .collect::<Vec<_>>()
                };
                if !queued_contracts.is_empty() {
                    let has_idle = engine.bots.iter().any(|b| {
                        !b.paused
                            && b.active_task.is_none()
                            && b.body_kind != myriad_wire::BodyKind::HumanClient
                            && b.body_kind != myriad_wire::BodyKind::ServerPlugin
                    });
                    if has_idle {
                        for mut qc in queued_contracts.into_iter().take(1) {
                            let out = engine.dispatch_contract(qc.clone());
                            if let Some(winner) = out.winner {
                                let mut guard = engine.contracts.write();
                                if let Some(existing) = guard.iter_mut().find(|c| c.id == qc.id) {
                                    existing.status = ContractStatus::Assigned;
                                    existing.assigned_bot = Some(winner);
                                }
                            } else {
                                qc.status = ContractStatus::QueuedBusy;
                            }
                        }
                    }
                }
            }

            // 3. Evaluate IdleAutopilot stock/kit checks every ~20 seconds
            if ticks % 80 == 0 {
                let _ = engine.evaluate_and_dispatch_autopilot();
            }
        }
    })
}
