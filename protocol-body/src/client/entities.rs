use myriad_wire::{EntityObservation, Vec3d};
use std::collections::HashMap;

use super::inbound::McInbound;

#[derive(Default)]
pub struct ClientEntityTracker {
    pub player_names: HashMap<[u8; 16], String>,
    pub entities: HashMap<i32, EntityObservation>,
    pub dirty: bool,
}

impl ClientEntityTracker {
    pub fn record_player_name(&mut self, uuid: [u8; 16], name: String) {
        self.player_names.insert(uuid, name.clone());
        let short_tag = format!("player:{}", hex::encode(&uuid[..4]));
        for obs in self.entities.values_mut() {
            if obs.is_player && obs.name == short_tag {
                obs.name = name.clone();
                self.dirty = true;
            }
        }
    }

    pub fn on_spawn(&mut self, evt: McInbound, mc_version: &str) {
        let McInbound::EntitySpawn {
            entity_id,
            uuid,
            kind_id,
            pos,
            override_kind,
            override_name,
            is_item_override,
        } = evt
        else {
            return;
        };
        let (kind, default_name, is_player, is_item_drop, hostile) =
            classify_entity(kind_id, &uuid, &self.player_names, mc_version);
        let obs = EntityObservation {
            entity_id: entity_id.max(0) as u64,
            kind: override_kind.unwrap_or(kind),
            name: override_name.unwrap_or(default_name),
            pos,
            is_player,
            is_item_drop: is_item_drop || is_item_override,
            hostile,
        };
        self.entities.insert(entity_id, obs);
        self.dirty = true;
    }

    pub fn on_move_delta(&mut self, entity_id: i32, dx: f64, dy: f64, dz: f64) {
        if let Some(obs) = self.entities.get_mut(&entity_id) {
            obs.pos.x += dx;
            obs.pos.y += dy;
            obs.pos.z += dz;
            self.dirty = true;
        }
    }

    pub fn on_teleport(&mut self, entity_id: i32, pos: Vec3d) {
        if let Some(obs) = self.entities.get_mut(&entity_id) {
            obs.pos = pos;
            self.dirty = true;
        }
    }

    pub fn on_remove(&mut self, ids: &[i32]) {
        for id in ids {
            if self.entities.remove(id).is_some() {
                self.dirty = true;
            }
        }
    }

    pub fn flush_if_dirty(&mut self, dim: &str) -> Option<myriad_wire::WireMessage> {
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        Some(myriad_wire::WireMessage::EntityDeltaBatch {
            dimension: dim.to_string(),
            entities: self.entities.values().cloned().collect(),
        })
    }
}

fn uuid_hex(u: &[u8; 16]) -> String {
    hex::encode(&u[..4])
}

fn classify_entity(
    kind_id: i32,
    uuid: &[u8; 16],
    player_names: &HashMap<[u8; 16], String>,
    mc_version: &str,
) -> (String, String, bool, bool, bool) {
    if !mc_version.starts_with("1.21") {
        let is_player = kind_id == -100;
        let is_item = kind_id == 2;
        let hostile = matches!(kind_id, 50 | 51 | 52 | 54 | 55 | 58 | 66);
        let name = if is_player {
            player_names
                .get(uuid)
                .cloned()
                .unwrap_or_else(|| format!("player:{}", uuid_hex(uuid)))
        } else {
            format!("entity:{kind_id}")
        };
        let kind = if is_item {
            "minecraft:item".into()
        } else if is_player {
            "minecraft:player".into()
        } else {
            format!("entity:{kind_id}")
        };
        return (kind, name, is_player, is_item, hostile);
    }

    match kind_id {
        128 => (
            "minecraft:player".into(),
            player_names
                .get(uuid)
                .cloned()
                .unwrap_or_else(|| format!("player:{}", uuid_hex(uuid))),
            true,
            false,
            false,
        ),
        58 => ("minecraft:item".into(), "minecraft:item".into(), false, true, false),
        16 => ("minecraft:cave_spider".into(), "Cave Spider".into(), false, false, true),
        23 => ("minecraft:creeper".into(), "Creeper".into(), false, false, true),
        27 => ("minecraft:drowned".into(), "Drowned".into(), false, false, true),
        33 => ("minecraft:enderman".into(), "Enderman".into(), false, false, true),
        76 => ("minecraft:phantom".into(), "Phantom".into(), false, false, true),
        80 => ("minecraft:pillager".into(), "Pillager".into(), false, false, true),
        91 => ("minecraft:skeleton".into(), "Skeleton".into(), false, false, true),
        93 => ("minecraft:slime".into(), "Slime".into(), false, false, true),
        100 => ("minecraft:spider".into(), "Spider".into(), false, false, true),
        118 => ("minecraft:witch".into(), "Witch".into(), false, false, true),
        124 => ("minecraft:zombie".into(), "Zombie".into(), false, false, true),
        113 => ("minecraft:villager".into(), "Villager".into(), false, false, false),
        19 | 22 | 77 | 87 => ("minecraft:animal".into(), "Passive Mob".into(), false, false, false),
        other => (
            format!("minecraft:entity_{other}"),
            format!("entity_{other}"),
            false,
            false,
            false,
        ),
    }
}
