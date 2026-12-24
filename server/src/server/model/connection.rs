use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use configuration::configuration::NetLimits;
use packets::framing::{FrameLen, frame_len};
use packets::packets::Packet;
use packets::packets_parser::parse;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameOutcome {
    Continue,
    Close,
}

pub(crate) struct Drained {
    pub packets: Vec<Box<dyn Packet>>,
    pub outcome: FrameOutcome,
    pub dropped_unknown_bytes: usize,
}

pub(crate) fn drain_frames(buf: &mut Vec<u8>, packetver: u32, limits: &NetLimits) -> (Vec<Box<dyn Packet>>, FrameOutcome) {
    let drained = drain_frames_reporting(buf, packetver, limits);
    (drained.packets, drained.outcome)
}

pub(crate) fn drain_frames_reporting(buf: &mut Vec<u8>, packetver: u32, limits: &NetLimits) -> Drained {
    let close = || Drained {
        packets: Vec::new(),
        outcome: FrameOutcome::Close,
        dropped_unknown_bytes: 0,
    };
    let mut packets: Vec<Box<dyn Packet>> = Vec::new();
    let mut consumed = 0;
    let mut dropped_unknown_bytes = 0;
    loop {
        let pending = &buf[consumed..];
        match frame_len(pending, packetver) {
            FrameLen::Known(len) if len > limits.max_packet_len => return close(),
            FrameLen::Known(len) if pending.len() >= len => {
                let frame = &pending[..len];
                match catch_unwind(AssertUnwindSafe(|| parse(frame, packetver))) {
                    Ok(packet) => packets.push(packet),
                    Err(_) => return close(),
                }
                if packets.len() > limits.max_packets_per_second as usize {
                    return close();
                }
                consumed += len;
            }
            FrameLen::Known(_) => break,
            FrameLen::Incomplete => {
                if pending.len() > limits.max_packet_len {
                    return close();
                }
                break;
            }
            FrameLen::Unusable => {
                dropped_unknown_bytes = pending.len();
                consumed = buf.len();
                break;
            }
        }
    }
    buf.drain(..consumed);
    Drained {
        packets,
        outcome: FrameOutcome::Continue,
        dropped_unknown_bytes,
    }
}

pub struct FrameRate {
    window_start: Instant,
    frames_in_window: u32,
}

impl FrameRate {
    pub fn new(now: Instant) -> Self {
        Self {
            window_start: now,
            frames_in_window: 0,
        }
    }

    pub fn record(&mut self, frames: usize, now: Instant, limits: &NetLimits) -> bool {
        if now.duration_since(self.window_start) >= Duration::from_secs(1) {
            self.window_start = now;
            self.frames_in_window = 0;
        }
        self.frames_in_window = self.frames_in_window.saturating_add(frames as u32);
        self.frames_in_window <= limits.max_packets_per_second
    }
}

pub struct Connection {
    id: u64,
    peer_addr: SocketAddr,
    outbound: SyncSender<Vec<u8>>,
    closed: AtomicBool,
    shutdown_handle: Option<TcpStream>,
}

impl Connection {
    pub fn spawn(stream: TcpStream, id: u64, limits: &NetLimits) -> io::Result<Arc<Connection>> {
        let _ = (stream, id, limits);
        todo!("Connection::spawn")
    }

    #[cfg(test)]
    pub fn detached(id: u64, peer_addr: SocketAddr, queue_len: usize) -> (Arc<Connection>, std::sync::mpsc::Receiver<Vec<u8>>) {
        let (outbound, receiver) = std::sync::mpsc::sync_channel(queue_len);
        let connection = Connection {
            id,
            peer_addr,
            outbound,
            closed: AtomicBool::new(false),
            shutdown_handle: None,
        };
        (Arc::new(connection), receiver)
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn peer_addr(&self) -> SocketAddr {
        self.peer_addr
    }

    pub fn send(&self, data: Vec<u8>) -> bool {
        let _ = (data, &self.outbound);
        todo!("Connection::send")
    }

    pub fn close(&self) {
        let _ = &self.shutdown_handle;
        todo!("Connection::close")
    }

    pub fn is_closed(&self) -> bool {
        let _ = &self.closed;
        todo!("Connection::is_closed")
    }
}

#[derive(Default)]
struct LimiterState {
    total: usize,
    per_ip: HashMap<IpAddr, u16>,
}

#[derive(Clone)]
pub struct ConnectionLimiter {
    state: Arc<Mutex<LimiterState>>,
    max_connections: usize,
    max_connections_per_ip: u16,
}

pub struct ConnectionPermit {
    state: Arc<Mutex<LimiterState>>,
    ip: IpAddr,
}

impl ConnectionLimiter {
    pub fn new(limits: &NetLimits) -> Self {
        Self {
            state: Arc::new(Mutex::new(LimiterState::default())),
            max_connections: limits.max_connections,
            max_connections_per_ip: limits.max_connections_per_ip,
        }
    }

    pub fn try_acquire(&self, ip: IpAddr) -> Option<ConnectionPermit> {
        let _ = (ip, &self.state, self.max_connections, self.max_connections_per_ip);
        todo!("ConnectionLimiter::try_acquire")
    }
}

impl Drop for ConnectionPermit {
    fn drop(&mut self) {
        let _ = (&self.state, self.ip);
    }
}
