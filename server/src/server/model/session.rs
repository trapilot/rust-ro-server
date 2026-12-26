use std::collections::HashMap;
use std::fs::File;
use std::hash::Hash;
use std::io::Write;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use packets::packets::Packet;
use packets::parse_client_packet;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::Sender;

use crate::server::model::connection::Connection;
use crate::server::state::character::Character;

pub struct Session {
    pub char_server_socket: Option<Arc<Connection>>,
    pub map_server_socket: Option<Arc<Connection>>,
    pub account_id: u32,
    // random value, known as login_id1 in hercules
    pub auth_code: i32,
    // random value, known as login_id2 in hercules
    pub user_level: u32,
    pub group_id: i16,
    pub char_id: Option<u32>,
    pub is_simulated: bool,
    pub script_handler_channel_sender: Mutex<Option<Sender<Vec<u8>>>>, /* TODO keep track on creation. Abort script thread after X
                                                                        * minutes + abort on new script interaction */
}

impl PartialEq for Session {
    fn eq(&self, other: &Self) -> bool {
        self.account_id == other.account_id
    }
}
impl Eq for Session {}
impl Hash for Session {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.account_id.hash(state);
    }
}

#[derive(Serialize, Deserialize)]
pub struct SessionRecord {
    pub session_id: u32,
    pub char_id: Option<u32>,
    pub map_name: String,
    pub position: Position,
    pub entries: Mutex<Vec<SessionRecordEntry>>,
    #[serde(skip)]
    pub entries_formatted: String,
}
#[derive(Serialize, Deserialize, Clone)]
pub struct Position {
    pub x: u16,
    pub y: u16,
    dir: u16,
}

const PACKET_TO_RECORDS: &'static [&'static str; 2] = &["PacketCzRequestMove", "PacketCzPlayerChat"];
impl SessionRecord {
    pub fn new(character: &Character) -> Self {
        Self {
            session_id: character.account_id,
            char_id: Some(character.char_id),
            map_name: character.map_instance_key.map_name().clone(),
            position: Position {
                x: character.x,
                y: character.y,
                dir: character.dir,
            },
            entries: Mutex::new(vec![]),
            entries_formatted: String::new(),
        }
    }

    pub fn record(&self, tick: u128, packet: &dyn Packet) {
        let packet_name = packet.name();
        if PACKET_TO_RECORDS.contains(&packet_name) {
            debug!("Recording {}", packet_name);
            self.entries.lock().unwrap().push(SessionRecordEntry {
                time: tick,
                packet_id: format!("{:#06x}", packet.id()),
                packet_name: packet_name.to_string(),
                raw: packet.raw().clone(),
                packet: None,
            });
        } else {
            debug!("Will not record packet with name {}", packet_name);
        }
    }

    pub fn finish(&self) {
        if self.entries.lock().unwrap().is_empty() {
            return;
        }
        let mut file = File::create(file_paths::debug::session_dump(self.session_id)).unwrap();
        file.write_all(&serde_json::to_string_pretty(self).unwrap().as_bytes()).unwrap();
    }

    pub fn format_entries(&mut self) -> &String {
        if !self.entries_formatted.is_empty() {
            return &self.entries_formatted;
        }
        let mut result = Vec::new();
        let mut count_map = HashMap::new();
        let mut last_name = String::new();
        let entries_guard = self.entries.lock().unwrap();

        for entry in entries_guard.iter() {
            let name = &entry.packet_name;
            if name.eq(&last_name) {
                *count_map.entry(name.clone()).or_insert(1) += 1;
            } else {
                if let Some(count) = count_map.remove(&last_name) {
                    if count > 1 {
                        result.push(format!("{}({})", last_name, count));
                    } else if !last_name.is_empty() {
                        result.push(last_name.clone());
                    }
                }
                last_name = name.clone();
                count_map.insert(name.clone(), 1);
            }
        }

        if let Some(count) = count_map.remove(&last_name) {
            if count > 1 {
                result.push(format!("{}({})", last_name, count));
            } else if !last_name.is_empty() {
                result.push(last_name.clone());
            }
        }

        self.entries_formatted = result.join(", ");
        &self.entries_formatted
    }
}

