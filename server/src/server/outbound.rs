use std::collections::HashMap;
use std::io::{self, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, PoisonError, RwLock};
use std::thread;

use crate::server::model::response::Response;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::util::packet::{PacketDirection, debug_packets_from_vec};

pub const WRITER_STACK_SIZE: usize = 128 * 1024;
pub const MAX_WRITE_BATCH: usize = 64 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum SendOutcome {
    Queued,
    Overflow,
    Unknown,
}

enum Outgoing {
    Data(Vec<u8>),
}

struct OutboxHandle {
    sender: SyncSender<Outgoing>,
    stream: Arc<RwLock<TcpStream>>,
}

pub struct Outbound {
    capacity: usize,
    queues: RwLock<HashMap<u64, OutboxHandle>>,
}

impl Outbound {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            queues: RwLock::new(HashMap::new()),
        }
    }

    pub fn register(&self, connection_id: u64, stream: Arc<RwLock<TcpStream>>) -> io::Result<()> {
        let (sender, receiver) = sync_channel(self.capacity);
        let writer_stream = stream.clone();
        thread::Builder::new()
            .name(format!("client_{connection_id}_writer"))
            .stack_size(WRITER_STACK_SIZE)
            .spawn(move || writer_loop(connection_id, writer_stream, receiver))?;
        self.queues_mut().insert(connection_id, OutboxHandle { sender, stream });
        Ok(())
    }

    pub fn send(&self, connection_id: u64, data: Vec<u8>) -> SendOutcome {
        let Some(sender) = self.queues().get(&connection_id).map(|handle| handle.sender.clone()) else {
            debug!("Outbound packet dropped, connection {connection_id} is not registered");
            return SendOutcome::Unknown;
        };
        match sender.try_send(Outgoing::Data(data)) {
            Ok(()) => SendOutcome::Queued,
            Err(TrySendError::Full(_)) => {
                warn!("Outbound queue of connection {connection_id} is full, closing it");
                if let Some(handle) = self.queues_mut().remove(&connection_id) {
                    shutdown(&handle.stream);
                }
                SendOutcome::Overflow
            }
            Err(TrySendError::Disconnected(_)) => {
                self.queues_mut().remove(&connection_id);
                debug!("Outbound packet dropped, writer of connection {connection_id} is gone");
                SendOutcome::Unknown
            }
        }
    }

    pub fn dispatch(&self, response: Response) -> SendOutcome {
        if response.is_close() {
            self.close(response.connection_id());
            return SendOutcome::Queued;
        }
        self.send(response.connection_id(), response.serialized_packet().clone())
    }

    pub fn close(&self, connection_id: u64) {
        self.queues_mut().remove(&connection_id);
    }

    pub fn contains(&self, connection_id: u64) -> bool {
        self.queues().contains_key(&connection_id)
    }

    fn queues(&self) -> std::sync::RwLockReadGuard<'_, HashMap<u64, OutboxHandle>> {
        self.queues.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn queues_mut(&self) -> std::sync::RwLockWriteGuard<'_, HashMap<u64, OutboxHandle>> {
        self.queues.write().unwrap_or_else(PoisonError::into_inner)
    }
}

fn writer_loop(connection_id: u64, stream: Arc<RwLock<TcpStream>>, receiver: Receiver<Outgoing>) {
    let mut batch: Vec<u8> = Vec::with_capacity(MAX_WRITE_BATCH);
    while let Ok(Outgoing::Data(first)) = receiver.recv() {
        batch.clear();
        trace_outgoing(&first);
        batch.extend_from_slice(&first);
        while batch.len() < MAX_WRITE_BATCH {
            let Ok(Outgoing::Data(next)) = receiver.try_recv() else {
                break;
            };
            trace_outgoing(&next);
            batch.extend_from_slice(&next);
        }
        if let Err(error) = write_batch(&stream, &batch) {
            log_write_failure(connection_id, &error);
            shutdown(&stream);
            return;
        }
    }
    shutdown(&stream);
}

fn write_batch(stream: &RwLock<TcpStream>, batch: &[u8]) -> io::Result<()> {
    let guard = stream.read().unwrap_or_else(PoisonError::into_inner);
    let mut socket: &TcpStream = &guard;
    socket.write_all(batch)?;
    socket.flush()
}

fn shutdown(stream: &RwLock<TcpStream>) {
    let guard = stream.read().unwrap_or_else(PoisonError::into_inner);
    let _ = guard.shutdown(Shutdown::Both);
}

fn log_write_failure(connection_id: u64, error: &io::Error) {
    if matches!(
        error.kind(),
        io::ErrorKind::BrokenPipe | io::ErrorKind::NotConnected | io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
    ) {
        debug!("Write to closed client {connection_id}: {error}");
    } else {
        warn!("Write to client {connection_id} failed, closing its connection: {error}");
    }
}

fn trace_outgoing(data: &Vec<u8>) {
    if GlobalConfigService::instance().config().server.trace_packet {
        debug_packets_from_vec(
            None,
            PacketDirection::Backward,
            GlobalConfigService::instance().packetver(),
            data,
            &None,
        );
    }
}
