#![allow(dead_code)]

use packets::{DecodeError, Dir, PACKETS, PacketInfo, parse_client_packet, parse_server_packet};
use packets::packets::Packet;

pub fn synthetic(id: [u8; 2], len: usize, variable: bool) -> Vec<u8> {
    let mut buf: Vec<u8> = (0..len).map(|i| ((i * 31 + 7) & 0xff) as u8).collect();
    buf[0] = id[0];
    buf[1] = id[1];
    if variable && len >= 4 {
        buf[2] = (len & 0xff) as u8;
        buf[3] = (len >> 8) as u8;
    }
    buf
}

pub fn parse_in(dir: Dir, buf: &[u8]) -> Result<Box<dyn Packet>, DecodeError> {
    match dir {
        Dir::ClientToServer => parse_client_packet(buf),
        Dir::ServerToClient => parse_server_packet(buf),
        Dir::Both => unreachable!("pick one direction"),
    }
}

pub fn directions(info: &PacketInfo) -> Vec<Dir> {
    match info.dir {
        Dir::Both => vec![Dir::ClientToServer, Dir::ServerToClient],
        dir => vec![dir],
    }
}

pub fn find(name: &str) -> &'static PacketInfo {
    PACKETS.iter().find(|info| info.name == name).unwrap_or_else(|| panic!("{name} is not in PACKETS"))
}

pub fn fnv1a64(data: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in data {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}
