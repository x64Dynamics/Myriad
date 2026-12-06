use myriad_protocol_body::{
    decode_mc_packet, decode_nbt, encode_nbt, frame_mc_packet, pack_block_pos, step_physics_tick,
    unpack_block_pos, LocalBlockGrid, MoveInput, NbtTag, PacketContainerDriver, PhysicsBodyState,
    PositionEncoding, ProtocolBotClient, ProtocolBotConfig, ProtocolSchema, SmoothLookController,
    MockMinecraftServer,
};
use myriad_wire::codec::{read_async_frame, write_async_frame};
use myriad_wire::{
    BlockPos, ContainerClickOp, KinematicsPolicy, MovementKindWire, Vec3d, WaypointNode,
    WireMessage,
};
use std::collections::BTreeMap;
use tokio::net::TcpListener;
use tokio::sync::watch;

#[test]
fn all_version_schemas_load_and_pack_positions() {
    for ver in ["1.7.10", "1.12.2", "1.16.5", "1.20.1", "1.21.1"] {
        let s = ProtocolSchema::for_version(ver);
        assert!(s.protocol_version > 0);
        let p = BlockPos::new(-120, -45, 512);
        let enc = s.pos_encoding();
        let packed = pack_block_pos(p, enc);
        let unpacked = unpack_block_pos(packed, enc);
        assert_eq!(p, unpacked, "position roundtrip failed for {ver}");
    }
    let s121 = ProtocolSchema::for_version("1.21.1");
    assert!(s121.has_configuration_state);
    assert_eq!(s121.pos_encoding(), PositionEncoding::ModernXZY);
}

#[test]
fn zlib_packet_framing_and_nbt_round_trip() {
    let payload = vec![0x42; 512];
    let framed = frame_mc_packet(0x27, &payload, Some(256)).unwrap();
    // Skip frame length VarInt
    let mut off = 0usize;
    let _ = myriad_protocol_body::codec::read_mc_varint(&framed, &mut off).unwrap();
    let (pid, body) = decode_mc_packet(&framed[off..], Some(256)).unwrap();
    assert_eq!(pid, 0x27);
    assert_eq!(body, payload);

    let mut root = BTreeMap::new();
    root.insert("Width".to_string(), NbtTag::Short(5));
    root.insert("Name".to_string(), NbtTag::String("Sorter".into()));
    root.insert("Data".to_string(), NbtTag::ByteArray(vec![1, 2, 3]));
    let nbt_bytes = encode_nbt("Schematic", &NbtTag::Compound(root.clone()));
    let (name, parsed) = decode_nbt(&nbt_bytes).unwrap();
    assert_eq!(name, "Schematic");
    assert_eq!(parsed, NbtTag::Compound(root));
}

#[test]
fn physics_and_smooth_kinematics_obey_human_bounds() {
    let mut grid = LocalBlockGrid::default();
    grid.fill_ground(-10, 10, 63, -10, 10);
    let mut phys = PhysicsBodyState {
        pos: Vec3d::new(0.5, 67.0, 0.5),
        on_ground: false,
        ..Default::default()
    };
    for _ in 0..40 {
        step_physics_tick(&mut phys, &MoveInput::default(), &grid);
    }
    assert!(phys.on_ground);
    assert!((phys.pos.y - 64.0).abs() < 0.01);

    let policy = KinematicsPolicy::default();
    let mut look = SmoothLookController::new(policy.clone(), 0.0, 0.0);
    let prev = look.yaw;
    let (next_yaw, _) = look.step_toward(170.0, 0.0);
    assert!(
        (next_yaw - prev).abs() <= policy.max_yaw_deg_per_tick + 0.001,
        "look exceeded human yaw limit"
    );

    let mut drv = PacketContainerDriver::default();
    drv.enqueue_batch(
        1,
        vec![
            ContainerClickOp { slot: 0, button: 0, click_mode: 1, delay_ms: 90 },
            ContainerClickOp { slot: 1, button: 0, click_mode: 1, delay_ms: 90 },
        ],
        1000,
        &policy,
    );
    assert!(drv.pop_ready(1020).is_none(), "must honor min click pacing");
    assert!(drv.pop_ready(1090).is_some());
    assert!(drv.pop_ready(1100).is_none());
    assert!(drv.pop_ready(1190).is_some());
}

#[tokio::test]
async fn protocol_bot_connects_to_mock_mc_and_brain_and_moves_to_waypoint() {
    let mc = MockMinecraftServer::start("1.21.1").await.unwrap();
    let brain_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let brain_addr = brain_listener.local_addr().unwrap();

    let (got_moved_tx, mut got_moved_rx) = watch::channel(false);
    tokio::spawn(async move {
        let (mut sock, _) = brain_listener.accept().await.unwrap();
        let (op, pay) = read_async_frame(&mut sock).await.unwrap();
        assert!(matches!(WireMessage::decode_payload(op, &pay).unwrap(), WireMessage::Hello { .. }));

        let welcome = WireMessage::Welcome {
            session_id: "test-sess".into(),
            autonomy_profile: "third_party_legit".into(),
            kinematics: KinematicsPolicy::default(),
        };
        write_async_frame(&mut sock, welcome.opcode(), &welcome.encode_payload())
            .await
            .unwrap();

        let path = WireMessage::SetWaypointPath {
            path_id: 1,
            dimension: "minecraft:overworld".into(),
            nodes: vec![
                WaypointNode {
                    pos: BlockPos::new(6, 64, 4),
                    movement_kind: MovementKindWire::Traverse,
                    look_yaw: -90.0,
                    look_pitch: 0.0,
                    target_face: None,
                },
                WaypointNode {
                    pos: BlockPos::new(8, 64, 4),
                    movement_kind: MovementKindWire::Traverse,
                    look_yaw: -90.0,
                    look_pitch: 0.0,
                    target_face: None,
                },
            ],
        };
        write_async_frame(&mut sock, path.opcode(), &path.encode_payload())
            .await
            .unwrap();

        while let Ok((op, pay)) = read_async_frame(&mut sock).await {
            if let Ok(WireMessage::BotTelemetry { pos, .. }) = WireMessage::decode_payload(op, &pay) {
                if pos.x > 6.5 {
                    let _ = got_moved_tx.send(true);
                    break;
                }
            }
        }
    });

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let client = ProtocolBotClient::new(ProtocolBotConfig {
        bot_id: "kingo-test".into(),
        bot_name: "Kingo".into(),
        mc_addr: mc.addr.to_string(),
        mc_version: "1.21.1".into(),
        brain_addr: brain_addr.to_string(),
        role_preset: "all_in_one".into(),
        access_token: None,
    });
    let bot_task = tokio::spawn(async move { client.run_until_shutdown(shutdown_rx).await });

    tokio::time::timeout(std::time::Duration::from_secs(6), async {
        while !*got_moved_rx.borrow() {
            got_moved_rx.changed().await.unwrap();
        }
    })
    .await
    .expect("bot should walk toward waypoint within timeout");

    let _ = shutdown_tx.send(true);
    let _ = bot_task.await;
}

#[test]
fn lan_announcement_parses_standard_minecraft_format() {
    let raw = myriad_protocol_body::format_lan_announcement("Kyro - Survival World", 41923);
    assert_eq!(raw, "[MOTD]Kyro - Survival World[/MOTD][AD]41923[/AD]");
    let parsed = myriad_protocol_body::parse_lan_announcement(&raw, "192.168.1.44", 12345).unwrap();
    assert_eq!(parsed.motd, "Kyro - Survival World");
    assert_eq!(parsed.port, 41923);
    assert_eq!(parsed.address, "192.168.1.44:41923");
}
