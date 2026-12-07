use aes::Aes128;
use anyhow::{bail, Result};
use cfb8::{Decryptor, Encryptor};
use cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use flate2::read::{GzDecoder, ZlibDecoder};
use flate2::write::ZlibEncoder;
use flate2::Compression;
use myriad_wire::BlockPos;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionEncoding {
    LegacyXzY,
    ModernXZY,
}

pub fn write_mc_varint(out: &mut Vec<u8>, value: i32) {
    let mut v = value as u32;
    loop {
        if (v & !0x7F) == 0 {
            out.push(v as u8);
            return;
        }
        out.push(((v & 0x7F) as u8) | 0x80);
        v >>= 7;
    }
}

pub fn read_mc_varint(buf: &[u8], offset: &mut usize) -> Result<i32> {
    let mut num_read = 0u32;
    let mut result = 0u32;
    loop {
        if *offset >= buf.len() {
            bail!("unexpected EOF reading VarInt");
        }
        let byte = buf[*offset];
        *offset += 1;
        result |= ((byte & 0x7F) as u32) << (7 * num_read);
        num_read += 1;
        if (byte & 0x80) == 0 {
            break;
        }
        if num_read >= 5 {
            bail!("VarInt too long");
        }
    }
    Ok(result as i32)
}

pub fn write_mc_string(out: &mut Vec<u8>, s: &str) {
    write_mc_varint(out, s.len() as i32);
    out.extend_from_slice(s.as_bytes());
}

pub fn read_mc_string(buf: &[u8], offset: &mut usize) -> Result<String> {
    let len = read_mc_varint(buf, offset)? as usize;
    if *offset + len > buf.len() {
        bail!("unexpected EOF reading MC string");
    }
    let s = std::str::from_utf8(&buf[*offset..*offset + len])?.to_string();
    *offset += len;
    Ok(s)
}

pub fn pack_block_pos(pos: BlockPos, encoding: PositionEncoding) -> i64 {
    let x = (pos.x as i64) & 0x3FFFFFF;
    let z = (pos.z as i64) & 0x3FFFFFF;
    let y = (pos.y as i64) & 0xFFF;
    match encoding {
        PositionEncoding::LegacyXzY => (x << 38) | (y << 26) | z,
        PositionEncoding::ModernXZY => (x << 38) | (z << 12) | y,
    }
}

pub fn unpack_block_pos(raw: i64, encoding: PositionEncoding) -> BlockPos {
    let sign_extend = |val: i64, bits: u32| -> i32 {
        let shift = 64 - bits;
        ((val << shift) >> shift) as i32
    };
    match encoding {
        PositionEncoding::LegacyXzY => {
            let x = sign_extend(raw >> 38, 26);
            let y = sign_extend((raw >> 26) & 0xFFF, 12);
            let z = sign_extend(raw & 0x3FFFFFF, 26);
            BlockPos::new(x, y, z)
        }
        PositionEncoding::ModernXZY => {
            let x = sign_extend(raw >> 38, 26);
            let z = sign_extend((raw >> 12) & 0x3FFFFFF, 26);
            let y = sign_extend(raw & 0xFFF, 12);
            BlockPos::new(x, y, z)
        }
    }
}

pub fn frame_mc_packet(
    packet_id: i32,
    body: &[u8],
    compression_threshold: Option<usize>,
) -> Result<Vec<u8>> {
    let mut inner = Vec::with_capacity(5 + body.len());
    write_mc_varint(&mut inner, packet_id);
    inner.extend_from_slice(body);

    let payload = match compression_threshold {
        None => inner,
        Some(thresh) => {
            let mut framed = Vec::new();
            if inner.len() >= thresh {
                write_mc_varint(&mut framed, inner.len() as i32);
                let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
                enc.write_all(&inner)?;
                let compressed = enc.finish()?;
                framed.extend_from_slice(&compressed);
            } else {
                write_mc_varint(&mut framed, 0);
                framed.extend_from_slice(&inner);
            }
            framed
        }
    };

    let mut out = Vec::with_capacity(5 + payload.len());
    write_mc_varint(&mut out, payload.len() as i32);
    out.extend_from_slice(&payload);
    Ok(out)
}

pub fn decode_mc_packet(
    raw_frame_body: &[u8],
    compression_threshold: Option<usize>,
) -> Result<(i32, Vec<u8>)> {
    let mut offset = 0usize;
    let uncompressed: Vec<u8>;
    let data: &[u8] = match compression_threshold {
        None => raw_frame_body,
        Some(_) => {
            let data_len = read_mc_varint(raw_frame_body, &mut offset)?;
            if data_len == 0 {
                &raw_frame_body[offset..]
            } else {
                let mut dec = ZlibDecoder::new(&raw_frame_body[offset..]);
                let mut buf = Vec::with_capacity(data_len as usize);
                dec.read_to_end(&mut buf)?;
                uncompressed = buf;
                &uncompressed
            }
        }
    };
    let mut id_off = 0usize;
    let packet_id = read_mc_varint(data, &mut id_off)?;
    Ok((packet_id, data[id_off..].to_vec()))
}

