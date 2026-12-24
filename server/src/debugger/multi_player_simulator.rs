use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::Arc;
use std::thread;
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use packets::packets::{Packet, PacketChSelectChar, PacketCzEnter2, PacketCzPlayerChat};
use rand::{RngCore, thread_rng};

use crate::server::Server;
use crate::server::model::session::{Session, SessionRecord};
use crate::server::request_handler::chat::handle_chat;
use crate::server::service::global_config_service::GlobalConfigService;

pub struct MultiPlayerSimulator {
    sessions: Vec<Arc<Session>>,
    server: Arc<Server>,
    pub sender: SyncSender<SimlatorEvent>,
    pub session_replaying: Vec<u32>,
}

pub struct SimulatedSession {
    session: Arc<Session>,
    char_name: String,
    char_class: String,
}
enum SimlatorEvent {
    AddSession(Arc<Session>, TcpStream),
    SessionReplay(Arc<Session>, SessionRecord, String),
    SessionReplayStop(Arc<Session>),
}

struct ReplaySession {
    session_record: SessionRecord,
    char_name: String,
    current_entry: usize,
    next_entry_at: u128,
}

impl ReplaySession {
    pub fn new(session_record: SessionRecord, char_name: String) -> Self {
        Self {
            session_record,
            char_name,
            current_entry: 0,
            next_entry_at: 0,
        }
    }
}

const SIMULATOR_TICK_RATE: u128 = 40;
impl MultiPlayerSimulator {
    pub fn new(server: Arc<Server>) -> Self {
        let (sender, receiver) = std::sync::mpsc::sync_channel::<SimlatorEvent>(0);
        Self::simulation_loop(receiver);
        Self {
            sessions: vec![],
            server,
            sender,
            session_replaying: vec![],
        }
    }

    pub fn simulate(&mut self, char_id: u32) {
        let client_socket = TcpStream::connect(format!("127.0.0.1:{}", GlobalConfigService::instance().config().server.port)).unwrap();
        info!(
            "Start simulation for char {}, created socket: {}",
            char_id,
            client_socket.local_addr().unwrap()
        );
        let account_id = thread_rng().next_u32();
        let session = Arc::new(Session::create_simulated(
            account_id,
            char_id,
            GlobalConfigService::instance().packetver(),
        ));
        self.sessions.push(session.clone());
        self.server.state().add_session(session.clone());
        write_lock!(self.server.state().sessions()).add_pending_simulated(client_socket.local_addr().unwrap(), account_id);
        let mut discarded_responses = client_socket.try_clone().unwrap();
        thread::Builder::new()
            .name(format!("simulator-{account_id}-reader"))
            .spawn(move || while matches!(discarded_responses.read(&mut [0u8; 4096]), Ok(read) if read > 0) {})
            .unwrap();

        self.sender.send(SimlatorEvent::AddSession(session.clone(), client_socket));
    }

    pub fn replay_packet(&mut self, session_record: SessionRecord, sessions_index: Vec<usize>) {
        for session_index in sessions_index {
            info!(
                "Will replay session {} for session index {}",
                &session_record.entries_formatted, session_index
            );
            let session = self.sessions[session_index].clone();
            self.session_replaying.push(session.account_id);
            let char_i = session.char_id.unwrap();
            self.sender.send(SimlatorEvent::SessionReplay(
                session,
                session_record.clone(),
                self.server.state().characters().get(&char_i).as_ref().unwrap().name.clone(),
            ));
        }
    }

    pub fn stop_session_replay(&mut self, session_id: u32) {
        self.sessions
            .iter()
            .filter(|session| session.account_id == session_id)
            .for_each(|session| {
                self.sender.send(SimlatorEvent::SessionReplayStop(session.clone()));
            });
        self.session_replaying
            .retain(|replaying_session_id| *replaying_session_id != session_id);
    }

    pub fn sessions(&self) -> &Vec<Arc<Session>> {
        &self.sessions
    }

    pub fn character_simulated(&self, char_id: u32) -> bool {
        self.sessions.iter().any(|s| s.char_id.unwrap().eq(&char_id))
    }

