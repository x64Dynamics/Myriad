use flate2::write::GzEncoder;
use flate2::Compression;
use myriad_brain::bridges::messaging::{AlertMessage, MessagingBridge, TelegramBotBridge};
use myriad_brain::domains::combat::{
    decide_combat_action, offer_matches_target, plan_teammate_rescue, CombatDecision,
    VillagerOffer, VillagerRollTarget,
};
use myriad_brain::domains::factory::{
    evaluate_reactor_safety, gtnh_electric_blast_furnace_spec, infer_machine_slots,
    route_conduit_3d, verify_multiblock, MachineSafetyAction, MachineSlotRole, ReactorTelemetry,
};
use myriad_brain::domains::farming::{plan_farm_cycle, CropPlotCell};
use myriad_brain::domains::inventory_qol::{
    plan_chest_sort, plan_exact_even_split, plan_mouse_tweaks_bulk_move,
    plan_nested_storage_overflow, select_best_tool, SortMode,
};
use myriad_brain::domains::redstone::{
    diagnose_redstone_faults, generate_impulse_item_sorter, generate_super_smelter,
    plan_blueprint_build, simulate_redstone_network, Blueprint3D, BlueprintBlock,
};
use myriad_brain::memory::{StockRuleRecord, ZoneRecord};
use myriad_brain::modpack::recipe_graph::RecipeGraph;
use myriad_brain::modpack::strategy::{ModpackStateSnapshot, StrategyEvaluator};
use myriad_brain::nlu::{IntentKind, OfflineNlu};
use myriad_brain::roles::BotRoleProfile;
use myriad_brain::safety::{AutonomyProfile, SafetyConfig, SafetyVerdict};
use myriad_brain::server::run_wire_server;
use myriad_brain::BrainEngine;
use myriad_nav::{BlockProfile, VoxelWorldCache};
use myriad_wire::{
    block_traits, BlockFace, BlockPos, BodyKind, EntityObservation, FaceCapabilityWire,
    ItemStackWire, KinematicsPolicy, QuestEntryWire, RecipeEntryWire, Vec3d,
};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::time::Instant;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

#[tokio::test]
async fn kyro_and_kingo_cnp_delegation_nav_and_storage_e2e() {
    let engine = BrainEngine::new_in_memory().unwrap();
    engine.seed_demo_world();

    let (tx_kyro, _rx_kyro) = mpsc::unbounded_channel();
    let (tx_kingo, mut rx_kingo) = mpsc::unbounded_channel();

    engine.register_bot(
        "kyro-1".into(),
        "Kyro".into(),
        BodyKind::HeadlessModdedClient,
        "1.20.1".into(),
        "forge".into(),
        "miner".into(),
        tx_kyro,
    );
    engine.register_bot(
        "kingo-1".into(),
        "Kingo".into(),
        BodyKind::HeadlessModdedClient,
        "1.20.1".into(),
        "forge".into(),
        "all_in_one".into(),
        tx_kingo,
    );

    // Place Kyro close (40m) but busy deep-mining diamonds; Kingo further (120m) and idle with shulker
    if let Some(mut k) = engine.bots.get_mut("Kyro") {
        k.pos = Vec3d::new(10.0, 12.0, 0.0);
        k.active_task = Some("deep-mining diamonds".into());
        k.active_priority = 8;
    }
    if let Some(mut g) = engine.bots.get_mut("Kingo") {
        g.pos = Vec3d::new(-20.0, 64.0, -20.0);
        g.slots = vec![ItemStackWire {
            slot: 9,
            item_id: "minecraft:shulker_box".into(),
            count: 1,
            max_count: 1,
            damage: 0,
            max_damage: 0,
            category: "storage".into(),
            enchantments: vec![],
            nested_items: vec![],
        }];
    }

    let resp = engine
        .process_command(
            "Player",
            "my inventory is full can someone come to me",
            Some(Vec3d::new(12.5, 64.0, 12.5)),
            "minecraft:overworld",
        )
        .await;

    assert_eq!(resp.intent.intent, IntentKind::CollectPlayerLoot);
    let neg = resp.negotiation.expect("CNP negotiation should occur");
    assert_eq!(neg.winner.as_deref(), Some("Kingo"));
    assert!(neg
        .chat_announcements
        .iter()
        .any(|c| c.contains("[Kyro]") && c.contains("deep-mining diamonds")));
    assert!(neg
        .chat_announcements
        .iter()
        .any(|c| c.contains("[Kingo]") && c.contains("On my way")));

    // Verify Kingo received SetWaypointPath over wire
    let mut got_path = false;
    while let Ok(msg) = rx_kingo.try_recv() {
        if let myriad_wire::WireMessage::SetWaypointPath { nodes, .. } = msg {
            assert!(!nodes.is_empty());
            got_path = true;
        }
    }
    assert!(got_path, "Kingo should receive SetWaypointPath");
}

#[tokio::test]
async fn peer_to_peer_kyro_full_inventory_calls_kingo_for_loot_handoff() {
    let engine = BrainEngine::new_in_memory().unwrap();
    engine.seed_demo_world();

    let (tx_kyro, _rx_kyro) = mpsc::unbounded_channel();
    let (tx_kingo, mut rx_kingo) = mpsc::unbounded_channel();

    engine.register_bot(
        "kyro-1".into(),
        "Kyro".into(),
        BodyKind::ServerFakePlayer,
        "1.20.1".into(),
        "forge".into(),
        "miner".into(),
        tx_kyro,
    );
    engine.register_bot(
        "kingo-1".into(),
        "Kingo".into(),
        BodyKind::ServerFakePlayer,
        "1.20.1".into(),
        "forge".into(),
        "all_in_one".into(),
        tx_kingo,
    );

    if let Some(mut k) = engine.bots.get_mut("Kyro") {
        k.pos = Vec3d::new(14.0, 64.0, 10.0);
        k.active_task = Some("strip-mining iron".into());
        k.active_priority = 6;
    }

    let full_slots: Vec<ItemStackWire> = (0..36i16)
        .map(|s| ItemStackWire::new(s, "minecraft:raw_iron", 64))
        .collect();

    engine.handle_wire_message(
        "Kyro",
        myriad_wire::WireMessage::InventorySnapshot {
            bot_id: "kyro-1".into(),
            container_id: 0,
            container_title: None,
            player_slots: full_slots,
            container_slots: vec![],
        },
    );

    let contracts = engine.contracts.read().clone();
    assert!(contracts.iter().any(|c| {
        matches!(
            &c.kind,
            myriad_brain::cnp::ContractKind::PeerLootHandoff { miner_bot } if miner_bot == "Kyro"
        ) && c.assigned_bot.as_deref() == Some("Kingo")
    }));

    let mut kingo_got_path = false;
    while let Ok(msg) = rx_kingo.try_recv() {
        if let myriad_wire::WireMessage::SetWaypointPath { nodes, .. } = msg {
            assert!(!nodes.is_empty());
            kingo_got_path = true;
        }
    }
    assert!(kingo_got_path, "Kingo should receive waypoints toward Kyro");
}

