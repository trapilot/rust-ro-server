use std::fmt;

use crate::packets::Packet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    Truncated,
    UnknownId(u16),
    BadLength,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Truncated => write!(f, "packet is shorter than its layout"),
            DecodeError::UnknownId(id) => write!(f, "unknown packet id 0x{id:04x}"),
            DecodeError::BadLength => write!(f, "packet length does not fit its layout"),
        }
    }
}

impl std::error::Error for DecodeError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PacketLen {
    Fixed(usize),
    Variable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    ClientToServer,
    ServerToClient,
    Both,
}

#[derive(Clone, Copy)]
pub struct PacketInfo {
    pub name: &'static str,
    pub id: u16,
    pub dir: Dir,
    pub len: PacketLen,
    pub new: fn() -> Box<dyn Packet>,
}

pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

macro_rules! le_reader {
    ($($name:ident => $ty:ty),* $(,)?) => {
        $(
            pub fn $name(&mut self) -> Result<$ty, DecodeError> {
                let bytes = self.bytes(std::mem::size_of::<$ty>())?;
                Ok(<$ty>::from_le_bytes(bytes.try_into().map_err(|_| DecodeError::Truncated)?))
            }
        )*
    };
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    pub fn pos(&self) -> usize {
        self.pos
    }

    pub fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    le_reader! {
        u8 => u8,
        i8 => i8,
        u16 => u16,
        i16 => i16,
        u32 => u32,
        i32 => i32,
        u64 => u64,
        i64 => i64,
    }

    pub fn bool(&mut self) -> Result<bool, DecodeError> {
        Ok(self.u8()? == 1)
    }

    pub fn bytes(&mut self, len: usize) -> Result<&'a [u8], DecodeError> {
        let end = self.pos.checked_add(len).ok_or(DecodeError::Truncated)?;
        let bytes = self.buf.get(self.pos..end).ok_or(DecodeError::Truncated)?;
        self.pos = end;
        Ok(bytes)
    }

    pub fn array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let mut out = [0u8; N];
        out.copy_from_slice(self.bytes(N)?);
        Ok(out)
    }

    pub fn rest(&mut self) -> &'a [u8] {
        let rest = &self.buf[self.pos..];
        self.pos = self.buf.len();
        rest
    }

    pub fn sub(&mut self, len: usize) -> Result<Reader<'a>, DecodeError> {
        Ok(Reader::new(self.bytes(len)?))
    }

    pub fn consumed(&self) -> &'a [u8] {
        &self.buf[..self.pos]
    }

    pub fn string_rest(&mut self) -> Result<String, DecodeError> {
        let rest = self.rest();
        let (_, body) = rest.split_last().ok_or(DecodeError::Truncated)?;
        Ok(String::from_utf8_lossy(body).to_string())
    }

    pub fn item_count(&self, item_len: usize) -> Result<usize, DecodeError> {
        if item_len == 0 {
            return Err(DecodeError::BadLength);
        }
        Ok(self.remaining() / item_len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_never_reads_past_the_end() {
        let mut reader = Reader::new(&[1, 2, 3]);
        assert_eq!(reader.u16(), Ok(0x0201));
        assert_eq!(reader.u16(), Err(DecodeError::Truncated));
        assert_eq!(reader.u8(), Ok(3));
        assert_eq!(reader.bytes(usize::MAX), Err(DecodeError::Truncated));
    }

    #[test]
    fn string_drops_last_byte_and_rejects_empty_rest() {
        assert_eq!(Reader::new(b"hi\0").string_rest().as_deref(), Ok("hi"));
        assert_eq!(Reader::new(b"").string_rest(), Err(DecodeError::Truncated));
    }

    #[test]
    fn item_count_rejects_zero_sized_items() {
        assert_eq!(Reader::new(&[0; 9]).item_count(4), Ok(2));
        assert_eq!(Reader::new(&[0; 9]).item_count(0), Err(DecodeError::BadLength));
    }
}
