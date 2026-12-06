use anyhow::{bail, Context, Result};
use reqwest::Client;

/// Pure-Rust FIPS 180-4 SHA-1 implementation for Mojang server hash computation.
#[derive(Clone)]
pub struct Sha1State {
    h: [u32; 5],
    buf: [u8; 64],
    buf_len: usize,
    total_bits: u64,
}

impl Default for Sha1State {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha1State {
    pub fn new() -> Self {
        Self {
            h: [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0],
            buf: [0u8; 64],
            buf_len: 0,
            total_bits: 0,
        }
    }

    pub fn update(&mut self, data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64) * 8);
        let mut idx = 0;
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            idx += take;
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while idx + 64 <= data.len() {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[idx..idx + 64]);
            self.compress(&block);
            idx += 64;
        }
        if idx < data.len() {
            let rem = data.len() - idx;
            self.buf[..rem].copy_from_slice(&data[idx..]);
            self.buf_len = rem;
        }
    }

    pub fn finalize(mut self) -> [u8; 20] {
        let bit_len = self.total_bits;
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            for b in &mut self.buf[self.buf_len..64] {
                *b = 0;
            }
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        for b in &mut self.buf[self.buf_len..56] {
            *b = 0;
        }
        self.buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buf;
        self.compress(&block);

        let mut out = [0u8; 20];
        for (i, w) in self.h.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = self.h;
        for (t, &wt) in w.iter().enumerate() {
            let (f, k) = match t {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wt);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        self.h[0] = self.h[0].wrapping_add(a);
        self.h[1] = self.h[1].wrapping_add(b);
        self.h[2] = self.h[2].wrapping_add(c);
        self.h[3] = self.h[3].wrapping_add(d);
        self.h[4] = self.h[4].wrapping_add(e);
    }
}

/// Formats a 20-byte big-endian SHA-1 digest using Mojang's signed two's-complement hex convention.
pub fn format_mc_sha1_digest(mut digest: [u8; 20]) -> String {
    let negative = (digest[0] & 0x80) != 0;
    if negative {
        let mut carry = 1u16;
        for i in (0..20).rev() {
            let v = (!digest[i]) as u16 + carry;
            digest[i] = (v & 0xFF) as u8;
            carry = v >> 8;
        }
    }
    let raw_hex = hex::encode(digest);
    let trimmed = raw_hex.trim_start_matches('0');
    let body = if trimmed.is_empty() { "0" } else { trimmed };
    if negative {
        format!("-{body}")
    } else {
        body.to_string()
    }
}

/// Computes Mojang's session server hash: sha1(server_id || shared_secret || server_public_key_der).
pub fn minecraft_sha1_hexdigest(
    server_id: &str,
    shared_secret: &[u8],
    public_key_der: &[u8],
) -> String {
    let mut sha = Sha1State::new();
    sha.update(server_id.as_bytes());
    sha.update(shared_secret);
    sha.update(public_key_der);
    format_mc_sha1_digest(sha.finalize())
}

fn read_der_len(buf: &[u8], off: &mut usize) -> Result<usize> {
    if *off >= buf.len() {
        bail!("DER truncated length");
    }
    let first = buf[*off];
    *off += 1;
    if (first & 0x80) == 0 {
        return Ok(first as usize);
    }
    let count = (first & 0x7F) as usize;
    if count == 0 || count > 4 || *off + count > buf.len() {
        bail!("invalid DER multi-byte length");
    }
    let mut len = 0usize;
    for _ in 0..count {
        len = (len << 8) | (buf[*off] as usize);
        *off += 1;
    }
    Ok(len)
}

fn read_der_tlv<'a>(buf: &'a [u8], off: &mut usize, expected_tag: u8) -> Result<&'a [u8]> {
    if *off >= buf.len() {
        bail!("unexpected EOF expecting DER tag 0x{expected_tag:02x}");
    }
    let tag = buf[*off];
    if tag != expected_tag {
        bail!("expected DER tag 0x{expected_tag:02x}, got 0x{tag:02x}");
    }
    *off += 1;
    let len = read_der_len(buf, off)?;
    if *off + len > buf.len() {
        bail!("DER value length exceeds buffer");
    }
    let slice = &buf[*off..*off + len];
    *off += len;
    Ok(slice)
}

