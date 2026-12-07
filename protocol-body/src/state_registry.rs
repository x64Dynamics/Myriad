use myriad_wire::{block_traits, BlockStateRangeWire};
use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::OnceLock;

const TSV_1211_BLOCKS: &str = include_str!("../schemas/1.21.1_blocks.tsv");
const TSV_1211_ITEMS: &str = include_str!("../schemas/1.21.1_items.tsv");

#[derive(Debug, Clone)]
struct BlockStateRangeEntry {
    start_id: i32,
    end_id: i32,
    block_id: String,
    traits: u32,
    hardness_millis: u32,
}

#[derive(Debug)]
struct RegistryTables {
    ranges_1211: Vec<BlockStateRangeEntry>,
    custom_ranges: HashMap<String, Vec<BlockStateRangeEntry>>,
    items_1211: HashMap<i32, String>,
    item_ids_1211: HashMap<String, i32>,
}

static STATE_REGISTRY: OnceLock<RwLock<RegistryTables>> = OnceLock::new();

fn registry_lock() -> &'static RwLock<RegistryTables> {
    STATE_REGISTRY.get_or_init(|| RwLock::new(load_embedded_tables()))
}

fn clamp_hardness(raw_hardness: i32) -> (u32, u32) {
    if raw_hardness < 0 {
        (block_traits::UNBREAKABLE, u32::MAX)
    } else {
        (0, raw_hardness as u32)
    }
}

pub fn infer_traits_from_block_id(block_id: &str, base_traits: u32) -> u32 {
    let mut traits = base_traits;
    let short = block_id.rsplit(':').next().unwrap_or(block_id);
    if short == "air" || short == "void_air" || short == "cave_air" {
        return block_traits::AIR | block_traits::PASSABLE;
    }
    if short.ends_with("_log")
        || short.ends_with("_wood")
        || short.ends_with("_stem")
        || short.ends_with("_hyphae")
    {
        traits |= block_traits::LOG | block_traits::SOLID;
    }
    if short.ends_with("_ore") || short == "ancient_debris" {
        traits |= block_traits::ORE_FORTUNE | block_traits::SOLID;
    }
    if short.contains("chest")
        || short.contains("barrel")
        || short.contains("shulker_box")
        || short.ends_with("hopper")
        || short.contains("drawer")
    {
        traits |= block_traits::CONTAINER | block_traits::SOLID;
    }
    if short.contains("furnace")
        || short == "smoker"
        || short == "crafting_table"
        || short == "anvil"
        || short == "brewing_stand"
        || short == "enchanting_table"
    {
        traits |= block_traits::MACHINE | block_traits::SOLID;
    }
    if short.contains("wheat")
        || short.contains("carrots")
        || short.contains("potatoes")
        || short.contains("beetroots")
    {
        traits |= block_traits::CROP | block_traits::PASSABLE;
    }
    if short == "redstone_wire" || short == "repeater" || short == "comparator" {
        traits |= block_traits::REDSTONE_WIRE | block_traits::PASSABLE;
    }
    if short == "ladder" || short == "vine" || short == "scaffolding" {
        traits |= block_traits::CLIMBABLE;
    }
    if short == "water" {
        traits |= block_traits::LIQUID_WATER | block_traits::PASSABLE;
    } else if short == "lava" {
        traits |= block_traits::HAZARD_LAVA | block_traits::PASSABLE;
    } else if short == "fire" || short == "soul_fire" || short == "magma_block" {
        traits |= block_traits::HAZARD_FIRE;
    }
    traits
}

