use crate::codec::{decode_network_nbt_at, read_mc_string, read_mc_varint};
use crate::legacy_1710::decode_1710_slot;
use crate::state_registry::lookup_item_1211;
use anyhow::{bail, Result};
use myriad_wire::ItemStackWire;

pub fn wire_slot_from_mc_container0(raw_slot: i16) -> i16 {
    match raw_slot {
        36..=44 => raw_slot - 36,
        9..=35 => raw_slot,
        8 => 100, // boots
        7 => 101, // leggings
        6 => 102, // chestplate (Elytra)
        5 => 103, // helmet
        45 => 40, // offhand
        other => other,
    }
}

pub fn mc_container0_slot_from_logical(logical_slot: i16) -> i16 {
    match logical_slot {
        0..=8 => logical_slot + 36,
        9..=35 => logical_slot,
        100 => 8,
        101 => 7,
        102 => 6,
        103 => 5,
        40 => 45,
        other => other,
    }
}

pub fn infer_item_category(item_id: &str) -> String {
    if item_id.contains("pickaxe")
        || item_id.contains("sword")
        || item_id.contains("_axe")
        || item_id.contains("shovel")
        || item_id.contains("hoe")
    {
        "tool".to_string()
    } else if item_id.contains("elytra")
        || item_id.contains("helmet")
        || item_id.contains("chestplate")
        || item_id.contains("leggings")
        || item_id.contains("boots")
    {
        "armor".to_string()
    } else if item_id.contains("beef")
        || item_id.contains("bread")
        || item_id.contains("porkchop")
        || item_id.contains("chicken")
        || item_id.contains("apple")
        || item_id.contains("carrot")
        || item_id.contains("potato")
    {
        "food".to_string()
    } else {
        "misc".to_string()
    }
}

/// Skips one 1.21.1 DataComponent binary payload by vanilla DataComponentType numeric ID.
fn skip_vanilla_component_1211(buf: &[u8], off: &mut usize, comp_id: i32, damage_out: &mut u32, max_dmg_out: &mut u32) -> Result<()> {
    match comp_id {
        // custom_data (0) -> NBT tag
        0 => {
            let _ = decode_network_nbt_at(buf, off)?;
        }
        // max_stack_size (1), max_damage (2), damage (3), rarity (8), custom_model_data (13), repair_cost (16), ominous_bottle_amplifier (48)
        1 | 8 | 13 | 16 | 48 => {
            let _ = read_mc_varint(buf, off)?;
        }
        2 => {
            *max_dmg_out = read_mc_varint(buf, off)?.max(0) as u32;
        }
        3 => {
            *damage_out = read_mc_varint(buf, off)?.max(0) as u32;
        }
        // unbreakable (4) -> showInTooltip: bool
        4 => {
            if *off >= buf.len() {
                bail!("EOF in unbreakable component");
            }
            *off += 1;
        }
        // custom_name (5), item_name (6) -> Component (NBT)
        5 | 6 => {
            let _ = decode_network_nbt_at(buf, off)?;
        }
        // lore (7) -> list<Component>
        7 => {
            let len = read_mc_varint(buf, off)?.max(0) as usize;
            for _ in 0..len {
                let _ = decode_network_nbt_at(buf, off)?;
            }
        }
        // enchantments (9), stored_enchantments (11) -> len: VarInt, (id: VarInt, lvl: VarInt) * len, showInTooltip: bool
        9 | 11 => {
            let len = read_mc_varint(buf, off)?.max(0) as usize;
            for _ in 0..len {
                let _ = read_mc_varint(buf, off)?;
                let _ = read_mc_varint(buf, off)?;
            }
            if *off >= buf.len() {
                bail!("EOF in enchantments tooltip bool");
            }
            *off += 1;
        }
        // attribute_modifiers (12) -> list + showInTooltip: bool
        12 => {
            let len = read_mc_varint(buf, off)?.max(0) as usize;
            for _ in 0..len {
                let _ = read_mc_varint(buf, off)?;
                let _ = read_mc_string(buf, off)?;
                if *off + 8 > buf.len() {
                    bail!("EOF in attribute modifier amount");
                }
                *off += 8;
                let _ = read_mc_varint(buf, off)?;
                let _ = read_mc_varint(buf, off)?;
            }
            if *off >= buf.len() {
                bail!("EOF in attribute modifiers bool");
            }
            *off += 1;
        }
        // empty/unit marker components
        14 | 15 | 18 | 19 | 23 => {}
        _ => bail!("unsupported 1.21.1 component id {comp_id} inside multi-slot packet"),
    }
    Ok(())
}