impl Clone for SessionRecord {
    fn clone(&self) -> Self {
        Self {
            session_id: self.session_id,
            char_id: self.char_id.clone(),
            map_name: self.map_name.clone(),
            position: self.position.clone(),
            entries: Mutex::new(self.entries.lock().unwrap().clone()),
            entries_formatted: self.entries_formatted.clone(),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct SessionRecordEntry {
    pub time: u128,
    pub packet_id: String,
    pub packet_name: String,
    #[serde(default)]
    pub raw: Vec<u8>,
    #[serde(skip)]
    packet: Option<Box<dyn Packet>>,
}

unsafe impl Send for SessionRecordEntry {}
unsafe impl Sync for SessionRecordEntry {}

impl Clone for SessionRecordEntry {
    fn clone(&self) -> Self {
        Self {
            time: self.time,
            packet_id: self.packet_id.clone(),
            packet_name: self.packet_name.to_string(),
            raw: self.raw.clone(),
            packet: None,
        }
    }
}

impl SessionRecordEntry {
    pub fn packet(&mut self) -> Option<&dyn Packet> {
        if self.packet.is_none() {
            match parse_client_packet(&self.raw) {
                Ok(packet) => self.packet = Some(packet),
                Err(error) => {
                    warn!(
                        "Skipping session record entry {} that cannot be decoded: {:?}",
                        self.packet_name, error
                    );
                    return None;
                }
            }
        }
        self.packet.as_deref()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocketRole {
    Char,
    Map,
}

#[derive(Default)]
pub struct Sessions {
    by_account: HashMap<u32, Arc<Session>>,
    by_connection: HashMap<u64, (u32, SocketRole)>,
    pending_simulated: HashMap<SocketAddr, u32>,
}

impl Sessions {
    pub fn insert(&mut self, session: Arc<Session>) {
        self.unindex(session.account_id);
        let account_id = session.account_id;
        if let Some(connection) = &session.char_server_socket {
            self.by_connection.insert(connection.id(), (account_id, SocketRole::Char));
        }
        if let Some(connection) = &session.map_server_socket {
            self.by_connection.insert(connection.id(), (account_id, SocketRole::Map));
        }
        self.by_account.insert(account_id, session);
    }

    pub fn remove(&mut self, account_id: u32) -> Option<Arc<Session>> {
        self.unindex(account_id);
        self.by_account.remove(&account_id)
    }

    pub fn get(&self, account_id: u32) -> Option<Arc<Session>> {
        self.by_account.get(&account_id).cloned()
    }

    pub fn values(&self) -> impl Iterator<Item = &Arc<Session>> {
        self.by_account.values()
    }

    pub fn find_by_connection(&self, connection: &Connection) -> Option<(u32, SocketRole)> {
        self.by_connection.get(&connection.id()).copied()
    }

    pub fn add_pending_simulated(&mut self, client_addr: SocketAddr, account_id: u32) {
        self.pending_simulated.insert(client_addr, account_id);
    }

    pub fn bind_pending_simulated(&mut self, connection: &Arc<Connection>) -> Option<(u32, SocketRole)> {
        let account_id = self.pending_simulated.remove(&connection.peer_addr())?;
        let session = self.by_account.get(&account_id)?.clone();
        self.insert(Arc::new(session.recreate_with_map_connection(connection.clone())));
        Some((account_id, SocketRole::Map))
    }

    fn unindex(&mut self, account_id: u32) {
        if let Some(previous) = self.by_account.get(&account_id) {
            for connection in [&previous.char_server_socket, &previous.map_server_socket].into_iter().flatten() {
                self.by_connection.remove(&connection.id());
            }
        }
    }
}

impl Session {
    pub fn create_empty(account_id: u32, auth_code: i32, user_level: u32, group_id: i16) -> Session {
        Session {
            char_server_socket: None,
            map_server_socket: None,
            account_id,
            auth_code,
            user_level,
            group_id,
            char_id: None,
            is_simulated: false,
            script_handler_channel_sender: Mutex::new(None),
        }
    }

    pub fn recreate_with_char_connection(&self, char_connection: Arc<Connection>) -> Session {
        Session {
            char_server_socket: Some(char_connection),
            map_server_socket: self.map_server_socket.clone(),
            account_id: self.account_id,
            auth_code: self.auth_code,
            user_level: self.user_level,
            group_id: self.group_id,
            char_id: self.char_id,
            is_simulated: self.is_simulated,
            script_handler_channel_sender: Mutex::new(None),
        }
    }

    pub fn recreate_with_map_connection(&self, map_connection: Arc<Connection>) -> Session {
        Session {
            char_server_socket: self.char_server_socket.clone(),
            map_server_socket: Some(map_connection),
            account_id: self.account_id,
            auth_code: self.auth_code,
            user_level: self.user_level,
            group_id: self.group_id,
            char_id: self.char_id,
            is_simulated: self.is_simulated,
            script_handler_channel_sender: Mutex::new(None),
        }
    }

    pub fn create_simulated(account_id: u32, char_id: u32) -> Session {
        Session {
            char_server_socket: None,
            map_server_socket: None,
            account_id,
            auth_code: 0,
            user_level: 99,
            group_id: 0,
            char_id: Some(char_id),
            is_simulated: true,
            script_handler_channel_sender: Mutex::new(None),
        }
    }

    pub fn recreate_with_character(&self, char_id: u32) -> Session {
        Session {
            char_server_socket: self.char_server_socket.clone(),
            map_server_socket: self.map_server_socket.clone(),
            account_id: self.account_id,
            auth_code: self.auth_code,
            user_level: self.user_level,
            group_id: self.group_id,
            char_id: Some(char_id),
            is_simulated: self.is_simulated,
            script_handler_channel_sender: Mutex::new(None),
        }
    }

    pub fn recreate_without_character(&self) -> Session {
        Session {
            char_server_socket: self.char_server_socket.clone(),
            map_server_socket: None,
            account_id: self.account_id,
            auth_code: self.auth_code,
            user_level: self.user_level,
            group_id: self.group_id,
            char_id: None,
            is_simulated: self.is_simulated,
            script_handler_channel_sender: Mutex::new(None),
        }
    }

    pub fn snapshot(&self) -> Session {
        Session {
            char_server_socket: None,
            map_server_socket: None,
            account_id: self.account_id,
            auth_code: self.auth_code,
            user_level: self.user_level,
            group_id: self.group_id,
            char_id: self.char_id,
            is_simulated: self.is_simulated,
            script_handler_channel_sender: Mutex::new(None),
        }
    }

    pub fn try_begin_script(&self, tx: Sender<Vec<u8>>) -> bool {
        let mut sender = self
            .script_handler_channel_sender
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if sender.as_ref().is_some_and(|current| !current.is_closed()) {
            return false;
        }
        *sender = Some(tx);
        true
    }

    pub fn end_script(&self) {
        *self
            .script_handler_channel_sender
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    }

    pub fn set_script_handler_channel_sender(&self, script_handler_channel_sender: Sender<Vec<u8>>) {
        *self.script_handler_channel_sender.lock().unwrap() = Some(script_handler_channel_sender);
    }

    pub fn char_id(&self) -> u32 {
        self.char_id.expect("Expect char_id to be set in the session, but was not")
    }

    pub fn disconnect(&self) {
        for connection in [&self.char_server_socket, &self.map_server_socket].into_iter().flatten() {
            connection.close();
        }
    }
}

#[cfg(test)]
mod session_record_tests {
    use packets::packets::{Packet, PacketCzRequestMove};

    use super::{SessionRecord, SessionRecordEntry};
    use crate::tests::common::character_helper::create_character;

    fn recorded_move() -> (SessionRecord, Vec<u8>) {
        let mut packet = PacketCzRequestMove::new();
        packet.set_dest([1, 2, 3]);
        packet.fill_raw();
        let expected = packet.raw().clone();
        let record = SessionRecord::new(&create_character());
        record.record(10, &packet);
        (record, expected)
    }

    #[test]
    fn session_record_round_trips_raw_bytes() {
        let (record, expected) = recorded_move();

        let json = serde_json::to_string(&record).unwrap();
        let restored: SessionRecord = serde_json::from_str(&json).unwrap();

        let entry = &mut restored.entries.lock().unwrap()[0];
        let packet = entry.packet().expect("recorded packet must decode");
        assert_eq!(packet.id(), PacketCzRequestMove::PACKET_ID);
        assert_eq!(packet.raw(), &expected);
    }

    #[test]
    fn old_session_dump_entry_is_ignored() {
        let mut entry: SessionRecordEntry =
            serde_json::from_str(r#"{"time":1,"packet_id":"0x0437","packet_name":"PacketCzRequestMove","packet":{"dest":[1,2,3]}}"#)
                .unwrap();

        assert!(entry.packet().is_none());
    }
}
