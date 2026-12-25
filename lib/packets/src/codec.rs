use crate::packets::Packet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    Truncated,
    UnknownId(u16),
    BadLength,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    ClientToServer,
    ServerToClient,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PacketLen {
    Fixed(usize),
    Variable,
}

pub struct PacketInfo {
    pub name: &'static str,
    pub id: u16,
    pub dir: Direction,
    pub len: PacketLen,
    pub new: fn() -> Box<dyn Packet>,
}

pub trait LeValue: Copy {
    const SIZE: usize;
    fn read(bytes: &[u8]) -> Self;
    fn write(self, out: &mut Vec<u8>);
}

macro_rules! le_value {
    ($($ty:ty),*) => {$(
        impl LeValue for $ty {
            const SIZE: usize = std::mem::size_of::<$ty>();
            fn read(bytes: &[u8]) -> Self {
                let mut raw = [0u8; std::mem::size_of::<$ty>()];
                raw.copy_from_slice(&bytes[..Self::SIZE]);
                <$ty>::from_le_bytes(raw)
            }
            fn write(self, out: &mut Vec<u8>) {
                out.extend_from_slice(&self.to_le_bytes());
            }
        }
    )*};
}

le_value!(u8, i8, u16, i16, u32, i32, u64, i64);

pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

macro_rules! reader_value {
    ($($name:ident: $ty:ty),*) => {$(
        pub fn $name(&mut self) -> Result<$ty, DecodeError> {
            self.value::<$ty>()
        }
    )*};
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Reader { buf, pos: 0 }
    }

    pub fn pos(&self) -> usize {
        self.pos
    }

    pub fn take(&mut self, len: usize) -> Result<&'a [u8], DecodeError> {
        let end = self.pos.checked_add(len).ok_or(DecodeError::BadLength)?;
        let bytes = self.buf.get(self.pos..end).ok_or(DecodeError::Truncated)?;
        self.pos = end;
        Ok(bytes)
    }

    pub fn value<T: LeValue>(&mut self) -> Result<T, DecodeError> {
        Ok(T::read(self.take(T::SIZE)?))
    }

    reader_value!(u8: u8, i8: i8, u16: u16, i16: i16, u32: u32, i32: i32, u64: u64, i64: i64);

    pub fn bool(&mut self) -> Result<bool, DecodeError> {
        Ok(self.u8()? == 1)
    }

    pub fn array<T: LeValue + Default, const N: usize>(&mut self) -> Result<[T; N], DecodeError> {
        let bytes = self.take(N * T::SIZE)?;
        let mut out = [T::default(); N];
        for (slot, chunk) in out.iter_mut().zip(bytes.chunks_exact(T::SIZE)) {
            *slot = T::read(chunk);
        }
        Ok(out)
    }

    pub fn chars<const N: usize>(&mut self) -> Result<[char; N], DecodeError> {
        let bytes = self.take(N)?;
        let mut out = ['\0'; N];
        for (slot, byte) in out.iter_mut().zip(bytes) {
            *slot = *byte as char;
        }
        Ok(out)
    }

    pub fn rest_values<T: LeValue>(&mut self) -> Result<Vec<T>, DecodeError> {
        let rest = self.buf.get(self.pos..).ok_or(DecodeError::Truncated)?;
        let values = rest.chunks_exact(T::SIZE).map(T::read).collect();
        self.pos = self.buf.len();
        Ok(values)
    }

    pub fn rest_bytes(&mut self) -> Result<Vec<u8>, DecodeError> {
        let rest = self.buf.get(self.pos..).ok_or(DecodeError::Truncated)?.to_vec();
        self.pos = self.buf.len();
        Ok(rest)
    }

    pub fn string_rest(&mut self) -> Result<String, DecodeError> {
        let len = self.buf.len();
        if self.pos > len {
            return Err(DecodeError::Truncated);
        }
        let end = len.saturating_sub(1).max(self.pos);
        let text = String::from_utf8_lossy(&self.buf[self.pos..end]).to_string();
        self.pos = len;
        Ok(text)
    }

    pub fn element_count(&self, element_len: usize) -> Result<usize, DecodeError> {
        if element_len == 0 || self.buf.len() < self.pos {
            return Err(DecodeError::BadLength);
        }
        Ok((self.buf.len() - self.pos) / element_len)
    }
}

pub fn put<T: LeValue>(out: &mut Vec<u8>, value: T) {
    value.write(out);
}

pub fn put_array<T: LeValue, const N: usize>(out: &mut Vec<u8>, values: &[T; N]) {
    for value in values {
        value.write(out);
    }
}

pub fn put_chars<const N: usize>(out: &mut Vec<u8>, chars: &[char; N]) {
    out.extend(chars.iter().map(|c| *c as u8));
}

pub fn finish_length_prefixed(out: &mut [u8]) -> usize {
    let len = out.len();
    debug_assert!(len <= u16::MAX as usize);
    out[2..4].copy_from_slice(&(len as u16).to_le_bytes());
    len
}
