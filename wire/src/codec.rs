use std::io::Cursor;
use thiserror::Error;

pub const MAX_FRAME_LEN: usize = 16 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum WireCodecError {
    #[error("unexpected EOF while decoding wire message")]
    UnexpectedEof,
    #[error("varint exceeds 5 bytes")]
    VarIntTooLong,
    #[error("invalid UTF-8 string")]
    InvalidUtf8,
    #[error("invalid enum discriminant {0} for {1}")]
    InvalidEnum(u32, &'static str),
    #[error("unknown wire opcode 0x{0:04x}")]
    UnknownOpcode(u16),
    #[error("frame length {0} exceeds maximum {MAX_FRAME_LEN}")]
    FrameTooLarge(usize),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

pub type WireResult<T> = Result<T, WireCodecError>;

#[derive(Debug, Default, Clone)]
pub struct WireWriter {
    buf: Vec<u8>,
}

impl WireWriter {
    pub fn new() -> Self {
        Self { buf: Vec::with_capacity(256) }
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.buf
    }

    pub fn write_u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    pub fn write_bool(&mut self, v: bool) {
        self.write_u8(if v { 1 } else { 0 });
    }

    pub fn write_u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    pub fn write_i16(&mut self, v: i16) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    pub fn write_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    pub fn write_i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    pub fn write_u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    pub fn write_i64(&mut self, v: i64) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    pub fn write_f32(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    pub fn write_f64(&mut self, v: f64) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    pub fn write_varint(&mut self, value: i32) {
        let mut v = value as u32;
        loop {
            if (v & !0x7F) == 0 {
                self.buf.push(v as u8);
                return;
            }
            self.buf.push(((v & 0x7F) as u8) | 0x80);
            v >>= 7;
        }
    }

    pub fn write_bytes(&mut self, data: &[u8]) {
        self.write_varint(data.len() as i32);
        self.buf.extend_from_slice(data);
    }

    pub fn write_string(&mut self, s: &str) {
        self.write_bytes(s.as_bytes());
    }

    pub fn write_opt_string(&mut self, s: Option<&str>) {
        match s {
            Some(val) => {
                self.write_bool(true);
                self.write_string(val);
            }
            None => self.write_bool(false),
        }
    }
}

pub struct WireReader<'a> {
    cursor: Cursor<&'a [u8]>,
}

impl<'a> WireReader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { cursor: Cursor::new(bytes) }
    }

    pub fn remaining(&self) -> usize {
        let pos = self.cursor.position() as usize;
        self.cursor.get_ref().len().saturating_sub(pos)
    }

    fn read_exact_bytes(&mut self, len: usize) -> WireResult<&'a [u8]> {
        let pos = self.cursor.position() as usize;
        let slice = *self.cursor.get_ref();
        if pos + len > slice.len() {
            return Err(WireCodecError::UnexpectedEof);
        }
        self.cursor.set_position((pos + len) as u64);
        Ok(&slice[pos..pos + len])
    }

    pub fn read_u8(&mut self) -> WireResult<u8> {
        Ok(self.read_exact_bytes(1)?[0])
    }

    pub fn read_bool(&mut self) -> WireResult<bool> {
        Ok(self.read_u8()? != 0)
    }

    pub fn read_u16(&mut self) -> WireResult<u16> {
        let b = self.read_exact_bytes(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    pub fn read_i16(&mut self) -> WireResult<i16> {
        let b = self.read_exact_bytes(2)?;
        Ok(i16::from_be_bytes([b[0], b[1]]))
    }

    pub fn read_u32(&mut self) -> WireResult<u32> {
        let b = self.read_exact_bytes(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn read_i32(&mut self) -> WireResult<i32> {
        let b = self.read_exact_bytes(4)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn read_u64(&mut self) -> WireResult<u64> {
        let b = self.read_exact_bytes(8)?;
        Ok(u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }

    pub fn read_i64(&mut self) -> WireResult<i64> {
        let b = self.read_exact_bytes(8)?;
        Ok(i64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }

    pub fn read_f32(&mut self) -> WireResult<f32> {
        let b = self.read_exact_bytes(4)?;
        Ok(f32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn read_f64(&mut self) -> WireResult<f64> {
        let b = self.read_exact_bytes(8)?;
        Ok(f64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }

    pub fn read_varint(&mut self) -> WireResult<i32> {
        let mut num_read = 0u32;
        let mut result = 0u32;
        loop {
            let byte = self.read_u8()?;
            let value = (byte & 0x7F) as u32;
            result |= value << (7 * num_read);
            num_read += 1;
            if (byte & 0x80) == 0 {
                break;
            }
            if num_read >= 5 {
                return Err(WireCodecError::VarIntTooLong);
            }
        }
        Ok(result as i32)
    }

    pub fn read_bytes(&mut self) -> WireResult<Vec<u8>> {
        let len = self.read_varint()?;
        if len < 0 || (len as usize) > MAX_FRAME_LEN {
            return Err(WireCodecError::FrameTooLarge(len.max(0) as usize));
        }
        Ok(self.read_exact_bytes(len as usize)?.to_vec())
    }

    pub fn read_string(&mut self) -> WireResult<String> {
        let bytes = self.read_bytes()?;
        String::from_utf8(bytes).map_err(|_| WireCodecError::InvalidUtf8)
    }

    pub fn read_opt_string(&mut self) -> WireResult<Option<String>> {
        if self.read_bool()? {
            Ok(Some(self.read_string()?))
        } else {
            Ok(None)
        }
    }
}

pub fn frame_message(opcode: u16, payload: &[u8]) -> WireResult<Vec<u8>> {
    let total_len = 2usize + payload.len();
    if total_len > MAX_FRAME_LEN {
        return Err(WireCodecError::FrameTooLarge(total_len));
    }
    let mut out = Vec::with_capacity(4 + total_len);
    out.extend_from_slice(&(total_len as u32).to_be_bytes());
    out.extend_from_slice(&opcode.to_be_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

#[cfg(feature = "tokio-io")]
pub async fn write_async_frame<W: tokio::io::AsyncWriteExt + Unpin>(
    writer: &mut W,
    opcode: u16,
    payload: &[u8],
) -> WireResult<()> {
    let frame = frame_message(opcode, payload)?;
    writer.write_all(&frame).await?;
    writer.flush().await?;
    Ok(())
}

#[cfg(feature = "tokio-io")]
pub async fn read_async_frame<R: tokio::io::AsyncReadExt + Unpin>(
    reader: &mut R,
) -> WireResult<(u16, Vec<u8>)> {
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf).await?;
    let total_len = u32::from_be_bytes(len_buf) as usize;
    if total_len < 2 || total_len > MAX_FRAME_LEN {
        return Err(WireCodecError::FrameTooLarge(total_len));
    }
    let mut frame_buf = vec![0u8; total_len];
    reader.read_exact(&mut frame_buf).await?;
    let opcode = u16::from_be_bytes([frame_buf[0], frame_buf[1]]);
    Ok((opcode, frame_buf[2..].to_vec()))
}
