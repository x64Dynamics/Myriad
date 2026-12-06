use myriad_wire::{block_traits, ContainerClickOp, ItemStackWire, KinematicsPolicy};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortMode {
    ByCategory,
    ByMod,
    Alphabetical,
    ByCount,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChestSortPlan {
    pub merged_and_sorted: Vec<ItemStackWire>,
    pub ops: Vec<ContainerClickOp>,
    pub suggested_sign_label: String,
    pub total_stacks_before: usize,
    pub total_stacks_after: usize,
}

pub fn infer_category(item_id: &str) -> String {
    if item_id.contains("pickaxe") || item_id.contains("sword") || item_id.contains("axe") || item_id.contains("wrench") {
        "tools_weapons".into()
    } else if item_id.contains("ore") || item_id.contains("ingot") || item_id.contains("dust") || item_id.contains("plate") || item_id.contains("nugget") {
        "ores_metals".into()
    } else if item_id.contains("redstone") || item_id.contains("repeater") || item_id.contains("comparator") || item_id.contains("hopper") || item_id.contains("observer") || item_id.contains("piston") {
        "redstone".into()
    } else if item_id.contains("circuit") || item_id.contains("machine") || item_id.contains("cable") || item_id.contains("pipe") || item_id.contains("coil") {
        "tech_machines".into()
    } else if item_id.contains("beef") || item_id.contains("bread") || item_id.contains("carrot") || item_id.contains("wheat") || item_id.contains("seed") {
        "food_farming".into()
    } else if item_id.contains("stone") || item_id.contains("oak") || item_id.contains("plank") || item_id.contains("glass") || item_id.contains("brick") {
        "building".into()
    } else {
        "misc".into()
    }
}

pub fn infer_mod_id(item_id: &str) -> String {
    item_id.split(':').next().unwrap_or("minecraft").to_string()
}

pub fn plan_chest_sort(
    slots: &[ItemStackWire],
    mode: SortMode,
    policy: &KinematicsPolicy,
) -> ChestSortPlan {
    let total_stacks_before = slots.iter().filter(|s| s.count > 0).count();

    // 1. Merge partial stacks by item_id + enchantments
    let mut totals: BTreeMap<String, (ItemStackWire, u32)> = BTreeMap::new();
    for s in slots {
        if s.count == 0 || s.item_id == "minecraft:air" {
            continue;
        }
        let key = format!("{}:{:?}:{}", s.item_id, s.enchantments, s.damage);
        if let Some((proto, sum)) = totals.get_mut(&key) {
            *sum += s.count;
            let _ = proto;
        } else {
            let mut proto = s.clone();
            if proto.category == "misc" || proto.category.is_empty() {
                proto.category = infer_category(&proto.item_id);
            }
            totals.insert(key, (proto, s.count));
        }
    }

    let mut compacted = Vec::new();
    for (_, (proto, mut rem)) in totals {
        let cap = proto.max_count.max(1);
        while rem > 0 {
            let take = rem.min(cap);
            let mut stack = proto.clone();
            stack.count = take;
            compacted.push(stack);
            rem -= take;
        }
    }

    // 2. Sort compacted stacks according to SortMode
    compacted.sort_by(|a, b| match mode {
        SortMode::ByCategory => a
            .category
            .cmp(&b.category)
            .then_with(|| a.item_id.cmp(&b.item_id))
            .then_with(|| b.count.cmp(&a.count)),
        SortMode::ByMod => infer_mod_id(&a.item_id)
            .cmp(&infer_mod_id(&b.item_id))
            .then_with(|| a.item_id.cmp(&b.item_id)),
        SortMode::Alphabetical => a.item_id.cmp(&b.item_id).then_with(|| b.count.cmp(&a.count)),
        SortMode::ByCount => b.count.cmp(&a.count).then_with(|| a.item_id.cmp(&b.item_id)),
    });

    let mut ops = Vec::new();
    for (idx, item) in compacted.iter_mut().enumerate() {
        item.slot = idx as i16;
        // Pick up and place into sorted slot with legit anti-cheat pacing
        ops.push(ContainerClickOp {
            slot: idx as i16,
            button: 0,
            click_mode: 0,
            delay_ms: policy.min_click_interval_ms + (policy.click_jitter_ms / 2),
        });
    }

    // Determine dominant category for automatic sign / item frame labeling
    let mut cat_counts: BTreeMap<String, u32> = BTreeMap::new();
    for s in &compacted {
        *cat_counts.entry(s.category.clone()).or_insert(0) += s.count;
    }
    let dominant = cat_counts
        .into_iter()
        .max_by_key(|(_, c)| *c)
        .map(|(cat, _)| cat)
        .unwrap_or_else(|| "mixed".to_string());

    let total_stacks_after = compacted.len();
    ChestSortPlan {
        merged_and_sorted: compacted,
        ops,
        suggested_sign_label: format!("[{}]", dominant),
        total_stacks_before,
        total_stacks_after,
    }
}

/// Mouse-Tweaks style bulk matching-item transfer from player inventory -> open container (or vice versa).
pub fn plan_mouse_tweaks_bulk_move(
    slots: &[ItemStackWire],
    match_item_id: &str,
    policy: &KinematicsPolicy,
) -> Vec<ContainerClickOp> {
    slots
        .iter()
        .filter(|s| s.count > 0 && (s.item_id == match_item_id || infer_category(&s.item_id) == match_item_id))
        .map(|s| ContainerClickOp {
            slot: s.slot,
            button: 0,
            click_mode: 1, // Quick-move (Shift-click)
            delay_ms: policy.min_click_interval_ms + 10,
        })
        .collect()
}

/// Exact even split across K machine/furnace input slots (e.g. 64 coal -> 8 furnaces = 8 each).
pub fn plan_exact_even_split(
    source_slot: i16,
    total_items: u32,
    target_slots: &[i16],
    policy: &KinematicsPolicy,
) -> (Vec<ContainerClickOp>, Vec<u32>) {
    if target_slots.is_empty() || total_items == 0 {
        return (Vec::new(), Vec::new());
    }
    let k = target_slots.len() as u32;
    let base = total_items / k;
    let rem = total_items % k;

    let mut ops = Vec::new();
    // 1. Pick up full stack from source
    ops.push(ContainerClickOp {
        slot: source_slot,
        button: 0,
        click_mode: 0,
        delay_ms: policy.min_click_interval_ms,
    });

    // 2. Drag-split or paced per-item deposit into target slots
    let mut distribution = Vec::with_capacity(target_slots.len());
    for (idx, &slot) in target_slots.iter().enumerate() {
        let count_for_slot = base + if (idx as u32) < rem { 1 } else { 0 };
        distribution.push(count_for_slot);
        if count_for_slot > 0 {
            // Mode 5 (drag) or paced right-click deposits
            ops.push(ContainerClickOp {
                slot,
                button: 1,
                click_mode: 5,
                delay_ms: policy.min_click_interval_ms,
            });
        }
    }
    (ops, distribution)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NestedOverflowPlan {
    pub has_nested_container: bool,
    pub container_item_id: Option<String>,
    pub container_slot: Option<i16>,
    pub items_to_pack: Vec<(i16, String, u32)>,
    pub route_to_base_instead: bool,
}

pub fn plan_nested_storage_overflow(slots: &[ItemStackWire]) -> NestedOverflowPlan {
    let nested = slots.iter().find(|s| {
        s.count > 0
            && (s.item_id.contains("shulker_box")
                || s.item_id.contains("backpack")
                || s.item_id.contains("ender_chest"))
            && s.nested_items.len() < 27
    });

    let Some(container) = nested else {
        return NestedOverflowPlan {
            has_nested_container: false,
            container_item_id: None,
            container_slot: None,
            items_to_pack: Vec::new(),
            route_to_base_instead: true,
        };
    };

    // Pack bulk ores, cobble, dirt, loot while keeping tools/food/blocks in hotbar
    let mut to_pack = Vec::new();
    for s in slots {
        if s.slot >= 9
            && s.count > 0
            && s.slot != container.slot
            && !s.item_id.contains("pickaxe")
            && !s.item_id.contains("sword")
            && !s.item_id.contains("shulker")
            && !s.item_id.contains("backpack")
        {
            to_pack.push((s.slot, s.item_id.clone(), s.count));
        }
    }

    NestedOverflowPlan {
        has_nested_container: true,
        container_item_id: Some(container.item_id.clone()),
        container_slot: Some(container.slot),
        items_to_pack: to_pack,
        route_to_base_instead: false,
    }
}

pub fn select_best_tool(
    slots: &[ItemStackWire],
    traits: u32,
    prefer_silk: bool,
) -> Option<i16> {
    let is_fortune_ore = (traits & block_traits::ORE_FORTUNE) != 0;
    let is_log = (traits & block_traits::LOG) != 0;

    let mut best: Option<(i32, i16)> = None;
    for s in slots {
        if s.count == 0 {
            continue;
        }
        // Durability safety guard: never break prized tools
        if s.max_damage > 0 && s.damage + 3 >= s.max_damage {
            continue;
        }
        let mut score: i32 = 0;
        if is_log && s.item_id.contains("axe") && !s.item_id.contains("pickaxe") {
            score += 50;
        } else if !is_log && s.item_id.contains("pickaxe") {
            score += 50;
        }
        if s.item_id.contains("netherite") {
            score += 30;
        } else if s.item_id.contains("diamond") {
            score += 24;
        } else if s.item_id.contains("iron") {
            score += 15;
        }
        for (ench, lvl) in &s.enchantments {
            if ench.contains("efficiency") {
                score += (*lvl as i32) * 8;
            }
            if is_fortune_ore && !prefer_silk && ench.contains("fortune") {
                score += (*lvl as i32) * 40;
            }
            if prefer_silk && ench.contains("silk_touch") {
                score += 120;
            }
        }
        if best.map(|(bs, _)| score > bs).unwrap_or(true) {
            best = Some((score, s.slot));
        }
    }
    best.map(|(_, slot)| slot)
}
