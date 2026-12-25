use crate::codec::DecodeError;
use crate::packets::Packet;

pub const PACKETVER: u32 = 20120307;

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

pub static PACKETS: &[PacketInfo] = &[];

pub fn parse_client_packet(_buf: &[u8]) -> Result<Box<dyn Packet>, DecodeError> {
    todo!("generated parser")
}

pub fn parse_server_packet(_buf: &[u8]) -> Result<Box<dyn Packet>, DecodeError> {
    todo!("generated parser")
}

pub fn client_packet_len(_id: u16) -> Option<PacketLen> {
    todo!("generated length table")
}

pub fn server_packet_len(_id: u16) -> Option<PacketLen> {
    todo!("generated length table")
}