pub struct AesCfb8Cipher {
    inner: StatefulAesCfb8,
}

impl AesCfb8Cipher {
    pub fn new(shared_secret: &[u8; 16]) -> Result<Self> {
        Ok(Self {
            inner: StatefulAesCfb8::new(shared_secret)?,
        })
    }

    pub fn encrypt_in_place(&mut self, data: &mut [u8]) {
        self.inner.encrypt(data);
    }

    pub fn decrypt_in_place(&mut self, data: &mut [u8]) {
        self.inner.decrypt(data);
    }
}

/// Stateful AES-128-CFB8 encryptor/decryptor preserving running stream state across packets.
pub struct StatefulAesCfb8 {
    enc: Option<Encryptor<Aes128>>,
    dec: Option<Decryptor<Aes128>>,
}

impl StatefulAesCfb8 {
    pub fn new(key: &[u8; 16]) -> Result<Self> {
        Ok(Self {
            enc: Some(
                Encryptor::<Aes128>::new_from_slices(key, key)
                    .map_err(|_| anyhow::anyhow!("AES encryptor invalid key length"))?,
            ),
            dec: Some(
                Decryptor::<Aes128>::new_from_slices(key, key)
                    .map_err(|_| anyhow::anyhow!("AES decryptor invalid key length"))?,
            ),
        })
    }

    pub fn encrypt(&mut self, buf: &mut [u8]) {
        if let Some(enc) = self.enc.as_mut() {
            for chunk in buf.chunks_mut(1) {
                enc.encrypt_block_mut(chunk.into());
            }
        }
    }

    pub fn decrypt(&mut self, buf: &mut [u8]) {
        if let Some(dec) = self.dec.as_mut() {
            for chunk in buf.chunks_mut(1) {
                dec.decrypt_block_mut(chunk.into());
            }
        }
    }
}

// ============================================================================
// Complete Binary NBT Reader / Writer (Supports GZip / Zlib / Uncompressed)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum NbtTag {
    End,
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<i8>),
    String(String),
    List(u8, Vec<NbtTag>),
    Compound(BTreeMap<String, NbtTag>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl NbtTag {
    pub fn type_id(&self) -> u8 {
        match self {
            Self::End => 0,
            Self::Byte(_) => 1,
            Self::Short(_) => 2,
            Self::Int(_) => 3,
            Self::Long(_) => 4,
            Self::Float(_) => 5,
            Self::Double(_) => 6,
            Self::ByteArray(_) => 7,
            Self::String(_) => 8,
            Self::List(_, _) => 9,
            Self::Compound(_) => 10,
            Self::IntArray(_) => 11,
            Self::LongArray(_) => 12,
        }
    }

    pub fn as_compound(&self) -> Option<&BTreeMap<String, NbtTag>> {
        match self {
            Self::Compound(m) => Some(m),
            _ => None,
        }
    }

    pub fn as_i16(&self) -> Option<i16> {
        match self {
            Self::Short(v) => Some(*v),
            Self::Int(v) => Some(*v as i16),
            _ => None,
        }
    }

    pub fn as_i32(&self) -> Option<i32> {
        match self {
            Self::Int(v) => Some(*v),
            Self::Short(v) => Some(*v as i32),
            Self::Byte(v) => Some(*v as i32),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s),
            _ => None,
        }
    }
}

pub fn decode_nbt(raw: &[u8]) -> Result<(String, NbtTag)> {
    // Auto-detect GZip (0x1f 0x8b) or Zlib (0x78)
    let decompressed: Vec<u8>;
    let data: &[u8] = if raw.len() >= 2 && raw[0] == 0x1F && raw[1] == 0x8B {
        let mut gz = GzDecoder::new(raw);
        let mut out = Vec::new();
        gz.read_to_end(&mut out)?;
        decompressed = out;
        &decompressed
    } else if raw.len() >= 2 && raw[0] == 0x78 {
        let mut zl = ZlibDecoder::new(raw);
        let mut out = Vec::new();
        zl.read_to_end(&mut out)?;
        decompressed = out;
        &decompressed
    } else {
        raw
    };

    let mut cur = Cursor::new(data);
    let tag_id = read_u8(&mut cur)?;
    if tag_id == 0 {
        return Ok((String::new(), NbtTag::End));
    }
    let root_name = read_nbt_string(&mut cur)?;
    let root_tag = read_nbt_payload(&mut cur, tag_id)?;
    Ok((root_name, root_tag))
}

