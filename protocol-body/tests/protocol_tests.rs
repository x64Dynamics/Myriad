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

#[test]
fn mojang_sha1_signed_hexdigest_vectors_and_aes_cfb8_framing() {
    use myriad_protocol_body::{
        auth::Sha1State, AesCfb8Cipher, format_mc_sha1_digest, encrypt_rsa_pkcs1_v15,
        parse_spki_rsa_public_key,
    };

    let sha_of = |s: &str| {
        let mut st = Sha1State::new();
        st.update(s.as_bytes());
        format_mc_sha1_digest(st.finalize())
    };
    assert_eq!(sha_of("Notch"), "4ed1f46bbe04bc756bcb17c0c7ce3e4632f06a48");
    assert_eq!(sha_of("jeb_"), "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1");
    assert_eq!(sha_of("simon"), "88e16a1019277b15d58faf0541e11910eb756f6");

    // Verify AES-128-CFB8 stateful roundtrip
    let secret = [7u8; 16];
    let mut enc = AesCfb8Cipher::new(&secret).unwrap();
    let mut dec = AesCfb8Cipher::new(&secret).unwrap();
    let mut wire = frame_mc_packet(0x26, &42i64.to_be_bytes(), None).unwrap();
    let plain = wire.clone();
    enc.encrypt_in_place(&mut wire);
    assert_ne!(wire, plain);
    dec.decrypt_in_place(&mut wire);
    assert_eq!(wire, plain);

    // Minimal valid SPKI wrapping RSA 256-bit key
    let mut mod_bytes = vec![0xD5u8; 32];
    mod_bytes[31] |= 1;
    let exp_bytes = vec![0x01, 0x00, 0x01];
    let mut rsa_seq = vec![0x30, (2 + mod_bytes.len() + 2 + exp_bytes.len()) as u8];
    rsa_seq.push(0x02);
    rsa_seq.push(mod_bytes.len() as u8);
    rsa_seq.extend_from_slice(&mod_bytes);
    rsa_seq.push(0x02);
    rsa_seq.push(exp_bytes.len() as u8);
    rsa_seq.extend_from_slice(&exp_bytes);
    let mut bit_str = vec![0x03, (rsa_seq.len() + 1) as u8, 0x00];
    bit_str.extend_from_slice(&rsa_seq);
    let alg = vec![0x30, 0x02, 0x05, 0x00];
    let mut spki = vec![0x30, (alg.len() + bit_str.len()) as u8];
    spki.extend_from_slice(&alg);
    spki.extend_from_slice(&bit_str);

    let (parsed_n, parsed_e) = parse_spki_rsa_public_key(&spki).unwrap();
    assert_eq!(parsed_n, mod_bytes);
    assert_eq!(parsed_e, exp_bytes);
    let ct = encrypt_rsa_pkcs1_v15(&parsed_n, &parsed_e, &secret, b"seed").unwrap();
    assert_eq!(ct.len(), 32);
}