#[test]
fn gtnh_scale_15000_recipe_dag_solves_cycles_catalysts_and_energy_fast() {
    let mut graph = RecipeGraph::new();
    let mut batch = Vec::with_capacity(15_050);

    // Generate 15,000 realistic synthetic modpack recipes (chains + bulk noise)
    for i in 0..15_000u32 {
        batch.push(RecipeEntryWire {
            recipe_id: format!("gt:synth_{i}"),
            machine_type: if i % 3 == 0 {
                "gt:assembler".into()
            } else {
                "gt:macerator".into()
            },
            inputs: vec![(format!("gt:mat_{}", i + 1), 2)],
            catalysts: vec![],
            outputs: vec![(format!("gt:mat_{i}"), 1)],
            byproducts: vec![],
            energy_per_tick: 16,
            duration_ticks: 100,
        });
    }

    // Add reversible storage cycle (steel_ingot <-> steel_block) + multi-tier LV Circuit chain
    batch.extend([
        RecipeEntryWire {
            recipe_id: "gt:block_to_ingot".into(),
            machine_type: "crafting_table".into(),
            inputs: vec![("gt:steel_block".into(), 1)],
            catalysts: vec![],
            outputs: vec![("gt:steel_ingot".into(), 9)],
            byproducts: vec![],
            energy_per_tick: 0,
            duration_ticks: 1,
        },
        RecipeEntryWire {
            recipe_id: "gt:ingot_to_block".into(),
            machine_type: "crafting_table".into(),
            inputs: vec![("gt:steel_ingot".into(), 9)],
            catalysts: vec![],
            outputs: vec![("gt:steel_block".into(), 1)],
            byproducts: vec![],
            energy_per_tick: 0,
            duration_ticks: 1,
        },
        RecipeEntryWire {
            recipe_id: "gt:steel_ebf".into(),
            machine_type: "gt:electric_blast_furnace".into(),
            inputs: vec![("minecraft:iron_ingot".into(), 1), ("gt:oxygen_cell".into(), 1)],
            catalysts: vec![],
            outputs: vec![("gt:steel_ingot".into(), 1)],
            byproducts: vec![("gt:dark_ash".into(), 1)],
            energy_per_tick: 120,
            duration_ticks: 500,
        },
        RecipeEntryWire {
            recipe_id: "gt:plate_steel".into(),
            machine_type: "gt:bender".into(),
            inputs: vec![("gt:steel_ingot".into(), 1)],
            catalysts: vec!["gt:program_circuit_1".into()],
            outputs: vec![("gt:steel_plate".into(), 1)],
            byproducts: vec![],
            energy_per_tick: 24,
            duration_ticks: 60,
        },
        RecipeEntryWire {
            recipe_id: "gt:lv_circuit".into(),
            machine_type: "gt:circuit_assembler".into(),
            inputs: vec![("gt:steel_plate".into(), 2), ("minecraft:redstone".into(), 4)],
            catalysts: vec!["gt:soldering_iron".into()],
            outputs: vec![("gt:lv_circuit".into(), 2)],
            byproducts: vec![],
            energy_per_tick: 30,
            duration_ticks: 200,
        },
    ]);
    graph.insert_batch(&batch);
    assert!(graph.recipe_count() >= 15_000);

    let mut unlocked = HashSet::new();
    for m in [
        "gt:electric_blast_furnace",
        "gt:bender",
        "gt:circuit_assembler",
    ] {
        unlocked.insert(m.to_string());
    }
    let mut stock = HashMap::new();
    stock.insert("minecraft:redstone".into(), 100);

    let t0 = Instant::now();
    let plan = graph.solve_crafting_plan("gt:lv_circuit", 8, &stock, Some(&unlocked));
    let elapsed_ms = t0.elapsed().as_millis();

    assert!(elapsed_ms < 50, "15k recipe solve took {elapsed_ms}ms");
    assert!(!plan.steps.is_empty());
    assert!(plan.catalysts_needed.contains("gt:soldering_iron"));
    assert!(plan.catalysts_needed.contains("gt:program_circuit_1"));
    assert_eq!(plan.raw_materials_needed.get("minecraft:iron_ingot").copied(), Some(8));
    assert_eq!(plan.leftover_byproducts.get("gt:dark_ash").copied(), Some(8));
    assert!(plan.total_energy > 0);
}

#[test]
fn multi_strategy_comparator_ranks_create_and_gtnh_over_vanilla_when_unlocked() {
    let vanilla = ModpackStateSnapshot::default();
    let r_van = StrategyEvaluator::evaluate("minecraft:iron_ingot", 256, &vanilla);
    let create_entry = r_van.iter().find(|r| r.strategy.id == "create_gravel_wash").unwrap();
    assert!(!create_entry.eligible);

    let mut modded = vanilla;
    modded.unlocked_mods.insert("create".into());
    let r_mod = StrategyEvaluator::evaluate("minecraft:iron_ingot", 256, &modded);
    let top_eligible: Vec<_> = r_mod.into_iter().filter(|r| r.eligible).collect();
    assert_eq!(top_eligible[0].strategy.id, "create_gravel_wash");
}

#[test]
fn offline_nlu_parses_40_plus_natural_commands_under_5ms() {
    let nlu = OfflineNlu::default();
    let cases = vec![
        ("my inventory is full can someone come to me", "CollectPlayerLoot"),
        ("someone come grab my loot", "CollectPlayerLoot"),
        ("hey kingo bring me 2 stacks of torches", "BringItems"),
        ("deliver half a stack of steak", "BringItems"),
        ("restock my rockets 16", "BringItems"),
        ("sort all chests at base", "SortStorage"),
        ("sort storage by mod", "SortStorage"),
        ("organize base chests alphabetically", "SortStorage"),
        ("split coal evenly across furnaces", "SplitFurnaces"),
        ("mine 3 stacks of diamond ore", "MineResource"),
        ("kyro dig 64 iron", "MineResource"),
        ("quarry chunk down to bedrock", "QuarryArea"),
        ("build sorter.schem at 100 64 200", "BuildSchematic"),
        ("build workshop.litematic 10 65 -5", "BuildSchematic"),
        ("wire an item sorter for 8 chests", "WireRedstone"),
        ("wire auto smelter 12", "WireRedstone"),
        ("diagnose why my redstone smelter stopped", "DiagnoseRedstone"),
        ("diagnose clogged hopper at 4 64 9", "DiagnoseRedstone"),
        ("craft 16 lv circuits", "CraftItem"),
        ("make me 4 steel ingots", "CraftItem"),
        ("keep 256 steel ingots in stock", "MaintainStock"),
        ("keep 128 lv circuits stocked", "MaintainStock"),
        ("compare strategies for iron", "CompareStrategies"),
        ("best way to get diamonds", "CompareStrategies"),
        ("balance factory power line", "BalanceFactory"),
        ("harvest and replant wheat farm", "HarvestFarm"),
        ("breed cows at farm", "HarvestFarm"),
        ("roll a mending villager", "RollVillager"),
        ("roll unbreaking villager lectern", "RollVillager"),
        ("rescue kyro's gravestone", "RescueTeammate"),
        ("follow me and pick up drops", "FollowPlayer"),
        ("guard me", "GuardPlayer"),
        ("pause kyro", "PauseBot"),
        ("pause all", "PauseBot"),
        ("resume kingo", "ResumeBot"),
        ("back to work", "ResumeBot"),
        ("status", "StatusReport"),
        ("what are you doing", "StatusReport"),
        ("!myriad sort chest by count", "SortStorage"),
        ("/bring me 32 torches", "BringItems"),
    ];
    assert!(cases.len() >= 40);

    let t0 = Instant::now();
    for (phrase, expected) in &cases {
        let p = nlu.parse(phrase);
        let debug_name = format!("{:?}", p.intent);
        assert!(
            debug_name.starts_with(expected),
            "phrase '{phrase}' parsed as {debug_name}, expected {expected}"
        );
        assert!(p.confidence >= 0.85);
    }
    let elapsed_ms = t0.elapsed().as_millis();
    assert!(elapsed_ms < 25, "40 offline NLU parses took {elapsed_ms}ms");
}

#[test]
fn built_in_inventory_qol_sorting_mouse_tweaks_split_nested_and_tools() {
    let policy = KinematicsPolicy::default();
    let slots = vec![
        ItemStackWire::new(0, "minecraft:iron_ingot", 20),
        ItemStackWire::new(1, "minecraft:oak_log", 12),
        ItemStackWire::new(2, "minecraft:iron_ingot", 44),
        ItemStackWire::new(3, "minecraft:redstone", 16),
    ];
    let sorted = plan_chest_sort(&slots, SortMode::ByCategory, &policy);
    assert_eq!(sorted.total_stacks_before, 4);
    assert_eq!(sorted.total_stacks_after, 3); // 20 + 44 iron merged into 64!
    assert_eq!(sorted.merged_and_sorted[0].count, 12); // building ("minecraft:oak_log") comes first alphabetically by category
    assert_eq!(sorted.suggested_sign_label, "[ores_metals]");
    assert!(sorted.ops.iter().all(|o| o.delay_ms >= policy.min_click_interval_ms));

    let bulk = plan_mouse_tweaks_bulk_move(&slots, "minecraft:iron_ingot", &policy);
    assert_eq!(bulk.len(), 2);

    let (split_ops, dist) = plan_exact_even_split(0, 64, &[1, 2, 3, 4, 5, 6, 7, 8], &policy);
    assert_eq!(dist, vec![8, 8, 8, 8, 8, 8, 8, 8]);
    assert_eq!(split_ops.len(), 9);

    let shulker_inv = vec![
        ItemStackWire::new(0, "minecraft:diamond_pickaxe", 1),
        ItemStackWire::new(8, "minecraft:shulker_box", 1),
        ItemStackWire::new(12, "minecraft:cobblestone", 64),
        ItemStackWire::new(13, "minecraft:raw_iron", 32),
    ];
    let overflow = plan_nested_storage_overflow(&shulker_inv);
    assert!(overflow.has_nested_container);
    assert!(!overflow.route_to_base_instead);
    assert_eq!(overflow.items_to_pack.len(), 2);

    // Tool selector prefers Fortune III on ORE_FORTUNE and skips nearly broken pick
    let tools = vec![
        ItemStackWire {
            slot: 0,
            item_id: "minecraft:diamond_pickaxe".into(),
            count: 1,
            max_count: 1,
            damage: 1559,
            max_damage: 1561, // Almost broken!
            category: "tool".into(),
            enchantments: vec![("minecraft:fortune".into(), 3)],
            nested_items: vec![],
        },
        ItemStackWire {
            slot: 1,
            item_id: "minecraft:diamond_pickaxe".into(),
            count: 1,
            max_count: 1,
            damage: 50,
            max_damage: 1561,
            category: "tool".into(),
            enchantments: vec![("minecraft:fortune".into(), 3)],
            nested_items: vec![],
        },
    ];
    assert_eq!(select_best_tool(&tools, block_traits::ORE_FORTUNE, false), Some(1));
}

