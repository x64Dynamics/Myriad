use crate::codec::write_mc_string;
use crate::state_registry::infer_traits_from_block_id;
use anyhow::{bail, Result};
use flate2::read::ZlibDecoder;
use myriad_wire::{block_traits, BlockFace, BlockPos, ItemStackWire, PaletteEntry, WireMessage};
use std::collections::HashMap;
use std::io::Read;

pub fn lookup_block_1710(block_num: i32, meta: u8) -> (&'static str, u32, u32) {
    let _ = meta;
    match block_num {
        0 => ("minecraft:air", block_traits::AIR | block_traits::PASSABLE, 0),
        1 => ("minecraft:stone", block_traits::SOLID, 1500),
        2 => ("minecraft:grass", block_traits::SOLID, 600),
        3 => ("minecraft:dirt", block_traits::SOLID, 500),
        4 => ("minecraft:cobblestone", block_traits::SOLID, 2000),
        5 => ("minecraft:planks", block_traits::SOLID, 2000),
        6 => ("minecraft:sapling", block_traits::PASSABLE, 0),
        7 => ("minecraft:bedrock", block_traits::SOLID | block_traits::UNBREAKABLE, u32::MAX),
        8 | 9 => ("minecraft:water", block_traits::LIQUID_WATER | block_traits::PASSABLE, 100000),
        10 | 11 => ("minecraft:lava", block_traits::HAZARD_LAVA | block_traits::PASSABLE, 100000),
        12 => ("minecraft:sand", block_traits::SOLID | block_traits::GRAVITY_BLOCK, 500),
        13 => ("minecraft:gravel", block_traits::SOLID | block_traits::GRAVITY_BLOCK, 600),
        14 => ("minecraft:gold_ore", block_traits::SOLID | block_traits::ORE_FORTUNE, 3000),
        15 => ("minecraft:iron_ore", block_traits::SOLID | block_traits::ORE_FORTUNE, 3000),
        16 => ("minecraft:coal_ore", block_traits::SOLID | block_traits::ORE_FORTUNE, 3000),
        17 => ("minecraft:log", block_traits::SOLID | block_traits::LOG, 2000),
        18 => ("minecraft:leaves", block_traits::SOLID, 200),
        21 => ("minecraft:lapis_ore", block_traits::SOLID | block_traits::ORE_FORTUNE, 3000),
        24 => ("minecraft:sandstone", block_traits::SOLID, 800),
        31 => ("minecraft:tallgrass", block_traits::PASSABLE, 0),
        49 => ("minecraft:obsidian", block_traits::SOLID, 50000),
        50 => ("minecraft:torch", block_traits::PASSABLE, 0),
        51 => ("minecraft:fire", block_traits::HAZARD_FIRE | block_traits::PASSABLE, 0),
        54 => ("minecraft:chest", block_traits::SOLID | block_traits::CONTAINER, 2500),
        55 => ("minecraft:redstone_wire", block_traits::REDSTONE_WIRE | block_traits::PASSABLE, 0),
        56 => ("minecraft:diamond_ore", block_traits::SOLID | block_traits::ORE_FORTUNE, 3000),
        58 => ("minecraft:crafting_table", block_traits::SOLID | block_traits::MACHINE, 2500),
        59 => ("minecraft:wheat", block_traits::CROP | block_traits::PASSABLE, 0),
        60 => ("minecraft:farmland", block_traits::SOLID, 600),
        61 | 62 => ("minecraft:furnace", block_traits::SOLID | block_traits::MACHINE | block_traits::CONTAINER, 3500),
        65 => ("minecraft:ladder", block_traits::CLIMBABLE | block_traits::PASSABLE, 400),
        73 | 74 => ("minecraft:redstone_ore", block_traits::SOLID | block_traits::ORE_FORTUNE, 3000),
        75 | 76 => ("minecraft:redstone_torch", block_traits::REDSTONE_WIRE | block_traits::PASSABLE, 0),
        78 => ("minecraft:snow_layer", block_traits::PASSABLE, 100),
        79 => ("minecraft:ice", block_traits::SOLID, 500),
        80 => ("minecraft:snow", block_traits::SOLID, 200),
        81 => ("minecraft:cactus", block_traits::SOLID | block_traits::HAZARD_FIRE, 400),
        82 => ("minecraft:clay", block_traits::SOLID, 600),
        83 => ("minecraft:reeds", block_traits::PASSABLE | block_traits::CROP, 0),
        87 => ("minecraft:netherrack", block_traits::SOLID, 400),
        88 => ("minecraft:soul_sand", block_traits::SOLID, 500),
        89 => ("minecraft:glowstone", block_traits::SOLID, 300),
        93 | 94 => ("minecraft:repeater", block_traits::REDSTONE_WIRE | block_traits::PASSABLE, 0),
        106 => ("minecraft:vine", block_traits::CLIMBABLE | block_traits::PASSABLE, 200),
        129 => ("minecraft:emerald_ore", block_traits::SOLID | block_traits::ORE_FORTUNE, 3000),
        141 => ("minecraft:carrots", block_traits::CROP | block_traits::PASSABLE, 0),
        142 => ("minecraft:potatoes", block_traits::CROP | block_traits::PASSABLE, 0),
        146 => ("minecraft:trapped_chest", block_traits::SOLID | block_traits::CONTAINER, 2500),
        153 => ("minecraft:quartz_ore", block_traits::SOLID | block_traits::ORE_FORTUNE, 3000),
        161 => ("minecraft:leaves2", block_traits::SOLID, 200),
        162 => ("minecraft:log2", block_traits::SOLID | block_traits::LOG, 2000),
        _ => ("minecraft:stone", block_traits::SOLID, 1500),
    }
}

