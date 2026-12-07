use crate::codec::read_mc_varint;
use anyhow::{bail, Result};
use myriad_wire::{block_traits, BlockPos, PaletteEntry, WireMessage};
use std::collections::HashMap;

/// Skips one nameless binary NBT tag as encoded on Minecraft 1.20.2+ network streams
/// (`FriendlyByteBuf.writeNbt` -> `NbtIo.writeAnyTag`: `tagType: u8`, no root name string).
pub fn skip_network_nbt(buf: &[u8], off: &mut usize) -> Result<()> {
    if *off >= buf.len() {
        bail!("unexpected EOF reading network NBT tag type");
    }
    let tag_id = buf[*off];
    *off += 1;
    skip_nbt_payload(buf, off, tag_id)
}

fn read_nbt_u16(buf: &[u8], off: &mut usize) -> Result<usize> {
    if *off + 2 > buf.len() {
        bail!("unexpected EOF reading NBT u16");
    }
    let v = u16::from_be_bytes([buf[*off], buf[*off + 1]]) as usize;
    *off += 2;
    Ok(v)
}

fn read_nbt_i32(buf: &[u8], off: &mut usize) -> Result<i32> {
    if *off + 4 > buf.len() {
        bail!("unexpected EOF reading NBT i32");
    }
    let v = i32::from_be_bytes([buf[*off], buf[*off + 1], buf[*off + 2], buf[*off + 3]]);
    *off += 4;
    Ok(v)
}

fn skip_nbt_string(buf: &[u8], off: &mut usize) -> Result<()> {
    let len = read_nbt_u16(buf, off)?;
    if *off + len > buf.len() {
        bail!("unexpected EOF skipping NBT string");
    }
    *off += len;
    Ok(())
}

fn skip_nbt_payload(buf: &[u8], off: &mut usize, tag_id: u8) -> Result<()> {
    match tag_id {
        0 => Ok(()),
        1 => {
            if *off + 1 > buf.len() {
                bail!("EOF in NBT Byte");
            }
            *off += 1;
            Ok(())
        }
        2 => {
            if *off + 2 > buf.len() {
                bail!("EOF in NBT Short");
            }
            *off += 2;
            Ok(())
        }
        3 | 5 => {
            if *off + 4 > buf.len() {
                bail!("EOF in NBT Int/Float");
            }
            *off += 4;
            Ok(())
        }
        4 | 6 => {
            if *off + 8 > buf.len() {
                bail!("EOF in NBT Long/Double");
            }
            *off += 8;
            Ok(())
        }
        7 => {
            let len = read_nbt_i32(buf, off)?.max(0) as usize;
            if *off + len > buf.len() {
                bail!("EOF in NBT ByteArray");
            }
            *off += len;
            Ok(())
        }
        8 => skip_nbt_string(buf, off),
        9 => {
            if *off >= buf.len() {
                bail!("EOF in NBT List elem type");
            }
            let elem = buf[*off];
            *off += 1;
            let len = read_nbt_i32(buf, off)?.max(0) as usize;
            for _ in 0..len {
                skip_nbt_payload(buf, off, elem)?;
            }
            Ok(())
        }
        10 => {
            loop {
                if *off >= buf.len() {
                    bail!("EOF in NBT Compound");
                }
                let child_id = buf[*off];
                *off += 1;
                if child_id == 0 {
                    break;
                }
                skip_nbt_string(buf, off)?;
                skip_nbt_payload(buf, off, child_id)?;
            }
            Ok(())
        }
        11 => {
            let len = read_nbt_i32(buf, off)?.max(0) as usize;
            let bytes = len * 4;
            if *off + bytes > buf.len() {
                bail!("EOF in NBT IntArray");
            }
            *off += bytes;
            Ok(())
        }
        12 => {
            let len = read_nbt_i32(buf, off)?.max(0) as usize;
            let bytes = len * 8;
            if *off + bytes > buf.len() {
                bail!("EOF in NBT LongArray");
            }
            *off += bytes;
            Ok(())
        }
        other => bail!("unknown NBT tag id {other} while skipping"),
    }
}