#[test]
fn decodes_1211_chunk_packet_paletted_containers() {
    use myriad_protocol_body::codec::write_mc_varint;
    use myriad_protocol_body::decode_1211_chunk_packet;
    use myriad_wire::block_traits::{AIR, SOLID};

    // Build chunk (0, 0) with nameless empty NBT compound heightmaps (0x0A 0x00)
    // Section 0 (cy = 0): non_empty = 256; blocks bpe = 0 SingleValue(state=1 stone), longs=0; biomes bpe = 0 SingleValue(1), longs=0
    let mut sec = Vec::new();
    sec.extend_from_slice(&256u16.to_be_bytes());
    sec.push(0); // block bpe = 0 (single value stone = 1)
    write_mc_varint(&mut sec, 1);
    write_mc_varint(&mut sec, 0); // ZeroBitStorage longs len = 0
    sec.push(0); // biome bpe = 0
    write_mc_varint(&mut sec, 1);
    write_mc_varint(&mut sec, 0);

    // Section 1 (cy = 1): indirect bpe = 4, palette = [0 (air), 9 (stone)], first layer (y=0, idx 0..256) = stone (pal idx 1)
    sec.extend_from_slice(&256u16.to_be_bytes());
    sec.push(4);
    write_mc_varint(&mut sec, 2);
    write_mc_varint(&mut sec, 0);
    write_mc_varint(&mut sec, 9);
    let mut longs = vec![0u64; 256]; // 4096 / 16 entries per u64 = 256 u64s
    for idx in 0..256usize {
        let li = idx / 16;
        let si = idx % 16;
        longs[li] |= 1u64 << (si * 4);
    }
    write_mc_varint(&mut sec, longs.len() as i32);
    for w in longs {
        sec.extend_from_slice(&w.to_be_bytes());
    }
    sec.push(0);
    write_mc_varint(&mut sec, 1);
    write_mc_varint(&mut sec, 0);

    let mut body = Vec::new();
    body.extend_from_slice(&0i32.to_be_bytes());
    body.extend_from_slice(&0i32.to_be_bytes());
    body.extend_from_slice(&[0x0A, 0x00]); // nameless NBT Compound end
    write_mc_varint(&mut body, sec.len() as i32);
    body.extend_from_slice(&sec);

    let (cx, cz, updates, deltas) =
        decode_1211_chunk_packet("minecraft:overworld", &body, 0, 2).unwrap();
    assert_eq!((cx, cz), (0, 0));
    assert_eq!(deltas.len(), 2);
    assert!(updates.iter().any(|(p, t)| *p == BlockPos::new(0, 16, 0) && (*t & SOLID) != 0));
    assert!(updates.iter().any(|(p, t)| *p == BlockPos::new(0, 17, 0) && (*t & AIR) != 0));
}

#[test]
fn state_registry_resolves_1211_blocks_items_and_dynamic_overrides() {
    use myriad_protocol_body::state_registry::{
        apply_block_state_map, item_id_by_name_1211, lookup_block_1211, lookup_block_versioned,
        lookup_item_1211,
    };
    use myriad_wire::{block_traits, BlockStateRangeWire};

    let (air_id, air_t, _) = lookup_block_1211(0);
    assert_eq!(air_id, "minecraft:air");
    assert!((air_t & block_traits::AIR) != 0);

    let (stone_id, stone_t, stone_h) = lookup_block_1211(1);
    assert_eq!(stone_id, "minecraft:stone");
    assert!((stone_t & block_traits::SOLID) != 0);
    assert_eq!(stone_h, 1500);

    let log_id = lookup_block_1211(130);
    assert_eq!(log_id.0, "minecraft:oak_log");
    assert!((log_id.1 & block_traits::LOG) != 0);

    let pick_num = item_id_by_name_1211("minecraft:wooden_pickaxe").expect("wooden_pickaxe in TSV");
    assert_eq!(lookup_item_1211(pick_num), "minecraft:wooden_pickaxe");

    apply_block_state_map(
        "1.20.1-modded",
        &[BlockStateRangeWire {
            start_id: 29000,
            end_id: 29005,
            block_id: "gtceu:bronze_brick_casing".into(),
            traits: block_traits::SOLID | block_traits::MACHINE,
            hardness_millis: 4000,
        }],
    );
    let custom = lookup_block_versioned("1.20.1-modded", 29002);
    assert_eq!(custom.0, "gtceu:bronze_brick_casing");
    assert!((custom.1 & block_traits::MACHINE) != 0);
}

