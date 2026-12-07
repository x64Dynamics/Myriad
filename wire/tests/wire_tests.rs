use myriad_wire::codec::{WireReader, WireWriter};
use myriad_wire::fixtures::{canonical_fixture_messages, write_golden_fixtures};
use myriad_wire::{
    block_traits, BlockFace, BlockPos, BlockStateRangeWire, EntityObservation, FaceCapabilityWire,
    HudZoneWire, MotorKind, PaletteEntry, QuestEntryWire, RecipeEntryWire, Vec3d, WireMessage,
};
use std::path::Path;

#[test]
fn varint_handles_negative_and_boundary_values() {
    let values = [0, 1, -1, 127, 128, -64, -2048, i32::MAX, i32::MIN];
    let mut w = WireWriter::new();
    for &v in &values {
        w.write_varint(v);
    }
    let bytes = w.into_bytes();
    let mut r = WireReader::new(&bytes);
    for &expected in &values {
        assert_eq!(r.read_varint().unwrap(), expected);
    }
    assert_eq!(r.remaining(), 0);
}

#[test]
fn all_message_variants_round_trip() {
    let mut all: Vec<WireMessage> = canonical_fixture_messages()
        .into_iter()
        .map(|(_, m)| m)
        .collect();

    all.extend([
        WireMessage::Heartbeat { timestamp_ms: 1733470000000 },
        WireMessage::HeartbeatAck { timestamp_ms: 1733470000000 },
        WireMessage::BotTelemetry {
            bot_id: "kyro".into(),
            dimension: "minecraft:overworld".into(),
            pos: Vec3d::new(-120.25, 11.0, 405.75),
            vel: Vec3d::new(0.0, -0.078, 0.21),
            yaw: -135.5,
            pitch: 14.2,
            health: 20.0,
            food: 19,
            selected_slot: 2,
            active_task: Some("mining_diamonds".into()),
        },
        WireMessage::ChunkSectionDelta {
            dimension: "minecraft:overworld".into(),
            cx: -3,
            cy: 4,
            cz: 8,
            palette: vec![
                PaletteEntry {
                    block_id: "minecraft:air".into(),
                    traits: block_traits::AIR | block_traits::PASSABLE,
                    hardness_millis: 0,
                },
                PaletteEntry {
                    block_id: "minecraft:deepslate_diamond_ore".into(),
                    traits: block_traits::SOLID | block_traits::ORE_FORTUNE,
                    hardness_millis: 4500,
                },
            ],
            indices: vec![0, 1, 0, 1],
        },
        WireMessage::BlockUpdate {
            dimension: "minecraft:the_nether".into(),
            pos: BlockPos::new(12, 32, -88),
            block_id: "minecraft:lava".into(),
            traits: block_traits::HAZARD_LAVA | block_traits::PASSABLE,
            hardness_millis: 100000,
        },
        WireMessage::EntityDeltaBatch {
            dimension: "minecraft:overworld".into(),
            entities: vec![EntityObservation {
                entity_id: 9981,
                kind: "minecraft:item".into(),
                name: "minecraft:raw_iron".into(),
                pos: Vec3d::new(5.5, 64.0, 5.5),
                is_player: false,
                is_item_drop: true,
                hostile: false,
            }],
        },
        WireMessage::RegistryCatalogBatch {
            items: vec![
                ("minecraft:iron_ingot".into(), "material".into()),
                ("gregtech:circuit.electronic".into(), "tech".into()),
            ],
        },
        WireMessage::RecipeBatch {
            recipes: vec![RecipeEntryWire {
                recipe_id: "gt:lv_circuit".into(),
                machine_type: "gt:circuit_assembler".into(),
                inputs: vec![("gt:resistor".into(), 2), ("gt:wire_fine_red_alloy".into(), 2)],
                catalysts: vec!["gt:soldering_iron".into()],
                outputs: vec![("gt:lv_circuit".into(), 1)],
                byproducts: vec![],
                energy_per_tick: 16,
                duration_ticks: 200,
            }],
        },
        WireMessage::CapabilityProbeReport {
            dimension: "minecraft:overworld".into(),
            pos: BlockPos::new(100, 64, 100),
            block_id: "mekanism:enrichment_chamber".into(),
            faces: vec![FaceCapabilityWire {
                face: BlockFace::Up,
                supports_item: true,
                supports_fluid: false,
                supports_energy: true,
                supports_rotation: false,
                port_role: "input".into(),
            }],
        },
        WireMessage::QuestBookBatch {
            quests: vec![QuestEntryWire {
                quest_id: "gtnh:steam_age".into(),
                title: "Steam Macerator".into(),
                prerequisites: vec!["gtnh:coke_oven".into()],
                required_items: vec![("gt:steam_macerator".into(), 1)],
                completed: false,
            }],
        },
        WireMessage::ActionAck {
            action_id: 42,
            success: true,
            reason: None,
        },
        WireMessage::BotDeathEvent {
            bot_id: "kyro".into(),
            dimension: "minecraft:the_nether".into(),
            pos: BlockPos::new(12, 44, -99),
            cause: "lava".into(),
        },
        WireMessage::MotorCommand {
            action_id: 55,
            kind: MotorKind::PlaceBlockState,
            pos: Some(BlockPos::new(4, 65, 9)),
            face: Some(BlockFace::North),
            block_state: Some("minecraft:repeater[delay=3,facing=north]".into()),
            entity_id: None,
            hotbar_slot: Some(1),
            look_yaw: 180.0,
            look_pitch: 22.5,
        },
        WireMessage::SendChatOut {
            message: "Kingo: On my way!".into(),
        },
        WireMessage::HudOverlayUpdate {
            bot_summaries: vec![("Kingo".into(), Vec3d::new(1.0, 64.0, 2.0), "Courier".into())],
            active_path: vec![BlockPos::new(1, 64, 2)],
            zones: vec![HudZoneWire {
                name: "MainBase".into(),
                kind: "protected".into(),
                min: BlockPos::new(-20, 60, -20),
                max: BlockPos::new(20, 90, 20),
            }],
        },
        WireMessage::UniversalCommand {
            action_id: 901,
            action_kind: "gui.click_xy".into(),
            payload_json: "{\"x\":120,\"y\":80,\"button\":0}".into(),
        },
        WireMessage::UniversalState {
            bot_id: "client-1".into(),
            action_id: 901,
            state_kind: "gui".into(),
            payload_json: "{\"open\":true,\"title\":\"Singleplayer\"}".into(),
        },
        WireMessage::VideoFrame {
            bot_id: "client-1".into(),
            width: 480,
            height: 270,
            mime: "image/jpeg".into(),
            timestamp_ms: 1733470001234,
            frame_bytes: vec![0xFF, 0xD8, 0xFF, 0xD9],
        },
        WireMessage::BlockStateMap {
            mc_version: "1.21.1".into(),
            ranges: vec![BlockStateRangeWire {
                start_id: 0,
                end_id: 0,
                block_id: "minecraft:air".into(),
                traits: block_traits::AIR | block_traits::PASSABLE,
                hardness_millis: 0,
            }],
        },
    ]);

    for msg in all {
        let frame = msg.encode_frame().unwrap();
        let decoded = WireMessage::decode_frame(&frame).unwrap();
        assert_eq!(msg, decoded);
    }
}

#[test]
fn generate_and_verify_golden_fixtures() {
    let fixture_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    write_golden_fixtures(&fixture_dir).unwrap();
    for (name, expected) in canonical_fixture_messages() {
        let bytes = std::fs::read(fixture_dir.join(name)).unwrap();
        let decoded = WireMessage::decode_frame(&bytes).unwrap();
        assert_eq!(expected, decoded, "fixture {name} mismatch");
    }
}
