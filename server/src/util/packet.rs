use std::fmt::{Display, Formatter};
use std::net::SocketAddr;

use packets::framing::{FrameLen, frame_len, server_frame_len};
use packets::packets::Packet;
use packets::{DecodeError, parse_client_packet, parse_server_packet};

use crate::server::request_handler::is_time_request;
use crate::util::tick::get_tick;

const PACKET_ZC_NOTIFY_TIME: u16 = 0x007F;

pub fn chain_packets(packets: Vec<&dyn Packet>) -> Vec<u8> {
    let mut res: Vec<u8> = Vec::new();
    for packet in packets {
        res = res.iter().cloned().chain(packet.raw().iter().cloned()).collect();
    }
    res
}

#[allow(dead_code)]
pub fn chain_packets_raws(packets_raw: Vec<&Vec<u8>>) -> Vec<u8> {
    let mut res: Vec<u8> = Vec::new();
    for raw in packets_raw {
        res = res.iter().cloned().chain(raw.iter().cloned()).collect();
    }
    res
}

pub fn chain_packets_raws_by_value(packets_raw: Vec<Vec<u8>>) -> Vec<u8> {
    let mut res: Vec<u8> = Vec::new();
    for raw in packets_raw {
        res = res.iter().cloned().chain(raw).collect();
    }
    res
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum PacketDirection {
    Forward,
    Backward,
}

impl Display for PacketDirection {
    fn fmt(&self, f: &mut Formatter) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}

pub fn debug_packets_from_vec(outgoing: Option<&SocketAddr>, direction: PacketDirection, bytes: &Vec<u8>, name: &Option<String>) {
    let mut buffer = [0_u8; 20048];
    if bytes.len() < 2 {
        return;
    }
    if bytes.len() > buffer.len() {
        panic!("Bulk of packet is greater {} than buffer {}", bytes.len(), buffer.len());
    }
    for (i, byte) in bytes.iter().enumerate() {
        if i >= buffer.len() {
            break;
        }
        buffer[i] = *byte;
    }
    if bytes.len() >= buffer.len() {
        panic!(
            "Can't debug packet {:02X?}\n from bulk packets {:02X?}",
            buffer,
            bytes.as_slice()
        )
    }
    debug_packets(outgoing, direction, &buffer, bytes.len(), name);
}
pub fn debug_packets(outgoing: Option<&SocketAddr>, direction: PacketDirection, buffer: &[u8], bytes_read: usize, name: &Option<String>) {
    let (frame_len_of, parse): (fn(&[u8]) -> FrameLen, fn(&[u8]) -> Result<Box<dyn Packet>, DecodeError>) = match direction {
        PacketDirection::Forward => (frame_len, parse_client_packet),
        PacketDirection::Backward => (server_frame_len, parse_server_packet),
    };
    let mut offset = 0;
    while offset < bytes_read {
        let pending = &buffer[offset..bytes_read];
        let FrameLen::Known(len) = frame_len_of(pending) else {
            break;
        };
        let frame = &pending[..len.min(pending.len())];
        match parse(frame) {
            Ok(packet) => print_packet(name, outgoing, direction, &packet),
            Err(error) => {
                debug!("Cannot decode packet {:02X?}: {error:?}", frame);
                break;
            }
        }
        offset += frame.len();
    }
}

pub fn print_packet(name: &Option<String>, outgoing: Option<&SocketAddr>, direction: PacketDirection, packet: &Box<dyn Packet>) {
    if !is_time_request(packet.as_ref()) && packet.id() != PACKET_ZC_NOTIFY_TIME {
        println!("\n----------------------------Start Packet----------------------------");
        if let Some(outgoing) = outgoing {
            info!(
                "{} {} {}",
                name.as_ref().cloned().unwrap_or("server".to_string()),
                if direction == PacketDirection::Backward { "<" } else { ">" },
                outgoing
            );
        } else {
            info!(
                "{} {} Client",
                name.as_ref().cloned().unwrap_or("".to_string()),
                if direction == PacketDirection::Backward { "<" } else { ">" }
            );
        }
        packet.display();
        packet.pretty_debug();
        info!("{:02X?}", packet.raw());
        println!("----------------------------End Packet----------------------------\n");
    }
}

/**
 Packets are buffered by session and flushed to the TCP Socket after a short delay.
 It allows to "send" packets from anywhere from the code, in the end packets will be send by batch and not one by one.
*/
pub struct PacketsBuffer {
    session_id: u32,
    max_capacity: usize,
    created_at: u128,
    data: Vec<u8>,
}

impl PacketsBuffer {
    pub fn new(session_id: u32, max_capacity: usize) -> Self {
        Self {
            session_id,
            max_capacity,
            created_at: get_tick(),
            data: Vec::with_capacity(2048),
        }
    }

    pub fn push(&mut self, new_data: &[u8]) {
        self.data.extend_from_slice(new_data);
    }

    pub fn should_flush(&self) -> bool {
        get_tick() - self.created_at > 20
    }

    pub fn can_contain(&self, len: usize) -> bool {
        self.data.len() + len <= self.max_capacity
    }

    pub fn data(&self) -> &Vec<u8> {
        &self.data
    }

    pub fn session_id(&self) -> u32 {
        self.session_id
    }
}