/// Decodes one PalettedContainer (4096 entries for blocks or 64 for biomes).
/// Verified against MC 1.21.1 `PalettedContainer$Data.write(FriendlyByteBuf)` bytecode:
/// `[bitsPerEntry: u8][Palette.write][longsLen: VarInt][longs: i64 * longsLen]`.
fn decode_paletted_container(
    buf: &[u8],
    off: &mut usize,
    entry_count: usize,
    max_indirect_bpe: u8,
) -> Result<Vec<i32>> {
    if *off >= buf.len() {
        bail!("unexpected EOF reading PalettedContainer bitsPerEntry");
    }
    let raw_bpe = buf[*off];
    *off += 1;

    if raw_bpe == 0 {
        let single_id = read_mc_varint(buf, off)?;
        let longs_len = read_mc_varint(buf, off)?.max(0) as usize;
        let skip_bytes = longs_len * 8;
        if *off + skip_bytes > buf.len() {
            bail!("PalettedContainer single-value long array truncated");
        }
        *off += skip_bytes;
        return Ok(vec![single_id; entry_count]);
    }

    let palette: Option<Vec<i32>> = if raw_bpe <= max_indirect_bpe {
        let pal_len = read_mc_varint(buf, off)?.max(0) as usize;
        let mut pal = Vec::with_capacity(pal_len);
        for _ in 0..pal_len {
            pal.push(read_mc_varint(buf, off)?);
        }
        Some(pal)
    } else {
        None // GlobalPalette: direct global state IDs
    };

    let longs_len = read_mc_varint(buf, off)?.max(0) as usize;
    let byte_len = longs_len * 8;
    if *off + byte_len > buf.len() {
        bail!("PalettedContainer long array truncated");
    }
    let mut longs = Vec::with_capacity(longs_len);
    for i in 0..longs_len {
        let s = *off + i * 8;
        longs.push(u64::from_be_bytes([
            buf[s],
            buf[s + 1],
            buf[s + 2],
            buf[s + 3],
            buf[s + 4],
            buf[s + 5],
            buf[s + 6],
            buf[s + 7],
        ]));
    }
    *off += byte_len;

    let bpe = raw_bpe as usize;
    let per_long = (64 / bpe).max(1);
    let mask = if bpe >= 64 { u64::MAX } else { (1u64 << bpe) - 1 };
    let mut out = Vec::with_capacity(entry_count);

    for idx in 0..entry_count {
        let long_idx = idx / per_long;
        let sub_idx = idx % per_long;
        let val = if let Some(word) = longs.get(long_idx) {
            ((word >> (sub_idx * bpe)) & mask) as i32
        } else {
            0
        };
        let state_id = match &palette {
            Some(pal) => pal.get(val.max(0) as usize).copied().unwrap_or(0),
            None => val,
        };
        out.push(state_id);
    }
    Ok(out)
}

/// Decodes a 1.21.1 `ClientboundLevelChunkWithLightPacket` body into local physics grid traits
/// and Brain `WireMessage::ChunkSectionDelta` sections.
pub fn decode_1211_chunk_packet(
    dimension: &str,
    body: &[u8],
    min_section_y: i32,
    max_sections: usize,
) -> Result<(i32, i32, Vec<(BlockPos, u32)>, Vec<WireMessage>)> {
    if body.len() < 8 {
        bail!("chunk packet too short");
    }
    let cx = i32::from_be_bytes(body[0..4].try_into()?);
    let cz = i32::from_be_bytes(body[4..8].try_into()?);
    let mut off = 8usize;

    // Heightmaps compound NBT (1.20.2+ nameless root)
    skip_network_nbt(body, &mut off)?;

    let data_len = read_mc_varint(body, &mut off)?.max(0) as usize;
    if off + data_len > body.len() {
        bail!("chunk section data buffer truncated");
    }
    let sec_buf = &body[off..off + data_len];
    let mut sec_off = 0usize;

    let mut grid_updates = Vec::new();
    let mut deltas = Vec::new();

    for sec_i in 0..max_sections {
        if sec_off + 2 > sec_buf.len() {
            break;
        }
        let non_empty_count = u16::from_be_bytes([sec_buf[sec_off], sec_buf[sec_off + 1]]);
        sec_off += 2;

        // Blocks (4096 entries, indirect max bpe = 8; direct is 15)
        let block_states = decode_paletted_container(sec_buf, &mut sec_off, 4096, 8)?;
        // Biomes (64 entries, indirect max bpe = 3; direct varies >= 4)
        let _biomes = decode_paletted_container(sec_buf, &mut sec_off, 64, 3)?;

        let cy = min_section_y + sec_i as i32;
        if non_empty_count == 0 && block_states.iter().all(|&s| s == 0) {
            continue;
        }

        let mut palette = vec![PaletteEntry {
            block_id: "minecraft:air".into(),
            traits: block_traits::AIR | block_traits::PASSABLE,
            hardness_millis: 0,
        }];
        let mut state_to_pal: HashMap<i32, (u16, u32)> = HashMap::new();
        state_to_pal.insert(0, (0, block_traits::AIR | block_traits::PASSABLE));

        let mut indices = Vec::with_capacity(4096);
        for (i, &state_id) in block_states.iter().enumerate() {
            let ly = ((i >> 8) & 0xF) as i32;
            let lz = ((i >> 4) & 0xF) as i32;
            let lx = (i & 0xF) as i32;
            let wx = cx * 16 + lx;
            let wy = cy * 16 + ly;
            let wz = cz * 16 + lz;

            let (pal_idx, traits) = if let Some(&cached) = state_to_pal.get(&state_id) {
                cached
            } else {
                let (block_id, resolved_traits, hardness_millis) =
                    crate::state_registry::lookup_block_1211(state_id);
                let next = palette.len() as u16;
                palette.push(PaletteEntry {
                    block_id,
                    traits: resolved_traits,
                    hardness_millis,
                });
                state_to_pal.insert(state_id, (next, resolved_traits));
                (next, resolved_traits)
            };
            grid_updates.push((BlockPos::new(wx, wy, wz), traits));
            indices.push(pal_idx);
        }

        deltas.push(WireMessage::ChunkSectionDelta {
            dimension: dimension.to_string(),
            cx,
            cy,
            cz,
            palette,
            indices,
        });
    }

    Ok((cx, cz, grid_updates, deltas))
}
