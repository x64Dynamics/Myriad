use myriad_nav::{
    plan_path, BlockProfile, BotReservation, ElevatorColumn, GoalBlock, GoalInteractFace,
    NavCapabilities, NavPlanConfig, PortalLink, ProtectedZone, VoxelWorldCache, WaystoneNode,
};
use myriad_wire::{block_traits, BlockFace, BlockPos, MovementKindWire};

fn stone() -> BlockProfile {
    BlockProfile {
        block_id: "minecraft:stone".into(),
        traits: block_traits::SOLID,
        hardness_millis: 1500,
        belt_dir: None,
    }
}

fn lava() -> BlockProfile {
    BlockProfile {
        block_id: "minecraft:lava".into(),
        traits: block_traits::HAZARD_LAVA | block_traits::PASSABLE,
        hardness_millis: 100000,
        belt_dir: None,
    }
}

#[test]
fn astar_routes_around_lava_pit_and_protected_zone() {
    let world = VoxelWorldCache::new();
    world.fill_flat_ground("overworld", -10, 20, 63, -10, 10);

    // Put lava strip blocking x = 4 from z = -2..=2
    for z in -2..=2 {
        world.set_block("overworld", BlockPos::new(4, 63, z), lava());
        world.set_block("overworld", BlockPos::new(4, 64, z), lava());
    }
    // Put a protected monument wall on x = 6, z = 0..=4 (so bot shouldn't mine through it)
    for z in 0..=4 {
        world.set_block("overworld", BlockPos::new(6, 64, z), stone());
        world.set_block("overworld", BlockPos::new(6, 65, z), stone());
    }
    world.add_protected_zone(ProtectedZone {
        name: "PlayerMonument".into(),
        dim: "overworld".into(),
        min: BlockPos::new(6, 63, 0),
        max: BlockPos::new(6, 66, 4),
    });

    let mut caps = NavCapabilities::default();
    caps.allow_place = false; // Force walking around lava rather than bridging over lava

    let goal = GoalBlock::new("overworld", BlockPos::new(9, 64, 0));
    let plan = plan_path(
        &world,
        "overworld",
        BlockPos::new(0, 64, 0),
        &goal,
        &caps,
        &NavPlanConfig::default(),
    );
    assert!(plan.reached_goal);
    for wp in &plan.waypoints {
        assert!(!world.is_hazard("overworld", wp.pos));
        assert!(!world.is_protected("overworld", wp.pos));
    }
}

#[test]
fn astar_uses_modded_elevator_and_waystone_shortcuts() {
    let world = VoxelWorldCache::new();
    world.fill_flat_ground("overworld", 0, 5, 63, 0, 5);
    world.fill_flat_ground("overworld", 0, 5, 119, 0, 5);

    let elev = BlockProfile {
        block_id: "elevatorid:elevator_white".into(),
        traits: block_traits::SOLID | block_traits::ELEVATOR,
        hardness_millis: 800,
        belt_dir: None,
    };
    world.set_block("overworld", BlockPos::new(2, 63, 0), elev.clone());
    world.set_block("overworld", BlockPos::new(2, 119, 0), elev);

    world.register_waystone(WaystoneNode {
        id: "ws_spawn".into(),
        name: "Spawn".into(),
        dim: "overworld".into(),
        pos: BlockPos::new(4, 120, 0),
    });
    world.register_waystone(WaystoneNode {
        id: "ws_quarry".into(),
        name: "Quarry".into(),
        dim: "overworld".into(),
        pos: BlockPos::new(400, 70, 400),
    });
    world.fill_flat_ground("overworld", 398, 403, 69, 398, 403);

    let caps = NavCapabilities::default();
    let goal = GoalBlock::new("overworld", BlockPos::new(401, 70, 400));
    let plan = plan_path(
        &world,
        "overworld",
        BlockPos::new(0, 64, 0),
        &goal,
        &caps,
        &NavPlanConfig::default(),
    );
    assert!(plan.reached_goal);
    assert!(plan
        .steps
        .iter()
        .any(|s| s.kind == MovementKindWire::ElevatorHop));
    assert!(plan
        .steps
        .iter()
        .any(|s| s.kind == MovementKindWire::WaystoneJump));
    let _ = ElevatorColumn {
        dim: "overworld".into(),
        x: 2,
        z: 0,
        y_levels: vec![63, 119],
    };
}

