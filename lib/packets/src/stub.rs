use crate::codec::{DecodeError, PacketInfo, PacketLen};
use crate::packets::Packet;

pub const PACKETVER: u32 = 0;

pub static PACKETS: &[PacketInfo] = &[];

pub fn parse_client_packet(_buf: &[u8]) -> Result<Box<dyn Packet>, DecodeError> {
    todo!("parse_client_packet")
}

pub fn parse_server_packet(_buf: &[u8]) -> Result<Box<dyn Packet>, DecodeError> {
    todo!("parse_server_packet")
}

pub fn client_packet_len(_id: u16) -> Option<PacketLen> {
    todo!("client_packet_len")
}

pub fn server_packet_len(_id: u16) -> Option<PacketLen> {
    todo!("server_packet_len")
}