pub fn lookup_block_1710_owned(block_num: i32, meta: u8) -> (String, u32, u32) {
    let (id, base_traits, hard) = lookup_block_1710(block_num, meta);
    if id == "minecraft:stone" && block_num != 1 && block_num > 0 {
        let name = format!("modded:block_{block_num}");
        return (
            name.clone(),
            infer_traits_from_block_id(&name, block_traits::SOLID),
            1500,
        );
    }
    (id.to_string(), base_traits, hard)
}

pub fn lookup_item_1710(item_id: i16) -> String {
    if item_id <= 0 {
        return "minecraft:air".to_string();
    }
    if item_id < 256 {
        let (id, _, _) = lookup_block_1710_owned(item_id as i32, 0);
        return id;
    }
    match item_id {
        256 => "minecraft:iron_shovel",
        257 => "minecraft:iron_pickaxe",
        258 => "minecraft:iron_axe",
        260 => "minecraft:apple",
        261 => "minecraft:bow",
        262 => "minecraft:arrow",
        263 => "minecraft:coal",
        264 => "minecraft:diamond",
        265 => "minecraft:iron_ingot",
        266 => "minecraft:gold_ingot",
        267 => "minecraft:iron_sword",
        268 => "minecraft:wooden_sword",
        269 => "minecraft:wooden_shovel",
        270 => "minecraft:wooden_pickaxe",
        271 => "minecraft:wooden_axe",
        272 => "minecraft:stone_sword",
        273 => "minecraft:stone_shovel",
        274 => "minecraft:stone_pickaxe",
        275 => "minecraft:stone_axe",
        276 => "minecraft:diamond_sword",
        277 => "minecraft:diamond_shovel",
        278 => "minecraft:diamond_pickaxe",
        279 => "minecraft:diamond_axe",
        280 => "minecraft:stick",
        281 => "minecraft:bowl",
        295 => "minecraft:wheat_seeds",
        296 => "minecraft:wheat",
        297 => "minecraft:bread",
        319 => "minecraft:porkchop",
        320 => "minecraft:cooked_porkchop",
        325 => "minecraft:bucket",
        326 => "minecraft:water_bucket",
        327 => "minecraft:lava_bucket",
        331 => "minecraft:redstone",
        363 => "minecraft:beef",
        364 => "minecraft:cooked_beef",
        365 => "minecraft:chicken",
        366 => "minecraft:cooked_chicken",
        391 => "minecraft:carrot",
        392 => "minecraft:potato",
        393 => "minecraft:baked_potato",
        _ => return format!("modded:item_{item_id}"),
    }
    .to_string()
}