#[test]
fn goal_interact_face_enforces_los_and_directional_side() {
    let world = VoxelWorldCache::new();
    world.fill_flat_ground("overworld", -5, 5, 63, -5, 5);
    let target = BlockPos::new(2, 65, 2);
    // Wall blocks North face completely at (2, 65, 1)
    world.set_block("overworld", BlockPos::new(2, 65, 1), stone());
    world.set_block("overworld", BlockPos::new(2, 66, 1), stone());

    let goal_east = GoalInteractFace {
        dim: "overworld".into(),
        target,
        face: BlockFace::East,
        max_reach: 4.5,
        require_los: true,
    };
    let plan = plan_path(
        &world,
        "overworld",
        BlockPos::new(0, 64, 0),
        &goal_east,
        &NavCapabilities::default(),
        &NavPlanConfig::default(),
    );
    assert!(plan.reached_goal);
    let end = plan.waypoints.last().unwrap().pos;
    assert!(end.x >= target.x, "bot must stand east of target face, ended at {:?}", end);
}

#[test]
fn bot_reservations_and_portal_cross_work() {
    let world = VoxelWorldCache::new();
    world.fill_flat_ground("overworld", 0, 10, 63, -3, 3);
    world.fill_flat_ground("the_nether", 0, 4, 50, 0, 4);

    world.set_reservation(BotReservation {
        bot_id: "Kyro".into(),
        dim: "overworld".into(),
        min: BlockPos::new(3, 63, 0),
        max: BlockPos::new(5, 66, 0),
        expires_at_ms: 99_999,
    });
    world.register_portal(PortalLink {
        src_dim: "overworld".into(),
        src_pos: BlockPos::new(8, 64, 0),
        dst_dim: "the_nether".into(),
        dst_pos: BlockPos::new(1, 51, 1),
    });

    let mut caps = NavCapabilities::default();
    caps.bot_id = "Kingo".into();
    caps.now_ms = 1000;

    let goal = GoalBlock::new("the_nether", BlockPos::new(3, 51, 1));
    let plan = plan_path(
        &world,
        "overworld",
        BlockPos::new(0, 64, 0),
        &goal,
        &caps,
        &NavPlanConfig::default(),
    );
    assert!(plan.reached_goal);
    assert!(plan
        .steps
        .iter()
        .any(|s| s.kind == MovementKindWire::NetherPortalCross));
    // Kingo should prefer walking around Kyro's reservation row z=0 when passing x=4
    assert!(plan
        .waypoints
        .iter()
        .any(|w| w.pos.x == 4 && w.pos.z != 0));
}

#[test]
fn elytra_glide_crosses_wide_chasm_and_beats_ground_detour() {
    let world = VoxelWorldCache::new();
    // Launch pad at x=0..=2, destination pad at x=16..=20, open 12-block void chasm at x=3..=15
    world.fill_flat_ground("overworld", -2, 2, 69, -2, 2);
    world.fill_flat_ground("overworld", 16, 20, 63, -2, 2);

    let mut caps = NavCapabilities::default();
    caps.allow_place = false;
    caps.has_elytra_rockets = true;

    let goal = GoalBlock::new("overworld", BlockPos::new(18, 64, 0));
    let plan = plan_path(
        &world,
        "overworld",
        BlockPos::new(0, 70, 0),
        &goal,
        &caps,
        &NavPlanConfig::default(),
    );
    assert!(plan.reached_goal, "Elytra must reach across 12-block chasm");
    assert!(
        plan.steps
            .iter()
            .any(|s| s.kind == MovementKindWire::ElytraGlide),
        "Expected ElytraGlide steps across chasm, got {:?}",
        plan.steps
    );
}

#[test]
fn learned_trails_and_spatial_penalties_steer_astar() {
    let world = VoxelWorldCache::new();
    world.fill_flat_ground("overworld", 0, 12, 63, -4, 4);

    // Penalize direct centerline at (6, 64, 0) and reward southern player-worn lane at z=2
    world.add_spatial_penalty("overworld", BlockPos::new(6, 64, 0), 1, 80.0, 50_000);
    for x in 1..=11 {
        for _ in 0..8 {
            world.record_learned_trail("overworld", BlockPos::new(x, 64, 2));
        }
    }

    let mut caps = NavCapabilities::default();
    caps.now_ms = 1_000;
    caps.allow_break = false;
    caps.allow_place = false;

    let goal = GoalBlock::new("overworld", BlockPos::new(11, 64, 0));
    let plan = plan_path(
        &world,
        "overworld",
        BlockPos::new(1, 64, 0),
        &goal,
        &caps,
        &NavPlanConfig::default(),
    );
    assert!(plan.reached_goal);
    assert!(
        !plan
            .waypoints
            .iter()
            .any(|w| w.pos == BlockPos::new(6, 64, 0)),
        "Should avoid penalized cell (6,64,0)"
    );
    assert!(
        plan.waypoints.iter().any(|w| w.pos.z == 2),
        "Should route along learned player trail at z=2"
    );
}
