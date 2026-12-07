use super::{make_step, HtnStageKind, HtnStep};
use crate::bridges::llm_client::ProceduralStepDto;
use myriad_wire::BlockPos;

pub fn append_procedural_steps(
    out: &mut Vec<HtnStep>,
    proc_steps: &[ProceduralStepDto],
    requester: &str,
    default_target: BlockPos,
) {
    for (idx, ps) in proc_steps.iter().enumerate() {
        let next_is_drop = proc_steps
            .get(idx + 1)
            .map(|n| n.action == "drop_to_player")
            .unwrap_or(false);
        match ps.action.as_str() {
            "move_to" => {
                let bp = coords_or_default(ps.x, ps.y, ps.z, default_target);
                out.push(make_step(
                    format!("Walk to ({},{},{})", bp.x, bp.y, bp.z),
                    HtnStageKind::NavigateNear { target: bp, radius: 1 },
                ));
            }
            "move_to_player" => {
                let p = ps.target.as_deref().unwrap_or(requester).to_string();
                out.push(make_step(
                    format!("Walk to {}", p),
                    HtnStageKind::NavigateNear { target: default_target, radius: 2 },
                ));
                if !next_is_drop {
                    out.push(make_step(
                        format!("Greet {}", p),
                        HtnStageKind::LookAtPlayer { player: p, greet: true },
                    ));
                }
            }
            "follow" => {
                let p = ps.target.as_deref().unwrap_or(requester).to_string();
                out.push(make_step(format!("Follow {}", p), HtnStageKind::FollowLoop { player: p }));
            }
            "guard" => {
                let p = ps.target.as_deref().unwrap_or(requester).to_string();
                out.push(make_step(format!("Guard {}", p), HtnStageKind::GuardLoop { player: p }));
            }
            "gather_block" => {
                let item_query = ps.item.clone().unwrap_or_else(|| "minecraft:oak_log".into());
                let target_qty = ps.qty.unwrap_or(4).clamp(1, 64);
                out.push(make_step(
                    format!("Gather {}x {}", target_qty, item_query),
                    HtnStageKind::GatherBlockLoop {
                        item_query,
                        target_qty,
                        gathered: 0,
                        active_block: None,
                        dig_ticks_left: 0,
                        pickup_target: None,
                    },
                ));
            }
            "craft" => {
                let item_id = ps.item.clone().unwrap_or_else(|| "minecraft:oak_planks".into());
                let qty = ps.qty.unwrap_or(4).clamp(1, 64);
                out.push(make_step(
                    format!("Craft {}x {}", qty, item_id),
                    HtnStageKind::CraftItemReal { item_id, qty },
                ));
            }
            "place_block" => {
                let bp = coords_or_default(ps.x, ps.y, ps.z, default_target);
                let block_id = ps.item.clone().unwrap_or_else(|| "minecraft:cobblestone".into());
                out.push(make_step(
                    format!("Place {}", block_id),
                    HtnStageKind::PlaceBlock { pos: bp, block_id },
                ));
            }
            "sort_storage" => {
                out.push(make_step(
                    "Sort Storage (by_category)",
                    HtnStageKind::SortOrDepositContainer { mode: "by_category".into() },
                ));
            }
            "drop_to_player" => {
                let player = ps.target.as_deref().unwrap_or(requester).to_string();
                out.push(make_step(
                    format!("Drop Items to {}", player),
                    HtnStageKind::DropToPlayer {
                        player,
                        item: ps.item.clone(),
                        qty: ps.qty.unwrap_or(32),
                    },
                ));
            }
            "attack_hostiles" => {
                out.push(make_step(
                    "Attack Nearby Hostiles",
                    HtnStageKind::HuntHostilesLoop { radius: ps.radius.unwrap_or(14) },
                ));
            }
            "explore" => {
                out.push(make_step(
                    "Explore Area",
                    HtnStageKind::ExploreStep {
                        origin: default_target,
                        radius: ps.radius.unwrap_or(18),
                    },
                ));
            }
            "look_at" => {
                let player = ps.target.as_deref().unwrap_or(requester).to_string();
                out.push(make_step(
                    format!("Look at {}", player),
                    HtnStageKind::LookAtPlayer { player, greet: false },
                ));
            }
            "chat" => {
                if let Some(ref msg) = ps.target {
                    out.push(make_step(
                        "Say Message",
                        HtnStageKind::AnnounceCompletion { summary: msg.clone() },
                    ));
                }
            }
            _ => {}
        }
    }
    if out.is_empty() {
        out.push(make_step(
            "Look at Requester",
            HtnStageKind::LookAtPlayer {
                player: requester.to_string(),
                greet: true,
            },
        ));
    }
}

fn coords_or_default(x: Option<f64>, y: Option<f64>, z: Option<f64>, default: BlockPos) -> BlockPos {
    if let (Some(px), Some(py), Some(pz)) = (x, y, z) {
        BlockPos::new(px.round() as i32, py.round() as i32, pz.round() as i32)
    } else {
        default
    }
}