pub fn encode_nbt(root_name: &str, root: &NbtTag) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(root.type_id());
    if root.type_id() != 0 {
        write_nbt_string(&mut out, root_name);
        write_nbt_payload(&mut out, root);
    }
    out
}

fn read_u8(c: &mut Cursor<&[u8]>) -> Result<u8> {
    let mut b = [0u8; 1];
    c.read_exact(&mut b)?;
    Ok(b[0])
}
fn read_i16(c: &mut Cursor<&[u8]>) -> Result<i16> {
    let mut b = [0u8; 2];
    c.read_exact(&mut b)?;
    Ok(i16::from_be_bytes(b))
}
fn read_i32(c: &mut Cursor<&[u8]>) -> Result<i32> {
    let mut b = [0u8; 4];
    c.read_exact(&mut b)?;
    Ok(i32::from_be_bytes(b))
}
fn read_i64(c: &mut Cursor<&[u8]>) -> Result<i64> {
    let mut b = [0u8; 8];
    c.read_exact(&mut b)?;
    Ok(i64::from_be_bytes(b))
}
fn read_nbt_string(c: &mut Cursor<&[u8]>) -> Result<String> {
    let len = read_i16(c)? as u16 as usize;
    let mut buf = vec![0u8; len];
    c.read_exact(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).to_string())
}

fn read_nbt_payload(c: &mut Cursor<&[u8]>, tag_id: u8) -> Result<NbtTag> {
    match tag_id {
        0 => Ok(NbtTag::End),
        1 => Ok(NbtTag::Byte(read_u8(c)? as i8)),
        2 => Ok(NbtTag::Short(read_i16(c)?)),
        3 => Ok(NbtTag::Int(read_i32(c)?)),
        4 => Ok(NbtTag::Long(read_i64(c)?)),
        5 => Ok(NbtTag::Float(f32::from_bits(read_i32(c)? as u32))),
        6 => Ok(NbtTag::Double(f64::from_bits(read_i64(c)? as u64))),
        7 => {
            let len = read_i32(c)?.max(0) as usize;
            let mut out = Vec::with_capacity(len);
            for _ in 0..len {
                out.push(read_u8(c)? as i8);
            }
            Ok(NbtTag::ByteArray(out))
        }
        8 => Ok(NbtTag::String(read_nbt_string(c)?)),
        9 => {
            let elem_id = read_u8(c)?;
            let len = read_i32(c)?.max(0) as usize;
            let mut items = Vec::with_capacity(len);
            for _ in 0..len {
                items.push(read_nbt_payload(c, elem_id)?);
            }
            Ok(NbtTag::List(elem_id, items))
        }
        10 => {
            let mut map = BTreeMap::new();
            loop {
                let child_id = read_u8(c)?;
                if child_id == 0 {
                    break;
                }
                let name = read_nbt_string(c)?;
                let val = read_nbt_payload(c, child_id)?;
                map.insert(name, val);
            }
            Ok(NbtTag::Compound(map))
        }
        11 => {
            let len = read_i32(c)?.max(0) as usize;
            let mut out = Vec::with_capacity(len);
            for _ in 0..len {
                out.push(read_i32(c)?);
            }
            Ok(NbtTag::IntArray(out))
        }
        12 => {
            let len = read_i32(c)?.max(0) as usize;
            let mut out = Vec::with_capacity(len);
            for _ in 0..len {
                out.push(read_i64(c)?);
            }
            Ok(NbtTag::LongArray(out))
        }
        other => bail!("unknown NBT tag id {other}"),
    }
}

fn write_nbt_string(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u16).to_be_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn write_nbt_payload(out: &mut Vec<u8>, tag: &NbtTag) {
    match tag {
        NbtTag::End => {}
        NbtTag::Byte(v) => out.push(*v as u8),
        NbtTag::Short(v) => out.extend_from_slice(&v.to_be_bytes()),
        NbtTag::Int(v) => out.extend_from_slice(&v.to_be_bytes()),
        NbtTag::Long(v) => out.extend_from_slice(&v.to_be_bytes()),
        NbtTag::Float(v) => out.extend_from_slice(&v.to_be_bytes()),
        NbtTag::Double(v) => out.extend_from_slice(&v.to_be_bytes()),
        NbtTag::ByteArray(arr) => {
            out.extend_from_slice(&(arr.len() as i32).to_be_bytes());
            for &b in arr {
                out.push(b as u8);
            }
        }
        NbtTag::String(s) => write_nbt_string(out, s),
        NbtTag::List(elem_id, items) => {
            out.push(*elem_id);
            out.extend_from_slice(&(items.len() as i32).to_be_bytes());
            for item in items {
                write_nbt_payload(out, item);
            }
        }
        NbtTag::Compound(map) => {
            for (k, v) in map {
                out.push(v.type_id());
                write_nbt_string(out, k);
                write_nbt_payload(out, v);
            }
            out.push(0);
        }
        NbtTag::IntArray(arr) => {
            out.extend_from_slice(&(arr.len() as i32).to_be_bytes());
            for &v in arr {
                out.extend_from_slice(&v.to_be_bytes());
            }
        }
        NbtTag::LongArray(arr) => {
            out.extend_from_slice(&(arr.len() as i32).to_be_bytes());
            for &v in arr {
                out.extend_from_slice(&v.to_be_bytes());
            }
        }
    }
}

