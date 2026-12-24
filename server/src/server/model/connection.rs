use std::collections::HashMap;
use std::io::{self, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpStream};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use configuration::configuration::NetLimits;
use packets::framing::{FrameLen, frame_len};
use packets::packets::Packet;
use packets::packets_parser::parse;

use crate::util::packet::{PacketDirection, debug_packets_from_vec};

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
    closed: Arc<AtomicBool>,
    shutdown_handle: Option<TcpStream>,
}

const MAX_COALESCED_WRITE: usize = 64 * 1024;

impl Connection {
    pub fn spawn(stream: TcpStream, id: u64, limits: &NetLimits) -> io::Result<Arc<Connection>> {
        Self::spawn_traced(stream, id, limits, None)
    }

    pub fn spawn_traced(stream: TcpStream, id: u64, limits: &NetLimits, trace_packetver: Option<u32>) -> io::Result<Arc<Connection>> {
        let peer_addr = stream.peer_addr()?;
        stream.set_write_timeout(Some(Duration::from_millis(limits.write_timeout_ms)))?;
        let writer_stream = stream.try_clone()?;
        let (outbound, receiver) = sync_channel(limits.outbound_queue_len);
        let closed = Arc::new(AtomicBool::new(false));
        let connection = Arc::new(Connection {
            id,
            peer_addr,
            outbound,
            closed: closed.clone(),
            shutdown_handle: Some(stream),
        });
        let shutdown_on_error = connection.shutdown_handle.as_ref().map(TcpStream::try_clone).transpose()?;
        thread::Builder::new()
            .name(format!("client_{id}_writer"))
            .spawn(move || write_loop(writer_stream, receiver, closed, shutdown_on_error, peer_addr, trace_packetver))?;
        Ok(connection)
    }

    #[cfg(test)]
    pub fn detached(id: u64, peer_addr: SocketAddr, queue_len: usize) -> (Arc<Connection>, Receiver<Vec<u8>>) {
        let (outbound, receiver) = sync_channel(queue_len);
        let connection = Connection {
            id,
            peer_addr,
            outbound,
            closed: Arc::new(AtomicBool::new(false)),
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
        if self.is_closed() {
            return false;
        }
        match self.outbound.try_send(data) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) => {
                warn!("slow consumer {}, closing connection {}", self.peer_addr, self.id);
                self.close();
                false
            }
            Err(TrySendError::Disconnected(_)) => {
                self.close();
                false
            }
        }
    }

    pub fn close(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Some(stream) = &self.shutdown_handle {
            let _ = stream.shutdown(Shutdown::Both);
        }
        let _ = self.outbound.try_send(Vec::new());
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
}

fn write_loop(
    mut stream: TcpStream,
    receiver: Receiver<Vec<u8>>,
    closed: Arc<AtomicBool>,
    shutdown_handle: Option<TcpStream>,
    peer_addr: SocketAddr,
    trace_packetver: Option<u32>,
) {
    let mut batch = Vec::new();
    while let Ok(first) = receiver.recv() {
        if closed.load(Ordering::Acquire) {
            break;
        }
        batch.clear();
        batch.extend_from_slice(&first);
        while batch.len() < MAX_COALESCED_WRITE {
            match receiver.try_recv() {
                Ok(next) => batch.extend_from_slice(&next),
                Err(_) => break,
            }
        }
        debug!("Respond to {:?} with: {:02X?}", peer_addr, batch);
        if let Some(packetver) = trace_packetver {
            debug_packets_from_vec(Some(&peer_addr), PacketDirection::Backward, packetver, &batch, &None);
        }
        if let Err(error) = stream.write_all(&batch).and_then(|_| stream.flush()) {
            debug!("Write to {peer_addr} failed: {error}");
            closed.store(true, Ordering::Release);
            if let Some(handle) = shutdown_handle {
                let _ = handle.shutdown(Shutdown::Both);
            }
            break;
        }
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
        let mut state = self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.total >= self.max_connections {
            return None;
        }
        let per_ip_exempt = ip.is_loopback();
        if !per_ip_exempt {
            if state.per_ip.get(&ip).copied().unwrap_or(0) >= self.max_connections_per_ip {
                return None;
            }
            *state.per_ip.entry(ip).or_insert(0) += 1;
        }
        state.total += 1;
        Some(ConnectionPermit {
            state: self.state.clone(),
            ip,
        })
    }
}

impl Drop for ConnectionPermit {
    fn drop(&mut self) {
        let mut state = self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        state.total = state.total.saturating_sub(1);
        if self.ip.is_loopback() {
            return;
        }
        if let Some(count) = state.per_ip.get_mut(&self.ip) {
            *count -= 1;
            if *count == 0 {
                state.per_ip.remove(&self.ip);
            }
        }
    }
}