/// Parses an X.509 SubjectPublicKeyInfo (DER) RSA public key into big-endian (modulus, exponent).
pub fn parse_spki_rsa_public_key(der: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut top_off = 0usize;
    let spki = read_der_tlv(der, &mut top_off, 0x30)?;
    let mut spki_off = 0usize;
    let _alg_id = read_der_tlv(spki, &mut spki_off, 0x30)?;
    let bit_str = read_der_tlv(spki, &mut spki_off, 0x03)?;
    if bit_str.is_empty() {
        bail!("empty BIT STRING in SPKI");
    }
    // First byte of DER BIT STRING is unused bits count (must be 0)
    let rsa_der = &bit_str[1..];
    let mut rsa_off = 0usize;
    let rsa_seq = read_der_tlv(rsa_der, &mut rsa_off, 0x30)?;
    let mut elem_off = 0usize;
    let mod_bytes = read_der_tlv(rsa_seq, &mut elem_off, 0x02)?;
    let exp_bytes = read_der_tlv(rsa_seq, &mut elem_off, 0x02)?;
    let trim_leading = |b: &[u8]| -> Vec<u8> {
        let stripped: &[u8] = match b.iter().position(|&x| x != 0) {
            Some(i) => &b[i..],
            None => &[0u8],
        };
        stripped.to_vec()
    };
    Ok((trim_leading(mod_bytes), trim_leading(exp_bytes)))
}

/// Encrypts `payload` using RSA PKCS#1 v1.5 block type 2 against big-endian `(modulus_be, exponent_be)`.
pub fn encrypt_rsa_pkcs1_v15(
    modulus_be: &[u8],
    exponent_be: &[u8],
    payload: &[u8],
    pad_seed: &[u8],
) -> Result<Vec<u8>> {
    let k = modulus_be.len();
    if k < payload.len() + 11 {
        bail!("RSA modulus too short ({k} bytes) for {} byte payload", payload.len());
    }
    let ps_len = k - payload.len() - 3;
    let mut em = Vec::with_capacity(k);
    em.push(0x00);
    em.push(0x02);
    for i in 0..ps_len {
        let mut b = if !pad_seed.is_empty() {
            pad_seed[i % pad_seed.len()] ^ ((i as u8).wrapping_mul(31).wrapping_add(7))
        } else {
            ((i as u8).wrapping_mul(73)).wrapping_add(0x3D)
        };
        if b == 0 {
            b = 0x5A;
        }
        em.push(b);
    }
    em.push(0x00);
    em.extend_from_slice(payload);

    let out = mod_pow_be(&em, exponent_be, modulus_be);
    if out.len() < k {
        let mut padded = vec![0u8; k - out.len()];
        padded.extend_from_slice(&out);
        Ok(padded)
    } else {
        Ok(out)
    }
}

/// Async HTTP POST to Mojang session server (`{session_base_url}/session/minecraft/join`).
pub async fn join_mojang_session(
    session_base_url: &str,
    access_token: &str,
    selected_profile_uuid_nodash: &str,
    server_hash: &str,
) -> Result<()> {
    let base = session_base_url.trim_end_matches('/');
    let url = format!("{base}/session/minecraft/join");
    let client = Client::new();
    let resp = client
        .post(&url)
        .json(&serde_json::json!({
            "accessToken": access_token,
            "selectedProfile": selected_profile_uuid_nodash,
            "serverId": server_hash,
        }))
        .send()
        .await
        .context("failed calling Mojang sessionserver join")?;
    if !resp.status().is_success() {
        let code = resp.status();
        let txt = resp.text().await.unwrap_or_default();
        bail!("sessionserver join failed ({code}): {txt}");
    }
    Ok(())
}

// ============================================================================
// Minimal big-unsigned arithmetic (base-2^32 limbs, little-endian) for RSA
// ============================================================================