pub fn decode_1211_slot(buf: &[u8], off: &mut usize, raw_slot: i16, single_item: bool) -> Result<Option<ItemStackWire>> {
    let count = read_mc_varint(buf, off)?;
    if count <= 0 {
        return Ok(None);
    }
    let item_num = read_mc_varint(buf, off)?;
    let item_id = lookup_item_1211(item_num);
    let added = read_mc_varint(buf, off)?.max(0) as usize;
    let removed = read_mc_varint(buf, off)?.max(0) as usize;

    let mut damage = 0u32;
    let mut max_damage = 0u32;

    if added > 0 || removed > 0 {
        if single_item {
            *off = buf.len();
        } else {
            for _ in 0..added {
                let cid = read_mc_varint(buf, off)?;
                let has_data = if cid >= 0 { true } else { false };
                if has_data {
                    skip_vanilla_component_1211(buf, off, cid, &mut damage, &mut max_damage)?;
                }
            }
            for _ in 0..removed {
                let _ = read_mc_varint(buf, off)?;
            }
        }
    }

    let slot = wire_slot_from_mc_container0(raw_slot);
    let category = infer_item_category(&item_id);
    let max_count = if category == "tool" || category == "armor" { 1 } else { 64 };
    Ok(Some(ItemStackWire {
        slot,
        item_id,
        count: count as u32,
        max_count,
        damage,
        max_damage,
        category,
        enchantments: Vec::new(),
        nested_items: Vec::new(),
    }))
}

pub fn decode_1211_container_content(body: &[u8]) -> Result<(i32, i32, Vec<ItemStackWire>)> {
    if body.is_empty() {
        bail!("empty 1.21.1 container_set_content");
    }
    let container_id = body[0] as i8 as i32;
    let mut off = 1usize;
    let state_id = read_mc_varint(body, &mut off)?;
    let count = read_mc_varint(body, &mut off)?.max(0) as usize;
    let mut items = Vec::new();
    for raw_idx in 0..count {
        match decode_1211_slot(body, &mut off, raw_idx as i16, false) {
            Ok(Some(stack)) => {
                let mapped = if container_id == 0 {
                    stack
                } else {
                    ItemStackWire {
                        slot: raw_idx as i16,
                        ..stack
                    }
                };
                items.push(mapped);
            }
            Ok(None) => {}
            Err(_) => break,
        }
    }
    Ok((container_id, state_id, items))
}

pub fn decode_1211_container_slot(body: &[u8]) -> Result<(i32, i32, i16, Option<ItemStackWire>)> {
    if body.is_empty() {
        bail!("empty 1.21.1 container_set_slot");
    }
    let container_id = body[0] as i8 as i32;
    let mut off = 1usize;
    let state_id = read_mc_varint(body, &mut off)?;
    if off + 2 > body.len() {
        bail!("truncated 1.21.1 container_set_slot index");
    }
    let raw_slot = i16::from_be_bytes([body[off], body[off + 1]]);
    off += 2;
    let stack = decode_1211_slot(body, &mut off, raw_slot, true)?;
    let logical_slot = if container_id == 0 {
        wire_slot_from_mc_container0(raw_slot)
    } else {
        raw_slot
    };
    let mapped = stack.map(|s| ItemStackWire {
        slot: logical_slot,
        ..s
    });
    Ok((container_id, state_id, logical_slot, mapped))
}

pub fn decode_1710_container_content(body: &[u8]) -> Result<(i32, Vec<ItemStackWire>)> {
    if body.len() < 3 {
        bail!("truncated 1.7.10 window_items");
    }
    let container_id = body[0] as i8 as i32;
    let count = i16::from_be_bytes([body[1], body[2]]).max(0) as usize;
    let mut off = 3usize;
    let mut items = Vec::new();
    for raw_idx in 0..count {
        if let Ok(Some(stack)) = decode_1710_slot(body, &mut off, raw_idx as i16) {
            let slot = if container_id == 0 {
                wire_slot_from_mc_container0(raw_idx as i16)
            } else {
                raw_idx as i16
            };
            items.push(ItemStackWire { slot, ..stack });
        }
    }
    Ok((container_id, items))
}

pub fn decode_1710_container_slot(body: &[u8]) -> Result<(i32, i16, Option<ItemStackWire>)> {
    if body.len() < 3 {
        bail!("truncated 1.7.10 set_slot");
    }
    let container_id = body[0] as i8 as i32;
    let raw_slot = i16::from_be_bytes([body[1], body[2]]);
    let mut off = 3usize;
    let stack = decode_1710_slot(body, &mut off, raw_slot)?;
    let logical_slot = if container_id == 0 {
        wire_slot_from_mc_container0(raw_slot)
    } else {
        raw_slot
    };
    let mapped = stack.map(|s| ItemStackWire {
        slot: logical_slot,
        ..s
    });
    Ok((container_id, logical_slot, mapped))
}

pub fn upsert_slot_vec(slots: &mut Vec<ItemStackWire>, logical_slot: i16, item: Option<ItemStackWire>) {
    slots.retain(|s| s.slot != logical_slot);
    if let Some(stack) = item {
        if stack.count > 0 && stack.item_id != "minecraft:air" {
            slots.push(stack);
        }
    }
    slots.sort_by_key(|s| s.slot);
}
