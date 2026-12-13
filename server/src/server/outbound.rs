use std::collections::HashMap;
use std::io;
use std::net::TcpStream;
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, RwLock};

use crate::server::model::response::Response;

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

    pub fn register(&self, _connection_id: u64, _stream: Arc<RwLock<TcpStream>>) -> io::Result<()> {
        let _ = (self.capacity, &self.queues);
        todo!()
    }

    pub fn send(&self, _connection_id: u64, _data: Vec<u8>) -> SendOutcome {
        todo!()
    }

    pub fn dispatch(&self, _response: Response) -> SendOutcome {
        todo!()
    }

    pub fn close(&self, _connection_id: u64) {
        todo!()
    }

    pub fn contains(&self, _connection_id: u64) -> bool {
        todo!()
    }
}