fn be_to_limbs(be: &[u8]) -> Vec<u32> {
    let mut out = Vec::with_capacity(be.len().div_ceil(4));
    let mut i = be.len();
    while i > 0 {
        let start = i.saturating_sub(4);
        let mut arr = [0u8; 4];
        let slice = &be[start..i];
        arr[4 - slice.len()..].copy_from_slice(slice);
        out.push(u32::from_be_bytes(arr));
        i = start;
    }
    trim_limbs(&mut out);
    out
}

fn limbs_to_be(limbs: &[u32]) -> Vec<u8> {
    if limbs.is_empty() {
        return vec![0];
    }
    let mut out = Vec::with_capacity(limbs.len() * 4);
    for &w in limbs.iter().rev() {
        out.extend_from_slice(&w.to_be_bytes());
    }
    match out.iter().position(|&b| b != 0) {
        Some(pos) => out[pos..].to_vec(),
        None => vec![0],
    }
}

fn trim_limbs(v: &mut Vec<u32>) {
    while v.last() == Some(&0) {
        v.pop();
    }
}

fn cmp_limbs(a: &[u32], b: &[u32]) -> std::cmp::Ordering {
    if a.len() != b.len() {
        return a.len().cmp(&b.len());
    }
    for i in (0..a.len()).rev() {
        if a[i] != b[i] {
            return a[i].cmp(&b[i]);
        }
    }
    std::cmp::Ordering::Equal
}

fn sub_limbs(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len());
    let mut borrow: i64 = 0;
    for i in 0..a.len() {
        let ai = a[i] as i64;
        let bi = *b.get(i).unwrap_or(&0) as i64;
        let mut diff = ai - bi - borrow;
        if diff < 0 {
            diff += 1i64 << 32;
            borrow = 1;
        } else {
            borrow = 0;
        }
        out.push(diff as u32);
    }
    trim_limbs(&mut out);
    out
}

fn mul_limbs(a: &[u32], b: &[u32]) -> Vec<u32> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let mut res = vec![0u32; a.len() + b.len()];
    for (i, &ai) in a.iter().enumerate() {
        let mut carry: u64 = 0;
        for (j, &bj) in b.iter().enumerate() {
            let cur = res[i + j] as u64 + (ai as u64) * (bj as u64) + carry;
            res[i + j] = (cur & 0xFFFFFFFF) as u32;
            carry = cur >> 32;
        }
        res[i + b.len()] = (res[i + b.len()] as u64 + carry) as u32;
    }
    trim_limbs(&mut res);
    res
}

fn mod_limbs(x: &[u32], m: &[u32]) -> Vec<u32> {
    if m.is_empty() {
        return Vec::new();
    }
    let mut rem: Vec<u32> = Vec::with_capacity(m.len() + 1);
    for &limb in x.iter().rev() {
        for bit in (0..32).rev() {
            // rem <<= 1; set LSB from bit
            let mut carry = (limb >> bit) & 1;
            for w in &mut rem {
                let next_carry = (*w >> 31) & 1;
                *w = (*w << 1) | carry;
                carry = next_carry;
            }
            if carry != 0 {
                rem.push(carry);
            }
            if cmp_limbs(&rem, m) != std::cmp::Ordering::Less {
                rem = sub_limbs(&rem, m);
            }
        }
    }
    trim_limbs(&mut rem);
    rem
}

pub fn mod_pow_be(base_be: &[u8], exp_be: &[u8], mod_be: &[u8]) -> Vec<u8> {
    let m = be_to_limbs(mod_be);
    if m.is_empty() {
        return vec![0];
    }
    let mut base = mod_limbs(&be_to_limbs(base_be), &m);
    let mut result = vec![1u32];
    for &byte in exp_be.iter().rev() {
        for bit in 0..8 {
            if ((byte >> bit) & 1) != 0 {
                result = mod_limbs(&mul_limbs(&result, &base), &m);
            }
            base = mod_limbs(&mul_limbs(&base, &base), &m);
        }
    }
    limbs_to_be(&result)
}