/// Decodes a single decompressed 1.7.10 chunk column byte stream according to the Vanilla 1.7.10 layout:
/// blocks (4096 * n), metadata nibbles (2048 * n), block light (2048 * n), optional sky light (2048 * n),
/// add-id nibbles (2048 * add_count), plus optional biomes (256 bytes).
pub fn decode_1710_chunk_column(
    dimension: &str,
    cx: i32,
    cz: i32,
    ground_up: bool,
    primary_mask: u16,
    add_mask: u16,
    raw: &[u8],
    has_sky_light: bool,
) -> Result<(usize, Vec<(BlockPos, u32)>, Vec<WireMessage>)> {
    let sec_indices: Vec<usize> = (0..16).filter(|s| (primary_mask & (1 << s)) != 0).collect();
    let add_indices: Vec<usize> = (0..16).filter(|s| (add_mask & (1 << s)) != 0).collect();
    let n_sec = sec_indices.len();
    let n_add = add_indices.len();

    let blocks_bytes = n_sec * 4096;
    let meta_bytes = n_sec * 2048;
    let bl_bytes = n_sec * 2048;
    let sl_bytes = if has_sky_light { n_sec * 2048 } else { 0 };
    let add_bytes = n_add * 2048;
    let biome_bytes = if ground_up { 256 } else { 0 };
    let needed = blocks_bytes + meta_bytes + bl_bytes + sl_bytes + add_bytes + biome_bytes;
    if raw.len() < needed {
        bail!(
            "1.7.10 chunk column ({cx}, {cz}) truncated: got {} bytes, need {needed}",
            raw.len()
        );
    }

    let meta_base = blocks_bytes;
    let add_base = blocks_bytes + meta_bytes + bl_bytes + sl_bytes;

    let mut add_slot_map = [None; 16];
    for (idx, sec_y) in add_indices.iter().enumerate() {
        add_slot_map[*sec_y] = Some(idx);
    }

    let mut updates = Vec::new();
    let mut deltas = Vec::new();

    for (slot_idx, &sec_y) in sec_indices.iter().enumerate() {
        let b_start = slot_idx * 4096;
        let m_start = meta_base + slot_idx * 2048;
        let add_start = add_slot_map[sec_y].map(|i| add_base + i * 2048);

        let mut palette = vec![PaletteEntry {
            block_id: "minecraft:air".to_string(),
            traits: block_traits::AIR | block_traits::PASSABLE,
            hardness_millis: 0,
        }];
        let mut pal_lookup: HashMap<i32, u16> = HashMap::new();
        pal_lookup.insert(0, 0);
        let mut indices = Vec::with_capacity(4096);

        for i in 0..4096usize {
            let low = raw[b_start + i] as i32;
            let meta_byte = raw[m_start + (i >> 1)];
            let meta = if (i & 1) == 0 {
                meta_byte & 0x0F
            } else {
                (meta_byte >> 4) & 0x0F
            };
            let high = if let Some(ab) = add_start {
                let b = raw[ab + (i >> 1)];
                let nib = if (i & 1) == 0 { b & 0x0F } else { (b >> 4) & 0x0F };
                (nib as i32) << 8
            } else {
                0
            };
            let block_id_num = low | high;
            let state_key = (block_id_num << 4) | (meta as i32);

            let ly = ((i >> 8) & 0xF) as i32;
            let lz = ((i >> 4) & 0xF) as i32;
            let lx = (i & 0xF) as i32;
            let pos = BlockPos::new(cx * 16 + lx, sec_y as i32 * 16 + ly, cz * 16 + lz);

            let (name, traits, hardness) = lookup_block_1710_owned(block_id_num, meta);
            updates.push((pos, traits));

            let pid = if let Some(&pidx) = pal_lookup.get(&state_key) {
                pidx
            } else {
                let next = palette.len() as u16;
                palette.push(PaletteEntry {
                    block_id: name,
                    traits,
                    hardness_millis: hardness,
                });
                pal_lookup.insert(state_key, next);
                next
            };
            indices.push(pid);
        }

        deltas.push(WireMessage::ChunkSectionDelta {
            dimension: dimension.to_string(),
            cx,
            cy: sec_y as i32,
            cz,
            palette,
            indices,
        });
    }

    Ok((needed, updates, deltas))
}