fn load_embedded_tables() -> RegistryTables {
    let mut ranges_1211 = Vec::with_capacity(1400);
    for line in TSV_1211_BLOCKS.lines() {
        let mut cols = line.split('\t');
        let Some(start_str) = cols.next() else { continue };
        let Some(end_str) = cols.next() else { continue };
        let Some(block_id) = cols.next() else { continue };
        let Some(traits_str) = cols.next() else { continue };
        let Some(hard_str) = cols.next() else { continue };
        if let (Ok(start_id), Ok(end_id), Ok(raw_traits), Ok(raw_hard)) = (
            start_str.parse::<i32>(),
            end_str.parse::<i32>(),
            traits_str.parse::<u32>(),
            hard_str.parse::<i32>(),
        ) {
            let (extra_unbreak, hardness_millis) = clamp_hardness(raw_hard);
            let traits = infer_traits_from_block_id(block_id, raw_traits | extra_unbreak);
            ranges_1211.push(BlockStateRangeEntry {
                start_id,
                end_id,
                block_id: block_id.to_string(),
                traits,
                hardness_millis,
            });
        }
    }
    ranges_1211.sort_by_key(|entry| entry.start_id);

    let mut items_1211 = HashMap::with_capacity(1400);
    let mut item_ids_1211 = HashMap::with_capacity(1400);
    for line in TSV_1211_ITEMS.lines() {
        let mut cols = line.split('\t');
        let Some(id_str) = cols.next() else { continue };
        let Some(item_id) = cols.next() else { continue };
        if let Ok(num_id) = id_str.parse::<i32>() {
            items_1211.insert(num_id, item_id.to_string());
            item_ids_1211.insert(item_id.to_string(), num_id);
        }
    }

    RegistryTables {
        ranges_1211,
        custom_ranges: HashMap::new(),
        items_1211,
        item_ids_1211,
    }
}

fn find_in_ranges(ranges: &[BlockStateRangeEntry], state_id: i32) -> Option<(String, u32, u32)> {
    let idx = ranges.partition_point(|entry| entry.start_id <= state_id);
    if idx == 0 {
        return None;
    }
    let candidate = &ranges[idx - 1];
    if state_id >= candidate.start_id && state_id <= candidate.end_id {
        Some((
            candidate.block_id.clone(),
            candidate.traits,
            candidate.hardness_millis,
        ))
    } else {
        None
    }
}

pub fn apply_block_state_map(mc_version: &str, wire_ranges: &[BlockStateRangeWire]) {
    if wire_ranges.is_empty() {
        return;
    }
    let mut converted: Vec<BlockStateRangeEntry> = wire_ranges
        .iter()
        .map(|wire| {
            let (extra_unbreak, hardness_millis) = clamp_hardness(wire.hardness_millis);
            BlockStateRangeEntry {
                start_id: wire.start_id,
                end_id: wire.end_id,
                block_id: wire.block_id.clone(),
                traits: infer_traits_from_block_id(&wire.block_id, wire.traits | extra_unbreak),
                hardness_millis,
            }
        })
        .collect();
    converted.sort_by_key(|entry| entry.start_id);

    let mut guard = registry_lock().write();
    if mc_version.starts_with("1.21") {
        guard.ranges_1211 = converted;
    } else {
        guard
            .custom_ranges
            .insert(mc_version.to_string(), converted);
    }
}

pub fn lookup_block_1211(state_id: i32) -> (String, u32, u32) {
    if state_id <= 0 {
        return (
            "minecraft:air".to_string(),
            block_traits::AIR | block_traits::PASSABLE,
            0,
        );
    }
    let guard = registry_lock().read();
    if let Some(found) = find_in_ranges(&guard.ranges_1211, state_id) {
        return found;
    }
    (
        format!("minecraft:state_{state_id}"),
        block_traits::SOLID,
        1500,
    )
}

pub fn lookup_block_versioned(mc_version: &str, state_id: i32) -> (String, u32, u32) {
    if mc_version.starts_with("1.7") {
        return crate::legacy_1710::lookup_block_1710_owned(state_id >> 4, (state_id & 0xF) as u8);
    }
    {
        let guard = registry_lock().read();
        if let Some(custom) = guard.custom_ranges.get(mc_version) {
            if let Some(found) = find_in_ranges(custom, state_id) {
                return found;
            }
        }
    }
    lookup_block_1211(state_id)
}

pub fn lookup_item_1211(item_id: i32) -> String {
    let guard = registry_lock().read();
    guard
        .items_1211
        .get(&item_id)
        .cloned()
        .unwrap_or_else(|| format!("minecraft:item_{item_id}"))
}

pub fn item_id_by_name_1211(name: &str) -> Option<i32> {
    let guard = registry_lock().read();
    guard.item_ids_1211.get(name).copied()
}