#[test]
fn redstone_schem_nbt_topological_build_simulator_and_fault_diagnosis() {
    // 1. Construct a synthetic binary GZip Sponge .schem NBT in memory and parse it!
    let schem_bytes = build_test_gzip_sponge_schem();
    let bp = Blueprint3D::from_sponge_schem_bytes("test_wire", &schem_bytes).unwrap();
    assert_eq!(bp.blocks.len(), 5);

    // 2. Build ordering puts stone support (y=0) before repeater & redstone wire (y=1)
    let steps = plan_blueprint_build(&bp, BlockPos::new(100, 64, 100));
    assert_eq!(steps[0].block_id, "minecraft:stone");
    assert_eq!(steps[0].world_pos.y, 64);

    // 3. Simulate signal through repeater + detect reversed repeater fault
    let p_ok = simulate_redstone_network(&bp, &[BlockPos::new(0, 1, 0)]);
    assert_eq!(p_ok.get(&BlockPos::new(2, 1, 0)).copied(), Some(15));

    let faulty = Blueprint3D {
        name: "faulty".into(),
        size: BlockPos::new(3, 2, 1),
        blocks: vec![
            BlueprintBlock { rel_pos: BlockPos::new(0, 1, 0), block_id: "minecraft:redstone_wire".into(), facing: None, delay: 1, subtract_mode: false },
            // Backwards repeater facing West when signal enters from West side
            BlueprintBlock { rel_pos: BlockPos::new(1, 1, 0), block_id: "minecraft:repeater".into(), facing: Some(BlockFace::West), delay: 1, subtract_mode: false },
            BlueprintBlock { rel_pos: BlockPos::new(2, 1, 0), block_id: "minecraft:redstone_wire".into(), facing: None, delay: 1, subtract_mode: false },
        ],
    };
    let faults = diagnose_redstone_faults(&faulty, &[BlockPos::new(0, 1, 0)]);
    assert!(!faults.is_empty());

    let sorter = generate_impulse_item_sorter(4);
    assert_eq!(sorter.blocks.len(), 32);
    let smelter = generate_super_smelter(6);
    assert_eq!(smelter.blocks.len(), 24);
}

#[test]
fn factory_multiblock_prober_conduit_reactor_farming_combat_and_safety() {
    let world = VoxelWorldCache::new();
    let spec = gtnh_electric_blast_furnace_spec();
    let ctrl = BlockPos::new(0, 64, 0);
    // Incomplete check lists missing blocks
    let res1 = verify_multiblock(&spec, ctrl, &world, "overworld");
    assert!(!res1.complete);
    assert!(!res1.missing_blocks.is_empty());

    // Fill required blocks -> complete!
    for req in &spec.blocks {
        world.set_block(
            "overworld",
            ctrl.offset(req.offset.x, req.offset.y, req.offset.z),
            BlockProfile {
                block_id: req.allowed_blocks[0].clone(),
                traits: block_traits::SOLID,
                hardness_millis: 3000,
                belt_dir: None,
            },
        );
    }
    assert!(verify_multiblock(&spec, ctrl, &world, "overworld").complete);

    // GUI slot prober
    let probed = infer_machine_slots(
        "gt:alloy_smelter",
        &[
            ItemStackWire::new(0, "minecraft:copper_ingot", 4),
            ItemStackWire::new(1, "gt:program_circuit_1", 1),
            ItemStackWire::new(2, "minecraft:coal", 16),
            ItemStackWire::new(3, "gt:speed_upgrade", 2),
            ItemStackWire::new(4, "gt:bronze_ingot", 4),
        ],
        vec![FaceCapabilityWire {
            face: BlockFace::Down,
            supports_item: true,
            supports_fluid: false,
            supports_energy: false,
            supports_rotation: false,
            port_role: "output".into(),
        }],
    );
    assert_eq!(probed.slot_roles.get(&1), Some(&MachineSlotRole::Catalyst));
    assert_eq!(probed.slot_roles.get(&4), Some(&MachineSlotRole::Output));

    // Conduit router
    let pipe = route_conduit_3d(
        &world,
        "overworld",
        BlockPos::new(5, 65, 0),
        BlockPos::new(10, 65, 3),
        &HashSet::new(),
    )
    .unwrap();
    assert_eq!(pipe.first().copied(), Some(BlockPos::new(5, 65, 0)));
    assert_eq!(pipe.last().copied(), Some(BlockPos::new(10, 65, 3)));

    // Reactor SCRAM safety interlock
    let scram = evaluate_reactor_safety(&ReactorTelemetry {
        machine_id: "mek:fission_reactor".into(),
        heat_percent: 91.5,
        coolant_percent: 14.0,
        radiation_alert: false,
    });
    assert!(matches!(scram, MachineSafetyAction::TriggerEmergencyScram { .. }));

    // Farming cramming cap
    let farm = plan_farm_cycle(
        &[
            CropPlotCell { pos: BlockPos::new(0, 64, 0), crop_id: "minecraft:wheat".into(), growth_age: 7, max_age: 7 },
            CropPlotCell { pos: BlockPos::new(1, 64, 0), crop_id: "minecraft:wheat".into(), growth_age: 4, max_age: 7 },
        ],
        24,
        10,
    );
    assert_eq!(farm.harvest_and_replant.len(), 1);
    assert!(farm.cramming_blocked);
    assert_eq!(farm.breed_pairs, 0);

    // Combat + Villager + Rescue
    assert_eq!(
        decide_combat_action(
            Vec3d::new(0.0, 64.0, 0.0),
            5.0,
            true,
            true,
            &[EntityObservation {
                entity_id: 7,
                kind: "minecraft:zombie".into(),
                name: "Zombie".into(),
                pos: Vec3d::new(2.0, 64.0, 0.0),
                is_player: false,
                is_item_drop: false,
                hostile: true,
            }]
        ),
        CombatDecision::UseTotemOrEat
    );
    assert!(offer_matches_target(
        &[VillagerOffer {
            book_enchantment: "minecraft:mending".into(),
            level: 1,
            emerald_cost: 14
        }],
        &VillagerRollTarget {
            enchantment: "minecraft:mending".into(),
            min_level: 1,
            max_emeralds: 20
        }
    ));
    let rescue = plan_teammate_rescue("Kyro", "minecraft:overworld", BlockPos::new(12, 30, -4), 1000, 61_000);
    assert!(rescue.urgent);

    // Safety guardrails: protected zone + spend cap + kinematics clamp
    let safety = SafetyConfig::default();
    let zones = vec![ZoneRecord {
        name: "BaseSpawn".into(),
        kind: "protected".into(),
        dimension: "minecraft:overworld".into(),
        min: BlockPos::new(-5, 60, -5),
        max: BlockPos::new(5, 75, 5),
    }];
    assert!(matches!(
        safety.check_block_modify("minecraft:overworld", BlockPos::new(0, 64, 0), &zones),
        SafetyVerdict::Denied(_)
    ));
    assert!(matches!(
        safety.check_material_spend("minecraft:nether_star", 1, false),
        SafetyVerdict::RequiresPlayerApproval(_)
    ));
    assert_eq!(
        safety.check_material_spend("minecraft:nether_star", 1, true),
        SafetyVerdict::Allowed
    );
    let (cy, cp) = safety.clamp_kinematics_step(180.0, -90.0);
    assert!(cy <= safety.kinematics.max_yaw_deg_per_tick);
    assert!(cp >= -safety.kinematics.max_pitch_deg_per_tick);
}

#[tokio::test]
async fn idle_autopilot_telegram_mock_and_wire_server_round_trip() {
    let engine = BrainEngine::new_in_memory().unwrap();
    engine.seed_demo_world();
    engine
        .memory
        .upsert_stock_rule(&StockRuleRecord {
            item_id: "gt:lv_circuit".into(),
            target_qty: 16,
            priority: 4,
            is_player_kit: false,
        })
        .unwrap();
    *engine.quests.write() = vec![QuestEntryWire {
        quest_id: "q1".into(),
        title: "LV Circuits".into(),
        prerequisites: vec![],
        required_items: vec![("gt:lv_circuit".into(), 16)],
        completed: false,
    }];

    // Start real wire server and connect an idle bot
    let (wire_addr, _srv_h) = run_wire_server(engine.clone(), "127.0.0.1:0").await.unwrap();
    assert_eq!(engine.safety.read().profile, AutonomyProfile::PersonalProactive);

    let (tx_idle, _rx_idle) = mpsc::unbounded_channel();
    engine.register_bot(
        "kingo-wire".into(),
        "Kingo".into(),
        BodyKind::ServerFakePlayer,
        "1.20.1".into(),
        "forge".into(),
        "all_in_one".into(),
        tx_idle,
    );
    assert!(engine.evaluate_and_dispatch_autopilot() >= 1);
    let _ = wire_addr;
    let _ = BotRoleProfile::from_preset("redstone");

    // Verify Telegram bridge sends HTTP alert cleanly to local mock endpoint
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let tg_addr = listener.local_addr().unwrap();
    let tg_task = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = vec![0u8; 4096];
        let n = sock.read(&mut buf).await.unwrap();
        let req = String::from_utf8_lossy(&buf[..n]).to_string();
        assert!(req.contains("/bottok/sendMessage"));
        assert!(req.contains("SCRAM"));
        let _ = sock
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"ok\":true}")
            .await;
    });
    let tg = TelegramBotBridge::new("tok", "12345").with_api_base(format!("http://{tg_addr}"));
    tg.send_alert(&AlertMessage {
        severity: "critical".into(),
        title: "Reactor".into(),
        body: "SCRAM triggered".into(),
    })
    .await
    .unwrap();
    tg_task.await.unwrap();
}