pub fn decode_1710_chunk_packet(
    dimension: &str,
    body: &[u8],
    has_sky_light: bool,
) -> Result<(i32, i32, Vec<(BlockPos, u32)>, Vec<WireMessage>)> {
    if body.len() < 17 {
        bail!("1.7.10 ChunkData packet too short");
    }
    let cx = i32::from_be_bytes(body[0..4].try_into()?);
    let cz = i32::from_be_bytes(body[4..8].try_into()?);
    let ground_up = body[8] != 0;
    let primary_mask = u16::from_be_bytes([body[9], body[10]]);
    let add_mask = u16::from_be_bytes([body[11], body[12]]);
    let comp_len = i32::from_be_bytes(body[13..17].try_into()?).max(0) as usize;
    if 17 + comp_len > body.len() {
        bail!("1.7.10 ChunkData compressed payload truncated");
    }
    let mut dec = ZlibDecoder::new(&body[17..17 + comp_len]);
    let mut raw = Vec::new();
    dec.read_to_end(&mut raw)?;
    let (_, updates, deltas) = decode_1710_chunk_column(
        dimension,
        cx,
        cz,
        ground_up,
        primary_mask,
        add_mask,
        &raw,
        has_sky_light,
    )?;
    Ok((cx, cz, updates, deltas))
}

pub fn decode_1710_map_chunk_bulk(
    dimension: &str,
    body: &[u8],
) -> Result<(Vec<(BlockPos, u32)>, Vec<WireMessage>)> {
    if body.len() < 7 {
        bail!("1.7.10 MapChunkBulk packet too short");
    }
    let chunk_count = i16::from_be_bytes([body[0], body[1]]).max(0) as usize;
    let data_len = i32::from_be_bytes(body[2..6].try_into()?).max(0) as usize;
    let sky_light = body[6] != 0;
    let comp_start = 7usize;
    let comp_end = comp_start + data_len;
    if comp_end + chunk_count * 12 > body.len() {
        bail!("1.7.10 MapChunkBulk truncated");
    }
    let mut dec = ZlibDecoder::new(&body[comp_start..comp_end]);
    let mut raw = Vec::new();
    dec.read_to_end(&mut raw)?;

    let mut off = 0usize;
    let mut all_updates = Vec::new();
    let mut all_deltas = Vec::new();

    for i in 0..chunk_count {
        let meta = &body[comp_end + i * 12..comp_end + (i + 1) * 12];
        let cx = i32::from_be_bytes(meta[0..4].try_into()?);
        let cz = i32::from_be_bytes(meta[4..8].try_into()?);
        let primary_mask = u16::from_be_bytes([meta[8], meta[9]]);
        let add_mask = u16::from_be_bytes([meta[10], meta[11]]);
        let (consumed, updates, deltas) = decode_1710_chunk_column(
            dimension,
            cx,
            cz,
            true,
            primary_mask,
            add_mask,
            &raw[off..],
            sky_light,
        )?;
        off += consumed;
        all_updates.extend(updates);
        all_deltas.extend(deltas);
    }

    Ok((all_updates, all_deltas))
}

pub fn decode_1710_slot(buf: &[u8], off: &mut usize, slot_idx: i16) -> Result<Option<ItemStackWire>> {
    if *off + 2 > buf.len() {
        bail!("EOF reading 1.7.10 slot item_id");
    }
    let id = i16::from_be_bytes([buf[*off], buf[*off + 1]]);
    *off += 2;
    if id < 0 {
        return Ok(None);
    }
    if *off + 5 > buf.len() {
        bail!("EOF reading 1.7.10 slot details");
    }
    let count = buf[*off] as u32;
    let damage = i16::from_be_bytes([buf[*off + 1], buf[*off + 2]]) as i32;
    let nbt_len = i16::from_be_bytes([buf[*off + 3], buf[*off + 4]]);
    *off += 5;
    if nbt_len > 0 {
        let n = nbt_len as usize;
        if *off + n > buf.len() {
            bail!("EOF skipping 1.7.10 compressed NBT");
        }
        *off += n;
    }
    Ok(Some(ItemStackWire {
        slot: slot_idx,
        item_id: lookup_item_1710(id),
        count,
        max_count: 64,
        damage: damage.max(0) as u32,
        max_damage: if id >= 256 && id <= 279 { 250 } else { 0 },
        category: "item".to_string(),
        enchantments: Vec::new(),
        nested_items: Vec::new(),
    }))
}