#[tokio::test]
async fn legacy_1710_chunk_bulk_fml_hs_and_client_connect_work() {
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    use myriad_protocol_body::legacy_1710::{decode_1710_map_chunk_bulk, handle_fml_hs_packet};
    use myriad_wire::block_traits::{ORE_FORTUNE, SOLID};
    use std::io::Write;

    let replies = handle_fml_hs_packet(&[0, 2]);
    assert_eq!(replies.len(), 3);
    assert_eq!(replies[0].0, "REGISTER");
    assert_eq!(replies[1], ("FML|HS".into(), vec![1, 2]));
    assert_eq!(handle_fml_hs_packet(&[2, 0]), vec![("FML|HS".into(), vec![255, 2])]);
    assert_eq!(handle_fml_hs_packet(&[3, 0]), vec![("FML|HS".into(), vec![255, 3])]);

    // Build 1 chunk column with primary_mask = 1 (section 0), sky_light=true, ground_up=true:
    // 4096 blocks + 2048 meta + 2048 blocklight + 2048 skylight + 256 biome = 10496 bytes
    let mut raw = vec![0u8; 4096 + 2048 + 2048 + 2048 + 256];
    raw[0] = 56; // minecraft:diamond_ore at (0, 0, 0)
    raw[1] = 17; // minecraft:log at (1, 0, 0)
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
    enc.write_all(&raw).unwrap();
    let compressed = enc.finish().unwrap();

    let mut pkt = Vec::new();
    pkt.extend_from_slice(&1i16.to_be_bytes());
    pkt.extend_from_slice(&(compressed.len() as i32).to_be_bytes());
    pkt.push(1);
    pkt.extend_from_slice(&compressed);
    pkt.extend_from_slice(&0i32.to_be_bytes());
    pkt.extend_from_slice(&0i32.to_be_bytes());
    pkt.extend_from_slice(&1u16.to_be_bytes());
    pkt.extend_from_slice(&0u16.to_be_bytes());

    let (updates, deltas) = decode_1710_map_chunk_bulk("minecraft:overworld", &pkt).unwrap();
    assert_eq!(deltas.len(), 1);
    assert!(updates
        .iter()
        .any(|(p, t)| *p == BlockPos::new(0, 0, 0) && (*t & ORE_FORTUNE) != 0 && (*t & SOLID) != 0));

    // Verify 1.7.10 ProtocolBotClient handshakes cleanly over MockMinecraftServer("1.7.10")
    let mc = MockMinecraftServer::start("1.7.10").await.unwrap();
    let brain_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let brain_addr = brain_listener.local_addr().unwrap();
    let (joined_tx, mut joined_rx) = watch::channel(false);

    tokio::spawn(async move {
        let (mut sock, _) = brain_listener.accept().await.unwrap();
        let (op, pay) = read_async_frame(&mut sock).await.unwrap();
        assert!(matches!(
            WireMessage::decode_payload(op, &pay).unwrap(),
            WireMessage::Hello { mc_version, .. } if mc_version == "1.7.10"
        ));
        let welcome = WireMessage::Welcome {
            session_id: "test-1710".into(),
            autonomy_profile: "third_party_legit".into(),
            kinematics: KinematicsPolicy::default(),
        };
        write_async_frame(&mut sock, welcome.opcode(), &welcome.encode_payload())
            .await
            .unwrap();
        while let Ok((op, pay)) = read_async_frame(&mut sock).await {
            if let Ok(WireMessage::InventorySnapshot { player_slots, .. }) =
                WireMessage::decode_payload(op, &pay)
            {
                assert!(
                    player_slots.is_empty(),
                    "1.7.10 client must join with honest empty inventory"
                );
                let _ = joined_tx.send(true);
                break;
            }
        }
    });

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let client = ProtocolBotClient::new(ProtocolBotConfig {
        bot_id: "kyro-1710".into(),
        bot_name: "Kyro".into(),
        mc_addr: mc.addr.to_string(),
        mc_version: "1.7.10".into(),
        brain_addr: brain_addr.to_string(),
        role_preset: "all_in_one".into(),
        access_token: None,
    });
    let h = tokio::spawn(async move { client.run_until_shutdown(shutdown_rx).await });
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !*joined_rx.borrow() {
            joined_rx.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    let _ = shutdown_tx.send(true);
    let _ = h.await;
}

#[test]
fn container_set_content_1211_decodes_real_items_without_fake_seed() {
    use myriad_protocol_body::client::inventory::{decode_1211_container_content, decode_1211_container_slot};
    use myriad_protocol_body::codec::write_mc_varint;
    use myriad_protocol_body::state_registry::item_id_by_name_1211;

    let oak_log_id = item_id_by_name_1211("minecraft:oak_log").unwrap();
    let mut body = Vec::new();
    body.push(0); // containerId = 0
    write_mc_varint(&mut body, 3); // stateId
    write_mc_varint(&mut body, 46); // 46 slots in player container
    for slot_idx in 0..46 {
        if slot_idx == 36 {
            write_mc_varint(&mut body, 4); // count = 4
            write_mc_varint(&mut body, oak_log_id);
            write_mc_varint(&mut body, 0); // added components = 0
            write_mc_varint(&mut body, 0); // removed components = 0
        } else {
            write_mc_varint(&mut body, 0); // empty
        }
    }
    write_mc_varint(&mut body, 0); // carried empty

    let (cid, sid, items) = decode_1211_container_content(&body).unwrap();
    assert_eq!((cid, sid), (0, 3));
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].slot, 0);
    assert_eq!(items[0].item_id, "minecraft:oak_log");
    assert_eq!(items[0].count, 4);

    // Verify SetSlot update into chest slot 2
    let mut slot_pkt = Vec::new();
    slot_pkt.push(5); // chest container 5
    write_mc_varint(&mut slot_pkt, 7);
    slot_pkt.extend_from_slice(&2i16.to_be_bytes());
    write_mc_varint(&mut slot_pkt, 1);
    write_mc_varint(&mut slot_pkt, oak_log_id);
    write_mc_varint(&mut slot_pkt, 0);
    write_mc_varint(&mut slot_pkt, 0);
    let (scid, ssid, sslot, sitem) = decode_1211_container_slot(&slot_pkt).unwrap();
    assert_eq!((scid, ssid, sslot), (5, 7, 2));
    assert_eq!(sitem.unwrap().item_id, "minecraft:oak_log");
}

