use super::navigator::build_bot_nav_capabilities;
use super::procedural_compiler::append_procedural_steps;
use super::{make_step, HtnPlan, HtnStageKind};
use crate::cnp::{Contract, ContractKind};
use crate::community::format_completion_reply;
use crate::engine::ConnectedBotState;
use myriad_wire::BlockPos;

pub fn compile_from_contract(
    contract: &Contract,
    bot: &ConnectedBotState,
    base_chest: Option<BlockPos>,
    now_ms: u64,
) -> HtnPlan {
    let target = contract.target_pos.to_block_pos();
    let chest = base_chest.unwrap_or(target);
    let mut steps = Vec::new();
    let mut omit_completion_banner = false;

    match &contract.kind {
        ContractKind::MoveTo { pos, label } => {
            let caps = build_bot_nav_capabilities(bot, now_ms);
            let verb = if caps.has_elytra_rockets && bot.pos.distance(*pos) >= 16.0 { "Fly" } else { "Walk" };
            steps.push(make_step(format!("{verb} to {label}"), HtnStageKind::NavigateNear { target: pos.to_block_pos(), radius: 1 }));
            if !contract.requester.is_empty() && label == &contract.requester {
                steps.push(make_step(
                    format!("Face & Greet {}", contract.requester),
                    HtnStageKind::LookAtPlayer { player: contract.requester.clone(), greet: true },
                ));
            }
        }
        ContractKind::FollowPlayer { player } => {
            steps.push(make_step(format!("Follow {player}"), HtnStageKind::FollowLoop { player: player.clone() }));
            omit_completion_banner = true;
        }
        ContractKind::GuardPlayer { player } => {
            steps.push(make_step(format!("Guard {player}"), HtnStageKind::GuardLoop { player: player.clone() }));
            omit_completion_banner = true;
        }
        ContractKind::ExploreArea { origin, radius } => {
            steps.push(make_step(format!("Scout {radius}m Frontier"), HtnStageKind::ExploreStep { origin: *origin, radius: *radius }));
        }
        ContractKind::HuntHostiles { radius } => {
            steps.push(make_step(format!("Clear Hostiles ({radius}m)"), HtnStageKind::HuntHostilesLoop { radius: *radius }));
        }
        ContractKind::DropItems { player, item, qty } => {
            steps.push(make_step(format!("Walk to {player}"), HtnStageKind::NavigateNear { target, radius: 2 }));
            steps.push(make_step(
                format!("Hand Over Items to {player}"),
                HtnStageKind::DropToPlayer { player: player.clone(), item: item.clone(), qty: qty.unwrap_or(32) },
            ));
        }
        ContractKind::MineResource { item_id, qty } => {
            let tool = if item_id.contains("log") || item_id.contains("wood") { "axe" } else { "pickaxe" };
            let short = item_id.split(':').next_back().unwrap_or(item_id);
            steps.push(make_step(format!("Equip {tool}"), HtnStageKind::EquipTool { category: tool.into() }));
            steps.push(make_step(
                format!("Gather {qty}x {short}"),
                HtnStageKind::GatherBlockLoop { item_query: item_id.clone(), target_qty: (*qty).clamp(1, 64), gathered: 0, active_block: None, dig_ticks_left: 0, pickup_target: None },
            ));
        }
        ContractKind::ProceduralSteps { steps: proc_steps } => {
            append_procedural_steps(&mut steps, proc_steps, &contract.requester, target);
        }
        ContractKind::CollectPlayerLoot { player } | ContractKind::PeerLootHandoff { miner_bot: player } => {
            steps.push(make_step(format!("Navigate to {player}"), HtnStageKind::NavigateNear { target, radius: 2 }));
            steps.push(make_step("Gather Loose Drops", HtnStageKind::CollectDropsLoop { radius: 8 }));
            steps.push(make_step("Check Overflow & Pack Gear", HtnStageKind::SortOrDepositContainer { mode: "overflow_check".into() }));
            steps.push(make_step("Return Haul to Base Chest", HtnStageKind::NavigateNear { target: chest, radius: 2 }));
        }
        ContractKind::SortStorage { container_pos, mode } => {
            let cpos = container_pos.unwrap_or(chest);
            steps.push(make_step("Navigate to Storage Chest", HtnStageKind::NavigateNear { target: cpos, radius: 2 }));
            steps.push(make_step("Open Container Screen", HtnStageKind::InteractContainer { pos: cpos }));
            steps.push(make_step(format!("Sort Slots ({mode})"), HtnStageKind::SortOrDepositContainer { mode: mode.clone() }));
        }
        ContractKind::BringItems { player, item_query, qty } => {
            steps.push(make_step("Fetch from Base Chest", HtnStageKind::NavigateNear { target: chest, radius: 2 }));
            steps.push(make_step("Open Supply Chest", HtnStageKind::InteractContainer { pos: chest }));
            steps.push(make_step(format!("Withdraw {qty}x {item_query}"), HtnStageKind::WithdrawFromChest { item_query: item_query.clone(), qty: *qty }));
            steps.push(make_step(format!("Deliver to {player}"), HtnStageKind::NavigateNear { target, radius: 2 }));
            steps.push(make_step(format!("Drop {qty}x {item_query} to {player}"), HtnStageKind::DropToPlayer { player: player.clone(), item: Some(item_query.clone()), qty: *qty }));
        }
        ContractKind::BuildSchematic { name, origin } => {
            let low = name.to_ascii_lowercase();
            if low.contains("quarry") || low.contains("clear") || low.contains("excavat") {
                steps.push(make_step("Equip Excavation Tool", HtnStageKind::EquipTool { category: "pickaxe".into() }));
                steps.push(make_step(format!("Move to Excavation Site ({name})"), HtnStageKind::NavigateNear { target: *origin, radius: 3 }));
                steps.push(make_step(format!("Excavate Volume ({name})"), HtnStageKind::ClearVolumeLoop { origin: *origin, cleared: 0 }));
            } else {
                steps.push(make_step("Equip Building Material", HtnStageKind::EquipTool { category: "block".into() }));
                steps.push(make_step(format!("Navigate to Build Site ({name})"), HtnStageKind::NavigateNear { target: *origin, radius: 3 }));
                steps.push(make_step(format!("Build Structure ({name})"), HtnStageKind::BuildMultiBlockLoop { scheme_name: name.clone(), origin: *origin, step_idx: 0 }));
            }
        }
        ContractKind::CraftAndStock { item_id, qty } => {
            steps.push(make_step(format!("Craft {qty}x {item_id}"), HtnStageKind::CraftItemReal { item_id: item_id.clone(), qty: *qty }));
            steps.push(make_step("Return Stock to Chest", HtnStageKind::NavigateNear { target: chest, radius: 2 }));
        }
        ContractKind::HarvestFarm { crop_filter } => {
            steps.push(make_step("Equip Farm Tool", HtnStageKind::EquipTool { category: "hoe".into() }));
            steps.push(make_step("Walk to Farm Plots", HtnStageKind::NavigateNear { target, radius: 3 }));
            steps.push(make_step("Harvest & Replant Mature Crops", HtnStageKind::HarvestFarmLoop { crop_filter: crop_filter.clone(), harvested: 0 }));
        }
        ContractKind::DiagnoseRedstone { origin } => {
            steps.push(make_step("Walk to Redstone Circuit", HtnStageKind::NavigateNear { target: *origin, radius: 4 }));
            steps.push(make_step("Analyze Circuit Signal Paths", HtnStageKind::DiagnoseRedstoneCheck { origin: *origin }));
        }
        ContractKind::BalanceFactory { area_origin } => {
            steps.push(make_step("Walk to Machine Bank", HtnStageKind::NavigateNear { target: *area_origin, radius: 3 }));
            steps.push(make_step("Open Machine Interface", HtnStageKind::InteractContainer { pos: *area_origin }));
            steps.push(make_step("Balance Inputs & Fuel", HtnStageKind::SortOrDepositContainer { mode: "balance_factory".into() }));
        }
        ContractKind::RollVillager { enchantment, min_level } => {
            steps.push(make_step("Approach Villager Lectern", HtnStageKind::NavigateNear { target, radius: 3 }));
            steps.push(make_step(format!("Roll Trade for {enchantment} {min_level}"), HtnStageKind::RollVillagerLoop { enchantment: enchantment.clone(), min_level: *min_level, attempts: 0 }));
        }
        ContractKind::RescueTeammate { fallen_bot } => {
            steps.push(make_step(format!("Sprint to {fallen_bot} Recovery Site"), HtnStageKind::NavigateNear { target, radius: 3 }));
            steps.push(make_step("Recover Dropped Teammate Gear", HtnStageKind::CollectDropsLoop { radius: 10 }));
            steps.push(make_step("Secure Recovered Items", HtnStageKind::SortOrDepositContainer { mode: "overflow_check".into() }));
            steps.push(make_step("Return Gear to Base Chest", HtnStageKind::NavigateNear { target: chest, radius: 2 }));
        }
    }

    if !omit_completion_banner {
        steps.push(make_step(
            "Announce Completion",
            HtnStageKind::AnnounceCompletion {
                summary: format_completion_reply(&bot.bot_name, &contract.title, now_ms),
            },
        ));
    }

    HtnPlan {
        plan_id: format!("htn-{}", contract.id),
        contract_id: contract.id.clone(),
        title: contract.title.clone(),
        bot_name: bot.bot_name.clone(),
        dimension: contract.dimension.clone(),
        current_step: 0,
        steps,
        status: "running".into(),
        detour_injected: false,
        step_ticks: 0,
        updated_at_ms: now_ms,
    }
}