pub fn encode_custom_payload_1710(channel: &str, data: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(channel.len() + data.len() + 6);
    write_mc_string(&mut body, channel);
    body.extend_from_slice(&(data.len() as i16).to_be_bytes());
    body.extend_from_slice(data);
    body
}

/// Processes S2C FML|HS discriminator messages and returns any C2S (channel, payload) responses needed
/// to complete 1.7.10 Forge modlist/handshake negotiation cleanly.
pub fn handle_fml_hs_packet(data: &[u8]) -> Vec<(String, Vec<u8>)> {
    if data.is_empty() {
        return Vec::new();
    }
    match data[0] {
        // ServerHello -> send REGISTER, ClientHello, empty ModList
        0 => {
            let fml_proto = *data.get(1).unwrap_or(&2);
            vec![
                ("REGISTER".to_string(), b"FML|HS\0FML\0FORGE".to_vec()),
                ("FML|HS".to_string(), vec![1u8, fml_proto]),
                ("FML|HS".to_string(), vec![2u8, 0u8]),
            ]
        }
        // ModList -> Ack WAITINGSERVERDATA (phase 2)
        2 => vec![("FML|HS".to_string(), vec![255u8, 2u8])],
        // RegistryData -> when hasMore == 0, Ack WAITINGSERVERCOMPLETE (phase 3)
        3 => {
            let has_more = data.get(1).copied().unwrap_or(0) != 0;
            if !has_more {
                vec![("FML|HS".to_string(), vec![255u8, 3u8])]
            } else {
                Vec::new()
            }
        }
        // Server HandshakeAck phase transitions
        255 => {
            let phase = data.get(1).copied().unwrap_or(0);
            if phase == 2 {
                vec![("FML|HS".to_string(), vec![255u8, 4u8])]
            } else if phase == 3 {
                vec![("FML|HS".to_string(), vec![255u8, 5u8])]
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    }
}

pub fn encode_1710_pos_look(x: f64, feet_y: f64, z: f64, yaw: f32, pitch: f32, on_ground: bool) -> Vec<u8> {
    let mut body = Vec::with_capacity(41);
    let stance = feet_y + 1.62;
    body.extend_from_slice(&x.to_be_bytes());
    body.extend_from_slice(&feet_y.to_be_bytes());
    body.extend_from_slice(&stance.to_be_bytes());
    body.extend_from_slice(&z.to_be_bytes());
    body.extend_from_slice(&yaw.to_be_bytes());
    body.extend_from_slice(&pitch.to_be_bytes());
    body.push(if on_ground { 1 } else { 0 });
    body
}

pub fn encode_1710_dig(status: u8, pos: BlockPos, face: BlockFace) -> Vec<u8> {
    let mut body = Vec::with_capacity(11);
    body.push(status);
    body.extend_from_slice(&pos.x.to_be_bytes());
    body.push((pos.y & 0xFF) as u8);
    body.extend_from_slice(&pos.z.to_be_bytes());
    body.push(face as u8);
    body
}

pub fn encode_1710_place(pos: BlockPos, face: BlockFace) -> Vec<u8> {
    let mut body = Vec::with_capacity(16);
    body.extend_from_slice(&pos.x.to_be_bytes());
    body.push((pos.y & 0xFF) as u8);
    body.extend_from_slice(&pos.z.to_be_bytes());
    body.push(face as u8);
    body.extend_from_slice(&(-1i16).to_be_bytes());
    body.push(8);
    body.push(8);
    body.push(8);
    body
}