pub fn decode_network_nbt_at(raw: &[u8], off: &mut usize) -> Result<NbtTag> {
    if *off >= raw.len() {
        bail!("unexpected EOF reading network NBT tag type");
    }
    let mut cur = Cursor::new(&raw[*off..]);
    let tag_id = read_u8(&mut cur)?;
    if tag_id == 0 {
        *off += cur.position() as usize;
        return Ok(NbtTag::End);
    }
    let tag = read_nbt_payload(&mut cur, tag_id)?;
    *off += cur.position() as usize;
    Ok(tag)
}

pub fn nbt_to_plain_text(tag: &NbtTag) -> String {
    let mut out = String::new();
    append_nbt_text(tag, &mut out);
    out
}

fn append_nbt_text(tag: &NbtTag, out: &mut String) {
    match tag {
        NbtTag::String(s) => out.push_str(s),
        NbtTag::Compound(map) => {
            if let Some(txt) = map.get("text").and_then(|v| v.as_str()) {
                out.push_str(txt);
            } else if let Some(tr) = map.get("translate").and_then(|v| v.as_str()) {
                let args: Vec<String> = match map.get("with") {
                    Some(NbtTag::List(_, list)) => list.iter().map(nbt_to_plain_text).collect(),
                    _ => Vec::new(),
                };
                if tr == "chat.type.text" && args.len() >= 2 {
                    out.push('<');
                    out.push_str(&args[0]);
                    out.push_str("> ");
                    out.push_str(&args[1]);
                } else if tr == "commands.message.display.incoming" && args.len() >= 2 {
                    out.push_str(&args[0]);
                    out.push_str(" whispers: ");
                    out.push_str(&args[1]);
                } else if !args.is_empty() {
                    out.push_str(&args.join(" "));
                } else if let Some(fb) = map.get("fallback").and_then(|v| v.as_str()) {
                    out.push_str(fb);
                }
            }
            if let Some(NbtTag::List(_, extra)) = map.get("extra") {
                for child in extra {
                    append_nbt_text(child, out);
                }
            }
        }
        NbtTag::List(_, items) => {
            for child in items {
                append_nbt_text(child, out);
            }
        }
        _ => {}
    }
}

pub fn json_chat_to_plain_text(raw: &str) -> String {
    let trimmed = raw.trim();
    if !trimmed.starts_with('{') && !trimmed.starts_with('[') && !trimmed.starts_with('"') {
        return trimmed.to_string();
    }
    let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        return trimmed.to_string();
    };
    let mut out = String::new();
    append_json_chat(&val, &mut out);
    if out.trim().is_empty() {
        trimmed.to_string()
    } else {
        out
    }
}

fn append_json_chat(val: &serde_json::Value, out: &mut String) {
    match val {
        serde_json::Value::String(s) => out.push_str(s),
        serde_json::Value::Array(arr) => {
            for item in arr {
                append_json_chat(item, out);
            }
        }
        serde_json::Value::Object(map) => {
            if let Some(txt) = map.get("text").and_then(|v| v.as_str()) {
                out.push_str(txt);
            } else if let Some(tr) = map.get("translate").and_then(|v| v.as_str()) {
                let args: Vec<String> = map
                    .get("with")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .map(|item| {
                                let mut s = String::new();
                                append_json_chat(item, &mut s);
                                s
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if tr == "chat.type.text" && args.len() >= 2 {
                    out.push('<');
                    out.push_str(&args[0]);
                    out.push_str("> ");
                    out.push_str(&args[1]);
                } else if !args.is_empty() {
                    out.push_str(&args.join(" "));
                }
            }
            if let Some(extra) = map.get("extra").and_then(|v| v.as_array()) {
                for item in extra {
                    append_json_chat(item, out);
                }
            }
        }
        _ => {}
    }
}

