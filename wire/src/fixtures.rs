use crate::messages::WireMessage;
use crate::types::*;
use std::fs;
use std::path::Path;

pub fn canonical_fixture_messages() -> Vec<(&'static str, WireMessage)> {
    vec![
        (
            "hello.bin",
            WireMessage::Hello {
                bot_id: "bot-kingo-1".to_string(),
                bot_name: "Kingo".to_string(),
                body_kind: BodyKind::HeadlessModdedClient,
                mc_version: "1.20.1".to_string(),
                loader: "forge".to_string(),
                role_preset: "all_in_one".to_string(),
                capabilities: vec![
                    "recipes".to_string(),
                    "capabilities".to_string(),
                    "shulkers".to_string(),
                ],
            },
        ),
        (
            "welcome.bin",
            WireMessage::Welcome {
                session_id: "sess-myriad-001".to_string(),
                autonomy_profile: "personal_proactive".to_string(),
                kinematics: KinematicsPolicy::default(),
            },
        ),
        (
            "chat.bin",
            WireMessage::ChatInbound {
                sender: "PlayerOne".to_string(),
                message: "my inventory is full can someone come to me".to_string(),
                is_whisper: false,
                sender_pos: Some(Vec3d::new(-42.5, 64.0, 128.25)),
                dimension: "minecraft:overworld".to_string(),
            },
        ),
        (
            "waypoint_path.bin",
            WireMessage::SetWaypointPath {
                path_id: 77,
                dimension: "minecraft:overworld".to_string(),
                nodes: vec![
                    WaypointNode {
                        pos: BlockPos::new(10, 64, -5),
                        movement_kind: MovementKindWire::Traverse,
                        look_yaw: 90.0,
                        look_pitch: 0.0,
                        target_face: None,
                    },
                    WaypointNode {
                        pos: BlockPos::new(11, 65, -5),
                        movement_kind: MovementKindWire::Ascend,
                        look_yaw: 88.5,
                        look_pitch: -12.0,
                        target_face: Some(BlockFace::East),
                    },
                ],
            },
        ),
        (
            "container_clicks.bin",
            WireMessage::ContainerClickBatch {
                action_id: 901,
                container_id: 3,
                ops: vec![
                    ContainerClickOp {
                        slot: 0,
                        button: 0,
                        click_mode: 1,
                        delay_ms: 95,
                    },
                    ContainerClickOp {
                        slot: 14,
                        button: 1,
                        click_mode: 0,
                        delay_ms: 110,
                    },
                ],
            },
        ),
        (
            "inventory_snapshot.bin",
            WireMessage::InventorySnapshot {
                bot_id: "bot-kingo-1".to_string(),
                container_id: 0,
                container_title: None,
                player_slots: vec![ItemStackWire {
                    slot: 0,
                    item_id: "minecraft:diamond_pickaxe".to_string(),
                    count: 1,
                    max_count: 1,
                    damage: 12,
                    max_damage: 1561,
                    category: "tool".to_string(),
                    enchantments: vec![
                        ("minecraft:efficiency".to_string(), 5),
                        ("minecraft:fortune".to_string(), 3),
                    ],
                    nested_items: vec![],
                }],
                container_slots: vec![],
            },
        ),
    ]
}

pub fn write_golden_fixtures(dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    for (name, msg) in canonical_fixture_messages() {
        let bytes = msg.encode_frame().expect("canonical fixture must encode");
        fs::write(dir.join(name), bytes)?;
    }
    Ok(())
}