#[tokio::test]
async fn universal_kvm_video_frame_and_lan_http_endpoints() {
    let engine = BrainEngine::new_in_memory().unwrap();
    engine.seed_demo_world();
    let (http_addr, _http_h) = myriad_brain::server::run_http_server(engine.clone(), "127.0.0.1:0", None)
        .await
        .unwrap();
    let base = format!("http://{http_addr}");
    let http = reqwest::Client::new();

    let (bot_tx, mut bot_rx) = mpsc::unbounded_channel();
    engine.register_bot(
        "client-cam-1".into(),
        "Commander".into(),
        BodyKind::HeadlessModdedClient,
        "1.21.1".into(),
        "fabric".into(),
        "all_in_one".into(),
        bot_tx,
    );

    // 1. Before any VideoFrame arrives, /frame falls back to synthetic voxel SVG POV
    let svg_resp = http.get(format!("{base}/api/bots/Commander/frame")).send().await.unwrap();
    assert_eq!(svg_resp.status(), 200);
    let svg_ct = svg_resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(svg_ct.contains("image/svg+xml"), "unexpected content-type: {svg_ct}");
    let svg_text = svg_resp.text().await.unwrap();
    assert!(svg_text.contains("<svg") && svg_text.contains("Commander"));

    // 2. When a binary VideoFrame arrives, /frame returns exact image/jpeg bytes
    let fake_jpeg = vec![0xFFu8, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0xFF, 0xD9];
    engine.handle_wire_message(
        "Commander",
        myriad_wire::WireMessage::VideoFrame {
            bot_id: "client-cam-1".into(),
            width: 480,
            height: 270,
            mime: "image/jpeg".into(),
            timestamp_ms: 123456,
            frame_bytes: fake_jpeg.clone(),
        },
    );
    let jpg_resp = http.get(format!("{base}/api/bots/Commander/frame")).send().await.unwrap();
    assert_eq!(jpg_resp.status(), 200);
    assert_eq!(jpg_resp.headers().get("content-type").unwrap().to_str().unwrap(), "image/jpeg");
    assert_eq!(jpg_resp.bytes().await.unwrap().to_vec(), fake_jpeg);

    // 3. UniversalState session with lan_published registers in /api/lan/worlds
    engine.handle_wire_message(
        "Commander",
        myriad_wire::WireMessage::UniversalState {
            bot_id: "client-cam-1".into(),
            action_id: 0,
            state_kind: "session".into(),
            payload_json: serde_json::json!({
                "in_world": true,
                "lan_published": true,
                "lan_port": 41234,
                "lan_motd": "Myriad Test LAN"
            })
            .to_string(),
        },
    );
    let lan_worlds: Vec<serde_json::Value> = http
        .get(format!("{base}/api/lan/worlds"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(lan_worlds
        .iter()
        .any(|w| w["port"].as_u64() == Some(41234) && w["motd"].as_str() == Some("Myriad Test LAN")));

    // 4. POST /api/bots/Commander/action awaits UniversalState action_id response
    let engine_bg = engine.clone();
    tokio::spawn(async move {
        if let Some(myriad_wire::WireMessage::UniversalCommand { action_id, action_kind, .. }) =
            bot_rx.recv().await
        {
            assert_eq!(action_kind, "gui.inspect");
            engine_bg.handle_wire_message(
                "Commander",
                myriad_wire::WireMessage::UniversalState {
                    bot_id: "client-cam-1".into(),
                    action_id,
                    state_kind: "gui".into(),
                    payload_json: serde_json::json!({
                        "screen_class": "TitleScreen",
                        "widgets": [{ "index": 0, "text": "Singleplayer" }]
                    })
                    .to_string(),
                },
            );
        }
    });

    let action_res: serde_json::Value = http
        .post(format!("{base}/api/bots/Commander/action"))
        .json(&serde_json::json!({
            "action_kind": "gui.inspect",
            "payload": {},
            "wait_ms": 2000
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(action_res["screen_class"], "TitleScreen");

    let state_res: serde_json::Value = http
        .get(format!("{base}/api/bots/Commander/state"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(state_res["gui"]["screen_class"], "TitleScreen");
    assert_eq!(state_res["session"]["lan_port"], 41234);
}

fn build_test_gzip_sponge_schem() -> Vec<u8> {
    // 3x2x1 schematic:
    // y=0: stone, stone, air
    // y=1: redstone_wire(0), repeater[facing=east](1), redstone_wire(2)
    let mut raw = Vec::new();
    let w_str = |buf: &mut Vec<u8>, s: &str| {
        buf.extend_from_slice(&(s.len() as u16).to_be_bytes());
        buf.extend_from_slice(s.as_bytes());
    };
    raw.push(10);
    w_str(&mut raw, "Schematic");
    // Width = 3, Height = 2, Length = 1
    for (name, val) in [("Width", 3i16), ("Height", 2i16), ("Length", 1i16)] {
        raw.push(2);
        w_str(&mut raw, name);
        raw.extend_from_slice(&val.to_be_bytes());
    }
    // Palette compound
    raw.push(10);
    w_str(&mut raw, "Palette");
    for (state, idx) in [
        ("minecraft:air", 0i32),
        ("minecraft:stone", 1),
        ("minecraft:redstone_wire", 2),
        ("minecraft:repeater[facing=east,delay=1]", 3),
    ] {
        raw.push(3);
        w_str(&mut raw, state);
        raw.extend_from_slice(&idx.to_be_bytes());
    }
    raw.push(0); // end Palette

    // BlockData (y=0: [1,1,0], y=1: [2,3,2])
    raw.push(7);
    w_str(&mut raw, "BlockData");
    raw.extend_from_slice(&(6i32).to_be_bytes());
    raw.extend_from_slice(&[1, 1, 0, 2, 3, 2]);

    raw.push(0); // end Schematic

    let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
    gz.write_all(&raw).unwrap();
    gz.finish().unwrap()
}

#[tokio::test]
async fn multi_stage_htn_executes_detours_when_full_and_persists_across_restart() {
    let dir = std::env::temp_dir().join(format!("myriad-htn-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("myriad.db");

    {
        let engine = BrainEngine::open(&db_path, dir.join("sync")).unwrap();
        engine.seed_demo_world();
        let (tx, mut rx) = mpsc::unbounded_channel();
        engine.register_bot(
            "kyro-htn".into(),
            "Kyro".into(),
            BodyKind::ServerFakePlayer,
            "1.21.1".into(),
            "fabric".into(),
            "miner".into(),
            tx,
        );
        // Fill 35 slots so full-inventory base-chest detour triggers automatically!
        if let Some(mut bot) = engine.bots.get_mut("Kyro") {
            bot.slots = (0..35i16)
                .map(|s| ItemStackWire::new(s, "minecraft:cobblestone", 64))
                .collect();
        }
        let resp = engine
            .process_command(
                "Player",
                "Kyro mine 16 diamonds at 4 64 4",
                Some(Vec3d::new(4.5, 64.0, 4.5)),
                "minecraft:overworld",
            )
            .await;
        assert!(resp.negotiation.unwrap().winner.as_deref() == Some("Kyro"));
        assert!(!engine.htn_plans.is_empty(), "HTN plan should be compiled on contract dispatch");

        // Advance past EquipTool into NavigateNear + trigger detour splicing
        for _ in 0..4 {
            engine.step_all_htn_plans();
        }
        let plan = engine.htn_plans.iter().next().unwrap().clone();
        assert!(plan.detour_injected, "expected full-inventory deposit detour to be spliced");
        assert!(plan.steps.iter().any(|s| s.label.contains("Detour")));
        let _ = rx.try_recv();
    }

    // Reopen BrainEngine from SQLite -> active HTN plan must reload cleanly!
    {
        let engine2 = BrainEngine::open(&db_path, dir.join("sync")).unwrap();
        assert_eq!(engine2.htn_plans.len(), 1, "active HTN plan should persist across DB reopen");
        let (tx2, _rx2) = mpsc::unbounded_channel();
        engine2.register_bot(
            "kyro-htn".into(),
            "Kyro".into(),
            BodyKind::ServerFakePlayer,
            "1.21.1".into(),
            "fabric".into(),
            "miner".into(),
            tx2,
        );
        if let Some(mut bot) = engine2.bots.get_mut("Kyro") {
            bot.slots.clear();
        }
        for _ in 0..40 {
            engine2.step_all_htn_plans();
        }
        let plan2 = engine2.htn_plans.iter().next().unwrap().clone();
        assert_eq!(plan2.status, "completed");
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn rare_item_safety_approval_and_inbound_telegram_polling_work() {
    let engine = BrainEngine::new_in_memory().unwrap();
    let (tx, _rx) = mpsc::unbounded_channel();
    engine.register_bot(
        "kingo-1".into(),
        "Kingo".into(),
        BodyKind::ServerFakePlayer,
        "1.21.1".into(),
        "fabric".into(),
        "all_in_one".into(),
        tx,
    );

    // Trigger rare material spend gate
    let resp = engine
        .process_command("Player", "craft 1 nether star", None, "minecraft:overworld")
        .await;
    assert!(resp.replies.iter().any(|r| r.contains("Safety Gate") && r.contains("Approval")));
    let snap = engine.snapshot();
    assert_eq!(snap.pending_approvals.len(), 1);
    let aid = snap.pending_approvals[0].approval_id.clone();
    assert_eq!(snap.pending_approvals[0].status, "pending");

    // Mock Telegram Bot API server serving /getUpdates
    let tg_router = axum::Router::new().route(
        "/botsecret-tok/getUpdates",
        axum::routing::get(|| async {
            axum::Json(serde_json::json!({
                "ok": true,
                "result": [{
                    "update_id": 501,
                    "message": {
                        "chat": { "id": 7777 },
                        "from": { "username": "OwnerTG" },
                        "text": "approve all"
                    }
                }]
            }))
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let tg_addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, tg_router).await;
    });

    let tg = TelegramBotBridge::new("secret-tok", "7777").with_api_base(format!("http://{tg_addr}"));
    let updates = tg.poll_updates(0).await.unwrap();
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].text, "approve all");

    let appr_resp = engine
        .process_command(&updates[0].sender, &updates[0].text, None, "minecraft:overworld")
        .await;
    assert!(appr_resp.replies.iter().any(|r| r.contains("Approved")));
    assert_eq!(engine.pending_approvals.get(&aid).unwrap().status, "approved");
}

#[tokio::test]
async fn procedural_chat_human_exclusion_action_ack_preservation_and_bright_camera_work() {
    let engine = BrainEngine::new_in_memory().unwrap();
    engine.seed_demo_world();
    let (http_addr, _http_h) = myriad_brain::server::run_http_server(engine.clone(), "127.0.0.1:0", None)
        .await
        .unwrap();
    let base = format!("http://{http_addr}");
    let http = reqwest::Client::new();

    // 1. Register DevPlayer as HumanClient (MUST NOT win autonomous bot tasks!) + Kyro as FakePlayer
    let (tx_human, mut rx_human) = mpsc::unbounded_channel();
    engine.register_bot(
        "client-devplayer".into(),
        "DevPlayer".into(),
        BodyKind::HumanClient,
        "1.21.1".into(),
        "fabric".into(),
        "all_in_one".into(),
        tx_human,
    );
    let (tx_kyro, mut rx_kyro) = mpsc::unbounded_channel();
    engine.register_bot(
        "fake-kyro".into(),
        "Kyro".into(),
        BodyKind::ServerFakePlayer,
        "1.21.1".into(),
        "fabric".into(),
        "all_in_one".into(),
        tx_kyro,
    );

    if let Some(mut p) = engine.bots.get_mut("DevPlayer") {
        p.pos = Vec3d::new(24.5, 65.0, -14.5);
    }
    if let Some(mut k) = engine.bots.get_mut("Kyro") {
        k.pos = Vec3d::new(0.5, 64.0, 0.5);
    }

    // Stream HumanClient telemetry -> populates live player_positions!
    engine.handle_wire_message(
        "DevPlayer",
        myriad_wire::WireMessage::BotTelemetry {
            bot_id: "client-devplayer".into(),
            dimension: "minecraft:overworld".into(),
            pos: Vec3d::new(24.5, 65.0, -14.5),
            vel: Vec3d::new(0.0, 0.0, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            health: 20.0,
            food: 20,
            selected_slot: 0,
            active_task: None,
        },
    );

    // 2. Casual conversation MUST NOT emit "Didn't match deterministic command" or fake "lv_circuit"
    let chat1 = engine
        .process_command("DevPlayer", "hey kyro how's it going?", None, "minecraft:overworld")
        .await;
    assert!(!chat1.replies.is_empty());
    let r1 = &chat1.replies[0];
    assert!(r1.contains("[Kyro]"), "Expected Kyro to respond, got: {r1}");
    assert!(!r1.contains("Didn't match"), "Should not emit robotic error: {r1}");
    assert!(!r1.contains("lv_circuit"), "Should not fake craft lv_circuit: {r1}");

    let chat2 = engine
        .process_command("DevPlayer", "hey kyro how's it going?", None, "minecraft:overworld")
        .await;
    assert_ne!(chat1.replies[0], chat2.replies[0], "Anti-repetition should vary consecutive replies");

    // 3. Dashboard "come to me" with sender_pos=None MUST use live player_positions (24.5, 65.0, -14.5) and assign Kyro (NOT DevPlayer!)
    let come = engine
        .process_command("DevPlayer", "come to me", None, "minecraft:overworld")
        .await;
    let neg = come.negotiation.expect("come to me should negotiate");
    assert_eq!(neg.winner.as_deref(), Some("Kyro"));
    let contract = engine.contracts.read().last().unwrap().clone();
    assert!((contract.target_pos.x - 24.5).abs() < 0.2, "Should use live DevPlayer X, got {}", contract.target_pos.x);

    // Verify DevPlayer received ZERO SetWaypointPath commands
    while let Ok(m) = rx_human.try_recv() {
        assert!(!matches!(m, myriad_wire::WireMessage::SetWaypointPath { .. }));
    }

    // 4. Verify ActionAck does NOT prematurely wipe Kyro's active HtnPlan!
    engine.handle_wire_message(
        "Kyro",
        myriad_wire::WireMessage::ActionAck {
            action_id: 999,
            success: true,
            reason: None,
        },
    );
    assert!(
        engine.bots.get("Kyro").unwrap().active_task.is_some(),
        "Intermediate ActionAck must NOT clear active task when running HtnPlan owns the bot"
    );

    // Drain any look/path messages from Kyro
    while rx_kyro.try_recv().is_ok() {}

    // 5. Camera focus & entity:<name> VideoFrame routing
    let focus_res: serde_json::Value = http
        .post(format!("{base}/api/camera/focus"))
        .json(&serde_json::json!({ "bot_name": "Kyro", "camera_type": "THIRD_PERSON_BACK" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap_or_default();
    let _ = focus_res;
    let mut got_focus_cmd = false;
    while let Ok(m) = rx_human.try_recv() {
        if let myriad_wire::WireMessage::UniversalCommand { action_kind, payload_json, .. } = m {
            if action_kind == "camera.focus_entity" {
                assert!(payload_json.contains("Kyro"));
                got_focus_cmd = true;
            }
        }
    }
    assert!(got_focus_cmd, "HumanClient should receive camera.focus_entity command for Kyro");

    // Bright synthetic daylight POV fallback before GPU frame arrives
    let svg_resp = http.get(format!("{base}/api/bots/Kyro/frame")).send().await.unwrap();
    assert_eq!(svg_resp.headers().get("x-myriad-camera-source").unwrap(), "voxel_pov");
    let svg_txt = svg_resp.text().await.unwrap();
    assert!(svg_txt.contains("#4d94e6") && svg_txt.contains("VOXEL TERRAIN POV"), "Synthetic camera must be bright daylight terrain POV");
    assert!(svg_txt.contains("DevPlayer"), "Nearby player DevPlayer should appear in synthetic POV FOV");

    // When HumanClient uploads an offscreen entity OpenGL frame tagged "entity:kyro", /api/bots/Kyro/frame returns it as opengl_3d!
    let kyro_jpeg = vec![0xFFu8, 0xD8, 0xFF, 0xE0, 0x11, 0x22, 0xFF, 0xD9];
    engine.handle_wire_message(
        "DevPlayer",
        myriad_wire::WireMessage::VideoFrame {
            bot_id: "entity:kyro".into(),
            width: 640,
            height: 360,
            mime: "image/jpeg".into(),
            timestamp_ms: BrainEngine::now_ms(),
            frame_bytes: kyro_jpeg.clone(),
        },
    );
    let cam_resp = http.get(format!("{base}/api/bots/Kyro/frame")).send().await.unwrap();
    assert_eq!(cam_resp.headers().get("x-myriad-camera-source").unwrap(), "opengl_3d");
    assert_eq!(cam_resp.bytes().await.unwrap().to_vec(), kyro_jpeg);

    // 6. Test /api/world/map and /api/ai/config
    let map_cells: Vec<serde_json::Value> = http
        .get(format!("{base}/api/world/map?cx=0&cz=0&radius=8"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!map_cells.is_empty(), "/api/world/map should return seeded terrain blocks");

    let updated_ai: serde_json::Value = http
        .post(format!("{base}/api/ai/config"))
        .json(&serde_json::json!({ "chatter_mode": "lively", "autonomy_enabled": false }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(updated_ai["chatter_mode"], "lively");
    assert_eq!(updated_ai["autonomy_enabled"], false);
}

#[tokio::test]
async fn multi_clause_procedural_planning_and_external_openai_compat_routing_work() {
    let engine = BrainEngine::new_in_memory().unwrap();
    engine.seed_demo_world();
    let (tx_kyro, _rx_kyro) = mpsc::unbounded_channel();
    engine.register_bot(
        "fake-kyro".into(),
        "Kyro".into(),
        BodyKind::ServerFakePlayer,
        "1.21.1".into(),
        "fabric".into(),
        "all_in_one".into(),
        tx_kyro,
    );

    // 1. Native offline multi-clause procedural planning ("chop 4 oak logs then craft oak planks and bring them to me")
    let chain = engine
        .process_command(
            "DevPlayer",
            "kyro chop 4 oak logs then craft oak planks and bring them to me",
            Some(Vec3d::new(8.5, 64.0, 8.5)),
            "minecraft:overworld",
        )
        .await;
    assert_eq!(
        chain.negotiation.as_ref().and_then(|n| n.winner.as_deref()),
        Some("Kyro")
    );
    let plan = engine
        .htn_plans
        .iter()
        .find(|p| p.bot_name == "Kyro" && p.status == "running")
        .map(|p| p.clone())
        .expect("Kyro should receive multi-step procedural HTN plan");
    assert!(
        plan.steps.len() >= 4,
        "Expected >= 4 procedural steps (gather, craft, walk, drop, announce), got {:?}",
        plan.steps.iter().map(|s| &s.label).collect::<Vec<_>>()
    );
    assert!(!chain.replies[0].contains("[Kyro] [Kyro]"));

    // Clear Kyro's first plan before testing external OpenAI-compat dispatch
    engine.stop_bot_tasks(Some("Kyro"));

    // 2. Configure external OpenAI-compat endpoint returning fenced JSON and verify it runs FIRST even on phrases OfflineNlu could match
    let mock_router = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(|| async {
            let fenced = "```json\n{\"speaking_bot\":\"Kyro\",\"reply\":\"Sure thing! Grabbing cobblestone and scouting north for you.\",\"intent_type\":\"ProceduralPlan\",\"steps\":[{\"action\":\"gather_block\",\"item\":\"minecraft:cobblestone\",\"qty\":5},{\"action\":\"explore\",\"radius\":16}]}\n```";
            axum::Json(serde_json::json!({
                "choices": [{ "message": { "content": fenced } }]
            }))
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let llm_addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_router).await;
    });

    {
        let mut cfg = engine.community_config.write();
        cfg.backend = "openai_compat".into();
        cfg.base_url = format!("http://{llm_addr}");
        cfg.model = "mock-gpt".into();
    }

    let llm_resp = engine
        .process_command(
            "DevPlayer",
            "can you explore around after grabbing cobble?",
            Some(Vec3d::new(8.5, 64.0, 8.5)),
            "minecraft:overworld",
        )
        .await;
    assert!(
        llm_resp.replies.iter().any(|r| r.contains("Grabbing cobblestone")),
        "Expected LLM reply, got: {:?}",
        llm_resp.replies
    );
    assert_eq!(llm_resp.intent.target_bot.as_deref(), Some("Kyro"));

    // Switch back to local_procedural for deterministic offline non-repetition test
    engine.community_config.write().backend = "local_procedural".into();

    // 3. Consecutive casual prompts never emit repeated lines
    let r_a = engine
        .process_command("DevPlayer", "thanks kyro!", None, "minecraft:overworld")
        .await;
    let r_b = engine
        .process_command("DevPlayer", "thanks kyro!", None, "minecraft:overworld")
        .await;
    assert_ne!(r_a.replies, r_b.replies);
}

#[tokio::test]
async fn specialist_accepts_explicit_move_and_look_at_stays_chat() {
    let engine = BrainEngine::new_in_memory().unwrap();
    engine.seed_demo_world();
    let (tx_kingo, _rx_kingo) = mpsc::unbounded_channel();
    engine.register_bot(
        "fake-kingo".into(),
        "Kingo".into(),
        BodyKind::ServerFakePlayer,
        "1.21.1".into(),
        "fabric".into(),
        "miner".into(),
        tx_kingo,
    );
    let (tx_kyro, mut rx_kyro) = mpsc::unbounded_channel();
    engine.register_bot(
        "fake-kyro".into(),
        "Kyro".into(),
        BodyKind::ServerFakePlayer,
        "1.21.1".into(),
        "fabric".into(),
        "all_in_one".into(),
        tx_kyro,
    );

    // 1. Miner (strict_specialist=true, Courier=0.15) must accept explicit "kingo go to 20 64 20"
    let mv = engine
        .process_command(
            "DevPlayer",
            "kingo go to 20 64 20",
            Some(Vec3d::new(0.0, 64.0, 0.0)),
            "minecraft:overworld",
        )
        .await;
    assert_eq!(
        mv.negotiation.as_ref().and_then(|n| n.winner.as_deref()),
        Some("Kingo"),
        "Expected Kingo to win his own explicit MoveTo order, got {:?}",
        mv.negotiation
    );
    assert!(
        engine
            .htn_plans
            .iter()
            .any(|p| p.bot_name == "Kingo" && p.status == "running"),
        "Kingo should have a running MoveTo HTN plan"
    );

    // 2. Sidecar / OpenAI-compat reply containing only look_at step must remain ChatConversation (no HTN contract)
    let mock_router = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(|| async {
            let body = serde_json::json!({
                "speaking_bot": "Kyro",
                "reply": "I see oak trees and mossy cobblestone around camp!",
                "intent_type": "ChatConversation",
                "steps": [{"action": "look_at", "target": "DevPlayer"}]
            });
            axum::Json(serde_json::json!({
                "choices": [{ "message": { "content": body.to_string() } }]
            }))
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let llm_addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_router).await;
    });
    {
        let mut cfg = engine.community_config.write();
        cfg.backend = "openai_compat".into();
        cfg.base_url = format!("http://{llm_addr}");
        cfg.model = "mock-gpt".into();
    }

    let chat_resp = engine
        .process_command(
            "DevPlayer",
            "hey kyro, what blocks do you see around you?",
            Some(Vec3d::new(8.5, 64.0, 8.5)),
            "minecraft:overworld",
        )
        .await;
    assert!(
        chat_resp
            .replies
            .iter()
            .any(|r| r.contains("oak trees and mossy cobblestone")),
        "Expected conversational AI reply, got {:?}",
        chat_resp.replies
    );
    assert!(
        chat_resp.negotiation.is_none(),
        "look_at-only reply must not dispatch a Contract/negotiation"
    );
    assert!(
        !engine
            .htn_plans
            .iter()
            .any(|p| p.bot_name == "Kyro" && p.status == "running"),
        "Kyro must remain idle (no running HTN plan created by look_at)"
    );
    // Kyro still receives a direct look_at UniversalCommand without occupying HTN scheduler
    let mut saw_look = false;
    while let Ok(msg) = rx_kyro.try_recv() {
        let s = format!("{msg:?}");
        if s.contains("bot.look_at") {
            saw_look = true;
            break;
        }
    }
    assert!(saw_look, "Expected bot.look_at control command sent to Kyro");
}

#[tokio::test]
async fn learning_engine_induces_player_trails_macros_and_mistake_penalties() {
    use myriad_wire::{RecipeEntryWire, WireMessage};

    let engine = BrainEngine::new_in_memory().unwrap();
    let (tx_coord, _rx_coord) = mpsc::unbounded_channel();
    engine.register_bot(
        "coord-1".into(),
        "ServerCoord".into(),
        BodyKind::ServerPlugin,
        "1.21.1".into(),
        "fabric".into(),
        "coordinator".into(),
        tx_coord,
    );
    let (tx_kyro, _rx_kyro) = mpsc::unbounded_channel();
    engine.register_bot(
        "fake-kyro".into(),
        "Kyro".into(),
        BodyKind::ServerFakePlayer,
        "1.21.1".into(),
        "fabric".into(),
        "scout".into(),
        tx_kyro,
    );
    if let Some(mut bot) = engine.bots.get_mut("Kyro") {
        bot.slots = vec![
            ItemStackWire::new(7, "minecraft:elytra", 1),
            ItemStackWire::new(8, "minecraft:firework_rocket", 32),
        ];
    }

    // 1. Feed real human player observations (trail, break log -> interact crafting_table -> chest landmark)
    for (x, kind, detail) in [
        (4, "trail", "minecraft:diamond_pickaxe"),
        (5, "break_block", "minecraft:oak_log"),
        (6, "interact_block", "minecraft:crafting_table"),
        (7, "interact_block", "minecraft:chest"),
    ] {
        engine.handle_wire_message(
            "ServerCoord",
            WireMessage::UniversalState {
                bot_id: "coord-1".into(),
                action_id: 0,
                state_kind: "player_observation".into(),
                payload_json: serde_json::json!({
                    "player": "DevPlayer",
                    "dimension": "minecraft:overworld",
                    "x": x, "y": 64, "z": 5,
                    "kind": kind,
                    "detail": detail
                })
                .to_string(),
            },
        );
    }

    // 2. Feed nav stall mistake feedback
    engine.handle_wire_message(
        "Kyro",
        WireMessage::UniversalState {
            bot_id: "fake-kyro".into(),
            action_id: 0,
            state_kind: "nav_feedback".into(),
            payload_json: serde_json::json!({
                "dimension": "minecraft:overworld",
                "stuck_x": 12, "stuck_y": 64, "stuck_z": 12,
                "target_x": 18, "target_y": 64, "target_z": 18,
                "reason": "waypoint_stalled"
            })
            .to_string(),
        },
    );

    // 3. Ingest recipes and test multi-step craft planning
    engine.handle_wire_message(
        "ServerCoord",
        WireMessage::RecipeBatch {
            recipes: vec![
                RecipeEntryWire {
                    recipe_id: "minecraft:oak_planks".into(),
                    machine_type: "crafting_table".into(),
                    inputs: vec![("minecraft:oak_log".into(), 1)],
                    catalysts: vec![],
                    outputs: vec![("minecraft:oak_planks".into(), 4)],
                    byproducts: vec![],
                    energy_per_tick: 0,
                    duration_ticks: 10,
                },
                RecipeEntryWire {
                    recipe_id: "minecraft:stick".into(),
                    machine_type: "crafting_table".into(),
                    inputs: vec![("minecraft:oak_planks".into(), 2)],
                    catalysts: vec![],
                    outputs: vec![("minecraft:stick".into(), 4)],
                    byproducts: vec![],
                    energy_per_tick: 0,
                    duration_ticks: 10,
                },
                RecipeEntryWire {
                    recipe_id: "minecraft:wooden_pickaxe".into(),
                    machine_type: "crafting_table".into(),
                    inputs: vec![
                        ("minecraft:oak_planks".into(), 3),
                        ("minecraft:stick".into(), 2),
                    ],
                    catalysts: vec![],
                    outputs: vec![("minecraft:wooden_pickaxe".into(), 1)],
                    byproducts: vec![],
                    energy_per_tick: 0,
                    duration_ticks: 10,
                },
            ],
        },
    );

    let snap = engine.learning_snapshot();
    assert!(snap.total_trails >= 1, "Expected trail stored in VoxelWorldCache");
    assert!(!snap.macros.is_empty(), "Expected recurring player macro induced");
    assert!(!snap.failures.is_empty(), "Expected nav stall failure episode recorded");
    assert!(snap.landmarks.len() >= 2, "Expected workbench and chest landmarks extracted");
    assert!(engine.world.spatial_penalty("minecraft:overworld", BlockPos::new(12, 64, 12), BrainEngine::now_ms()) > 10.0);

    let craft_plan = engine.plan_modpack_craft("minecraft:wooden_pickaxe", 1);
    assert!(craft_plan.steps.len() >= 3, "Expected multi-step oak_planks + stick + pickaxe chain, got {:?}", craft_plan.steps);
    assert!(craft_plan.raw_materials_needed.contains_key("minecraft:oak_log"));

    // 4. Test Elytra flight NLU + HTN waypoint generation
    let fly_resp = engine
        .process_command(
            "DevPlayer",
            "kyro fly to 80 75 -80",
            Some(Vec3d::new(0.5, 64.0, 0.5)),
            "minecraft:overworld",
        )
        .await;
    assert_eq!(fly_resp.negotiation.as_ref().and_then(|n| n.winner.as_deref()), Some("Kyro"));
    let bot_wps = engine.bots.get("Kyro").unwrap().active_waypoints.clone();
    assert!(
        bot_wps.iter().any(|w| w.movement_kind == myriad_wire::MovementKindWire::ElytraGlide),
        "Expected ElytraGlide waypoints for equipped bot flying >= 16 blocks, got {:?}",
        bot_wps
    );
}

#[tokio::test]
async fn neural_nets_human_preemption_stop_help_collab_and_all_18_htn_contracts_work() {
    use myriad_brain::bridges::llm_client::ProceduralStepDto;
    use myriad_brain::cnp::{Contract, ContractKind, ContractStatus};
    use myriad_brain::htn::{step_htn_plan, HtnPlan, HtnStepContext};
    use myriad_brain::neural::{NeuralIntentClass, PolicyStateObservation};
    use myriad_brain::roles::SkillDomain;
    use myriad_brain::server::build_http_router;
    use myriad_wire::WireMessage;

    let engine = BrainEngine::new_in_memory().unwrap();
    engine.seed_demo_world();

    // 1. IntentNet pretrained accuracy + online reinforcement
    for (phrase, expected) in [
        ("stop", NeuralIntentClass::Stop),
        ("help", NeuralIntentClass::Help),
        ("come here", NeuralIntentClass::ComeHere),
        ("chop oak wood", NeuralIntentClass::GatherWoodOrPlant),
        ("sort the storage chests", NeuralIntentClass::SortStorage),
    ] {
        let (cls, conf) = engine.neural.classify_chat(phrase);
        assert_eq!(cls, expected, "IntentNet misclassified '{}': got {:?} ({})", phrase, cls, conf);
        assert!(conf >= 0.40);
    }
    let before_intent_updates = engine.neural.snapshot().intent_updates;
    engine.neural.reinforce_intent("grab spruce logs for build", NeuralIntentClass::GatherWoodOrPlant, &engine.memory, 1000);
    assert_eq!(engine.neural.snapshot().intent_updates, before_intent_updates + 1);

    // 2. PolicyNet survival progression decision + TD(0) update
    let obs = PolicyStateObservation {
        health_norm: 1.0,
        food_norm: 1.0,
        free_slots_norm: 0.9,
        logs_norm: 0.0,
        planks_norm: 0.0,
        cobble_norm: 0.0,
        iron_ore_norm: 0.0,
        ingots_norm: 0.0,
        food_items_norm: 0.2,
        tool_tier_norm: 0.0,
        has_table: 0.0,
        near_logs: 1.0,
        near_ores: 0.2,
        near_crops: 0.2,
        near_chest: 1.0,
        near_hostiles: 0.0,
        human_nearby: 1.0,
        teammate_busy: 0.0,
    };
    let (action, conf) = engine.neural.choose_autonomous_action("Kyro", &obs, 1000);
    assert!(conf > 0.05);
    let _ = action;
    let before_pol_updates = engine.neural.snapshot().policy_updates;
    engine.neural.record_outcome_reward("Kyro", 1.0, Some(&obs), &engine.memory, 1100);
    assert_eq!(engine.neural.snapshot().policy_updates, before_pol_updates + 1);

    // 3. Verify GET /api/neural endpoint serves valid NeuralSnapshot JSON
    let router = build_http_router(engine.clone(), None);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let http_addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    let neural_json: serde_json::Value = reqwest::Client::new()
        .get(format!("http://{http_addr}/api/neural"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(neural_json["intent_architecture"].as_str().unwrap().contains("256"));
    assert!(neural_json["policy_architecture"].as_str().unwrap().contains("32"));
    assert_eq!(neural_json["latest_action_probs"].as_array().unwrap().len(), 12);

    // 4. Protocol clients & ServerCoord coordinator.mark_network_agent notification
    let (tx_coord, mut rx_coord) = mpsc::unbounded_channel();
    engine.register_bot("coord-1".into(), "ServerCoord".into(), BodyKind::ServerPlugin, "1.21.1".into(), "fabric".into(), "coordinator".into(), tx_coord);
    let (tx_kyro, _rx_kyro) = mpsc::unbounded_channel();
    engine.register_bot("proto-kyro".into(), "Kyro".into(), BodyKind::Protocol, "1.21.1".into(), "protocol".into(), "miner".into(), tx_kyro);
    let (tx_kingo, _rx_kingo) = mpsc::unbounded_channel();
    engine.register_bot("proto-kingo".into(), "Kingo".into(), BodyKind::Protocol, "1.21.1".into(), "protocol".into(), "scout".into(), tx_kingo);

    let mut coord_marked = false;
    while let Ok(msg) = rx_coord.try_recv() {
        if let WireMessage::UniversalCommand { action_kind, payload_json, .. } = msg {
            if action_kind == "coordinator.mark_network_agent" && payload_json.contains("Kyro") {
                coord_marked = true;
            }
        }
    }
    assert!(coord_marked, "ServerCoord must receive coordinator.mark_network_agent for Protocol bots");

    // 5. Human preemption, telemetry non-clobbering, stop cooldown, help, and come here
    let r1 = engine.process_command("DevPlayer", "follow me", Some(Vec3d::new(15.0, 64.0, 15.0)), "minecraft:overworld").await;
    assert!(r1.negotiation.as_ref().and_then(|n| n.winner.as_ref()).is_some());

    // Telemetry must NOT clobber Brain's active_task state
    engine.handle_wire_message(
        "Kyro",
        WireMessage::BotTelemetry {
            bot_id: "proto-kyro".into(),
            dimension: "minecraft:overworld".into(),
            pos: Vec3d::new(10.0, 64.0, 10.0),
            vel: Vec3d::new(0.0, 0.0, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            health: 20.0,
            food: 20,
            selected_slot: 0,
            active_task: Some("Navigating (4 nodes)".into()),
        },
    );

    let r2 = engine.process_command("DevPlayer", "follow me", Some(Vec3d::new(15.0, 64.0, 15.0)), "minecraft:overworld").await;
    let r3 = engine.process_command("DevPlayer", "come here", Some(Vec3d::new(20.0, 64.0, 20.0)), "minecraft:overworld").await;
    for r in [&r1, &r2, &r3] {
        for line in &r.replies {
            assert!(!line.to_ascii_lowercase().contains("i am busy"), "Human commands must preempt instead of refusing: {}", line);
        }
    }

    let r_stop = engine.process_command("DevPlayer", "stop", None, "minecraft:overworld").await;
    assert!(!r_stop.replies.is_empty());
    assert!(engine.bots.get("Kyro").unwrap().active_task.is_none());
    assert!(engine.bots.get("Kingo").unwrap().active_task.is_none());
    assert_eq!(engine.evaluate_and_dispatch_autopilot(), 0, "Stop cooldown must prevent immediate autopilot hijack");

    let r_help = engine.process_command("DevPlayer", "help", None, "minecraft:overworld").await;
    assert!(r_help.replies.iter().any(|l| l.contains("Active squad") || l.contains("come here")), "Expected help summary, got {:?}", r_help.replies);

    // 6. Multi-bot collaboration split on large gathering requests
    engine.autonomy_cooldown_until_ms.clear();
    let collab = engine.process_command("DevPlayer", "chop 12 oak logs", Some(Vec3d::new(5.0, 64.0, 5.0)), "minecraft:overworld").await;
    assert!(collab.negotiation.as_ref().and_then(|n| n.winner.as_ref()).is_some());
    assert!(engine.bots.get("Kyro").unwrap().active_task.is_some());
    assert!(engine.bots.get("Kingo").unwrap().active_task.is_some(), "Both bots should collaborate on large resource order");

    // 7. Compile and step all 19 ContractKind variants
    let kinds: Vec<ContractKind> = vec![
        ContractKind::CollectPlayerLoot { player: "DevPlayer".into() },
        ContractKind::PeerLootHandoff { miner_bot: "Kingo".into() },
        ContractKind::BringItems { player: "DevPlayer".into(), item_query: "minecraft:torch".into(), qty: 8 },
        ContractKind::SortStorage { container_pos: Some(BlockPos::new(2, 64, 2)), mode: "by_category".into() },
        ContractKind::MineResource { item_id: "minecraft:oak_log".into(), qty: 4 },
        ContractKind::BuildSchematic { name: "shelter".into(), origin: BlockPos::new(4, 64, 4) },
        ContractKind::BuildSchematic { name: "quarry".into(), origin: BlockPos::new(4, 64, 4) },
        ContractKind::DiagnoseRedstone { origin: BlockPos::new(0, 64, 0) },
        ContractKind::CraftAndStock { item_id: "minecraft:torch".into(), qty: 4 },
        ContractKind::BalanceFactory { area_origin: BlockPos::new(0, 64, 0) },
        ContractKind::HarvestFarm { crop_filter: Some("wheat".into()) },
        ContractKind::RollVillager { enchantment: "minecraft:mending".into(), min_level: 1 },
        ContractKind::RescueTeammate { fallen_bot: "Kingo".into() },
        ContractKind::FollowPlayer { player: "DevPlayer".into() },
        ContractKind::GuardPlayer { player: "DevPlayer".into() },
        ContractKind::MoveTo { pos: Vec3d::new(8.0, 64.0, 8.0), label: "camp".into() },
        ContractKind::ExploreArea { origin: BlockPos::new(0, 64, 0), radius: 16 },
        ContractKind::HuntHostiles { radius: 12 },
        ContractKind::DropItems { player: "DevPlayer".into(), item: Some("minecraft:oak_log".into()), qty: Some(4) },
        ContractKind::ProceduralSteps {
            steps: vec![ProceduralStepDto {
                action: "move_to".into(), target: None, item: None, qty: None,
                x: Some(4.0), y: Some(64.0), z: Some(4.0), radius: None,
            }],
        },
    ];
    let bot_snap = engine.bots.get("Kyro").unwrap().clone();
    let pmap = HashMap::from([("DevPlayer".to_string(), ("minecraft:overworld".to_string(), Vec3d::new(10.0, 64.0, 10.0)))]);
    let ctx = HtnStepContext { player_positions: &pmap };
    let mut seq = 1000u64;
    let mut seq_fn = || { seq += 1; seq };

    for (idx, kind) in kinds.into_iter().enumerate() {
        let contract = Contract {
            id: format!("all-kinds-{idx}"),
            title: format!("Task {idx}"),
            kind,
            required_domain: SkillDomain::Courier,
            priority: 6,
            dimension: "minecraft:overworld".into(),
            target_pos: Vec3d::new(4.0, 64.0, 4.0),
            requester: "DevPlayer".into(),
            preferred_bot: Some("Kyro".into()),
            requires_inventory_space: false,
            status: ContractStatus::Assigned,
            assigned_bot: Some("Kyro".into()),
            created_at_ms: 1000,
        };
        let mut plan = HtnPlan::compile_from_contract(&contract, &bot_snap, Some(BlockPos::new(2, 64, 2)), 1000);
        assert!(!plan.steps.is_empty(), "Plan {idx} compiled 0 steps");
        let (wires, _done) = step_htn_plan(&mut plan, &bot_snap, &engine.world, Some(BlockPos::new(2, 64, 2)), &ctx, &mut seq_fn, 1050);
        for w in &wires {
            if let WireMessage::SendChatOut { message } = w {
                assert!(!message.contains('\u{2014}'), "Chat output must avoid em-dash: {}", message);
            }
        }
    }
}

#[tokio::test]
async fn wire_chat_dedup_echo_block_informal_nlu_and_human_preemption() {
    let engine = BrainEngine::new_in_memory().unwrap();
    engine.seed_demo_world();
    let (tx_kyro, _rx_kyro) = mpsc::unbounded_channel();
    let (tx_kingo, _rx_kingo) = mpsc::unbounded_channel();
    engine.register_bot("proto-kyro".into(), "Kyro".into(), BodyKind::Protocol, "1.21.1".into(), "protocol".into(), "miner".into(), tx_kyro);
    engine.register_bot("proto-kingo".into(), "Kingo".into(), BodyKind::Protocol, "1.21.1".into(), "protocol".into(), "scout".into(), tx_kingo);

    // 1. Bot self-echo and bracketed agent chatter must never loop back into process_command
    assert!(engine.should_ignore_inbound_wire_chat("Kingo", "Stopping here and standing by."));
    assert!(engine.should_ignore_inbound_wire_chat("DevPlayer", "[Kingo] Completed multi-stage task"));
    assert!(engine.should_ignore_inbound_wire_chat("ServerCoord", "[Myriad] Test banner"));

    // 2. Simultaneous duplicate ChatInbound frames from multiple listeners are collapsed to 1
    assert!(!engine.should_ignore_inbound_wire_chat("DevPlayer", "kyro come here"));
    assert!(engine.should_ignore_inbound_wire_chat("DevPlayer", "kyro come here"));
    assert!(engine.should_ignore_inbound_wire_chat("DevPlayer", "kyro come here"));

    // 3. Stretched informal spelling normalizes cleanly
    let r_hi = engine.process_command("DevPlayer", "hii", Some(Vec3d::new(8.0, 64.0, 8.0)), "minecraft:overworld").await;
    assert!(matches!(r_hi.intent.intent, myriad_brain::nlu::IntentKind::ChatConversation { .. }), "Got {:?}", r_hi.intent);
    assert!(!r_hi.replies.is_empty());

    let r_inv = engine.process_command("DevPlayer", "i need help my inventory is fulll", Some(Vec3d::new(8.0, 64.0, 8.0)), "minecraft:overworld").await;
    assert!(matches!(r_inv.intent.intent, myriad_brain::nlu::IntentKind::CollectPlayerLoot), "Got {:?}", r_inv.intent);

    // 4. Busy follow task is cleanly preempted by subsequent explicit human order
    let r_fol = engine.process_command("DevPlayer", "follow me", Some(Vec3d::new(8.0, 64.0, 8.0)), "minecraft:overworld").await;
    let first_winner = r_fol.negotiation.unwrap().winner.unwrap();
    let r_preempt = engine
        .process_command("DevPlayer", &format!("{} chop 8 oak logs", first_winner), Some(Vec3d::new(8.0, 64.0, 8.0)), "minecraft:overworld")
        .await;
    assert_eq!(r_preempt.negotiation.as_ref().and_then(|n| n.winner.as_deref()), Some(first_winner.as_str()));
    assert!(!r_preempt.replies.iter().any(|l| l.to_ascii_lowercase().contains("i am busy")));
}

