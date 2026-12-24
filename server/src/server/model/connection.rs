use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use configuration::configuration::NetLimits;
use packets::packets::Packet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameOutcome {
    Continue,
    Close,
}

pub(crate) fn drain_frames(buf: &mut Vec<u8>, packetver: u32, limits: &NetLimits) -> (Vec<Box<dyn Packet>>, FrameOutcome) {
    let _ = (buf, packetver, limits);
    todo!("drain_frames")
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
        let _ = (frames, now, limits, self.window_start, self.frames_in_window);
        todo!("FrameRate::record")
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