#[test]
fn physics_climbs_multi_step_staircase_and_computes_survival_dig_ticks() {
    use myriad_protocol_body::client::actions::compute_survival_dig_ticks;
    use myriad_protocol_body::client::step_waypoint_steering;
    use myriad_protocol_body::SmoothLookController;
    use myriad_wire::{block_traits, WaypointNode};
    use std::collections::VecDeque;

    let mut grid = LocalBlockGrid::default();
    grid.fill_ground(-4, 16, 63, -4, 4);
    // Ascending 3-block terrain steps: x=3..4 at y=64, x=5..6 at y=65, x=7..10 at y=66
    for y in [64] {
        for x in 3..=10 { grid.set_solid(BlockPos::new(x, y, 0)); }
    }
    for x in 5..=10 { grid.set_solid(BlockPos::new(x, 65, 0)); }
    for x in 7..=10 { grid.set_solid(BlockPos::new(x, 66, 0)); }

    let mut phys = PhysicsBodyState {
        pos: Vec3d::new(1.5, 64.0, 0.5),
        on_ground: true,
        ..Default::default()
    };
    let mut look = SmoothLookController::new(KinematicsPolicy::default(), -90.0, 0.0);
    let mut wps = VecDeque::from([
        WaypointNode { pos: BlockPos::new(3, 65, 0), movement_kind: MovementKindWire::Ascend, look_yaw: -90.0, look_pitch: 0.0, target_face: None },
        WaypointNode { pos: BlockPos::new(5, 66, 0), movement_kind: MovementKindWire::Ascend, look_yaw: -90.0, look_pitch: 0.0, target_face: None },
        WaypointNode { pos: BlockPos::new(8, 67, 0), movement_kind: MovementKindWire::Ascend, look_yaw: -90.0, look_pitch: 0.0, target_face: None },
    ]);

    for _ in 0..80 {
        let inp = step_waypoint_steering(&mut wps, &mut phys, &mut look);
        step_physics_tick(&mut phys, &inp, &grid);
        if wps.is_empty() {
            break;
        }
    }
    assert!(
        phys.pos.x >= 7.0 && phys.pos.y >= 66.9,
        "Bot must physically climb 3-block hill, ended at {:?}",
        phys.pos
    );

    let drv = PacketContainerDriver::default();
    let log_ticks = compute_survival_dig_ticks(&drv, None, block_traits::LOG | block_traits::SOLID, Some(2000));
    assert!(log_ticks >= 60, "Bare-hand oak_log break duration must be >= 60 ticks, got {log_ticks}");
}


