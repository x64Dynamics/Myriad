use crate::cnp::ContractStatus;
use crate::domains::combat::{decide_combat_action, CombatDecision};
use crate::engine::BrainEngine;
use crate::htn::{build_bot_nav_capabilities, compute_resilient_waypoints_with_caps};
use myriad_wire::WireMessage;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

/// Continuously steps active HTN contracts, monitors bot movement progress & health reflexes,
/// re-plans stale navigation paths, runs active community life loops, and triggers IdleAutopilot every 250ms (4 Hz).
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
                if bot.paused
                    || bot.body_kind == myriad_wire::BodyKind::HumanClient
                    || bot.body_kind == myriad_wire::BodyKind::ServerPlugin
                {
                    continue;
                }

                // Low-health reflex -> notify dashboard & issue brief retreat alert
                if bot.health > 0.0 && bot.health < 6.0 && bot.active_task.is_some() {
                    if matches!(
                        decide_combat_action(bot.pos, bot.health, false, false, &[]),
                        CombatDecision::UseTotemOrEat | CombatDecision::RetreatToSafety
                    ) {
                        if let Some(tx) = engine.bot_senders.get(&bot.bot_name) {
                            let _ = tx.send(WireMessage::UniversalCommand {
                                action_id: BrainEngine::now_ms(),
                                action_kind: "bot.eat".into(),
                                payload_json: "{}".into(),
                            });
                        }
                    }
                }

                // Detect stuck navigating bot -> re-plan resilient path after ~3s without progress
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
                    last_positions.insert(
                        bot.bot_name.clone(),
                        (bot.pos.x, bot.pos.y, bot.pos.z, stuck_ticks),
                    );

                    if stuck_ticks == 12 {
                        if let Some(goal_wp) = bot.active_waypoints.last() {
                            let caps = build_bot_nav_capabilities(bot, BrainEngine::now_ms());
                            let replan = compute_resilient_waypoints_with_caps(
                                &engine.world,
                                &bot.dimension,
                                bot.pos,
                                goal_wp.pos,
                                2,
                                &caps,
                            );
                            if !replan.is_empty() {
                                if let Some(tx) = engine.bot_senders.get(&bot.bot_name) {
                                    let _ = tx.send(WireMessage::SetWaypointPath {
                                        path_id: BrainEngine::now_ms(),
                                        dimension: bot.dimension.clone(),
                                        nodes: replan,
                                    });
                                }
                            }
                        }
                    }
                }
            }

            // 2. Promote any queued contracts every 2 seconds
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

            // 3. Step natural community life (idle patrols, eating, subtle ambient chatter) every ~12 seconds
            if ticks % 48 == 0 {
                engine.step_community_life();
            }

            // 4. Evaluate IdleAutopilot & PolicyNet neural decisions every ~6 seconds
            if ticks % 24 == 0 {
                let _ = engine.evaluate_and_dispatch_autopilot();
            }
        }
    })
}