    pub fn simulation_loop(receiver: Receiver<SimlatorEvent>) {
        thread::Builder::new()
            .name("simulator-thread".to_string())
            .spawn(move || {
                let mut sessions_with_replay: HashMap<Arc<Session>, ReplaySession> = HashMap::new();
                let mut sockets: HashMap<u32, TcpStream> = HashMap::new();
                loop {
                    let tick = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis();

                    if let Ok(event) = receiver.try_recv() {
                        match event {
                            SimlatorEvent::AddSession(session, socket) => {
                                let socket = sockets.entry(session.account_id).or_insert(socket);
                                let mut packet = PacketChSelectChar::new(GlobalConfigService::instance().packetver());
                                packet.fill_raw();
                                let _ = socket.write_all(packet.raw().as_slice());
                                sleep(Duration::from_millis(500));
                                let mut packet = PacketCzEnter2::new(GlobalConfigService::instance().packetver());
                                packet.aid = session.account_id;
                                packet.auth_code = session.auth_code;
                                packet.fill_raw();
                                let _ = socket.write_all(packet.raw().as_slice());
                            }
                            SimlatorEvent::SessionReplay(session, session_record, char_name) => {
                                sessions_with_replay.insert(session, ReplaySession::new(session_record, char_name));
                            }
                            SimlatorEvent::SessionReplayStop(session) => {
                                sessions_with_replay.remove(&session);
                            }
                        }
                    }

                    for (session, replay) in sessions_with_replay.iter_mut() {
                        if replay.next_entry_at <= tick {
                            let mut entries_guard = replay.session_record.entries.lock().unwrap();
                            if let Some(entry) = entries_guard.get_mut(replay.current_entry) {
                                let Some(packet) = entry.packet() else {
                                    continue;
                                };
                                if packet.as_any().downcast_ref::<PacketCzPlayerChat>().is_some() {
                                    let orig_packet_player_chat = packet.as_any().downcast_ref::<PacketCzPlayerChat>().unwrap();
                                    let mut packet_player_chat = PacketCzPlayerChat::new(0);
                                    let msg = orig_packet_player_chat
                                        .msg
                                        .replace("player :", format!("{} :", replay.char_name).as_str());
                                    packet_player_chat.set_packet_length((PacketCzPlayerChat::base_len(0) + msg.len()) as i16);
                                    packet_player_chat.set_msg(msg);
                                    packet_player_chat.fill_raw();
                                    debug!(
                                        "Simulator - Sending packet {} - {}",
                                        packet_player_chat.name(),
                                        replay.current_entry
                                    );
                                    if let Some(socket) = sockets.get_mut(&session.account_id) {
                                        let _ = socket.write_all(packet_player_chat.raw().as_slice());
                                    }
                                } else {
                                    debug!("Simulator - Sending packet {} - {}", packet.name(), replay.current_entry);
                                    if let Some(socket) = sockets.get_mut(&session.account_id) {
                                        let _ = socket.write_all(packet.raw().as_slice());
                                    }
                                }
                            }
                            if let Some(entry) = entries_guard.get(replay.current_entry) {
                                let mut next_entry = replay.current_entry + 1;
                                if next_entry >= entries_guard.len() {
                                    next_entry = 0;
                                    replay.next_entry_at =
                                        tick + GlobalConfigService::instance().config().server.simulator_replay_restart_delay_ms as u128;
                                } else {
                                    let diff = entries_guard.get(next_entry).unwrap().time - entry.time;
                                    replay.next_entry_at = tick + diff;
                                }
                                replay.current_entry = next_entry;
                            }
                        }
                    }

                    let time_spent = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() - tick;
                    let sleep_duration = (SIMULATOR_TICK_RATE as i128 - time_spent as i128).max(0) as u64;
                    if sleep_duration < 5 {
                        warn!(
                            "Less than 5 milliseconds of sleep, game loop is too slow - {}ms because game loop took {}ms",
                            sleep_duration, time_spent
                        );
                    }
                    sleep(Duration::from_millis(sleep_duration));
                }
            })
            .unwrap();
    }
}