pub fn apply_craft_plan(
    plan: &mut HtnPlan,
    craft_plan: &crate::modpack::recipe_graph::CraftPlan,
    now_ms: u64,
) {
    if craft_plan.steps.is_empty() && craft_plan.raw_materials_needed.is_empty() {
        return;
    }
    let mut expanded = Vec::new();
    for (raw_item, raw_qty) in &craft_plan.raw_materials_needed {
        let low = raw_item.to_ascii_lowercase();
        let gatherable = low.contains("log")
            || low.contains("wood")
            || low.contains("stone")
            || low.contains("cobble")
            || low.contains("ore")
            || low.contains("sand")
            || low.contains("dirt")
            || low.contains("coal");
        if gatherable && *raw_qty > 0 {
            let short = raw_item.split(':').next_back().unwrap_or(raw_item);
            expanded.push(make_step(
                format!("Gather {}x {}", raw_qty, short),
                HtnStageKind::GatherBlockLoop {
                    item_query: raw_item.clone(),
                    target_qty: (*raw_qty).clamp(1, 32),
                    gathered: 0,
                    active_block: None,
                    dig_ticks_left: 0,
                    pickup_target: None,
                },
            ));
        }
    }
    for cs in &craft_plan.steps {
        let short = cs.output_item.split(':').next_back().unwrap_or(&cs.output_item);
        expanded.push(make_step(
            format!("Craft {}x {}", cs.produced_qty, short),
            HtnStageKind::CraftItemReal {
                item_id: cs.output_item.clone(),
                qty: cs.produced_qty.clamp(1, 64),
            },
        ));
    }
    if !expanded.is_empty() {
        expanded.push(make_step(
            "Announce Completion",
            HtnStageKind::AnnounceCompletion {
                summary: format_completion_reply(&plan.bot_name, &plan.title, now_ms),
            },
        ));
        plan.steps = expanded;
        plan.current_step = 0;
    }
}
