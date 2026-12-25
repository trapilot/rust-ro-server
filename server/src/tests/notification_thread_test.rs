use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::server::Server;
use crate::server::model::connection::Connection;
use crate::server::model::events::client_notification::{AreaNotification, AreaNotificationRangeType, CharNotification, Notification};
use crate::server::model::session::Session;
use crate::server::state::character::Character;
use crate::tests::common::character_helper::create_character;
use crate::tests::common::mocked_repository::MockedRepository;
use crate::tests::common::server_helper::{JobDriver, TestServer, create_test_server};
use crate::tests::common::{CITY_MAP, REAL_MAP};

const AUTH_CODE: i32 = 42;
const USER_LEVEL: u32 = 7;
const BUFFER_CAPACITY: usize = 2048;
const DELIVERY_TIMEOUT: Duration = Duration::from_secs(3);

struct NotificationThread {
    server: Arc<Server>,
    sender: SyncSender<Notification>,
    handle: Option<JoinHandle<()>>,
}

impl NotificationThread {
    fn start(server: &Arc<Server>) -> Self {
        let (sender, receiver) = mpsc::sync_channel(4096);
        let handle = {
            let server = server.clone();
            thread::spawn(move || Server::notification_thread_loop(server, receiver))
        };
        Self {
            server: server.clone(),
            sender,
            handle: Some(handle),
        }
    }

    fn send(&self, notification: Notification) {
        self.sender.send(notification).unwrap();
    }

    fn stop(mut self) {
        self.server.request_shutdown();
        self.handle.take().unwrap().join().expect("notification thread panicked");
    }
}

fn character_at(char_id: u32, account_id: u32, map: &str, instance: u8, x: u16, y: u16) -> Character {
    let mut character = create_character();
    character.char_id = char_id;
    character.account_id = account_id;
    character.set_current_map(map.to_string(), instance);
    character.x = x;
    character.y = y;
    character
}

fn account_of(char_id: u32) -> u32 {
    2_000_000 + char_id
}

#[derive(Clone, Copy)]
struct Spot {
    map: &'static str,
    instance: u8,
    x: u16,
    y: u16,
}

const fn spot(map: &'static str, instance: u8, x: u16, y: u16) -> Spot {
    Spot { map, instance, x, y }
}

fn enter_game(test_server: &TestServer, char_id: u32, at: Spot) -> Receiver<Vec<u8>> {
    let account_id = account_of(char_id);
    let (connection, outbound) = Connection::detached(
        char_id as u64,
        SocketAddr::new(Ipv4Addr::LOCALHOST.into(), 30000 + (char_id % 30000) as u16),
        4096,
    );
    test_server.server.add_session(Arc::new(
        Session::create_empty(account_id, AUTH_CODE, USER_LEVEL)
            .recreate_with_map_connection(connection)
            .recreate_with_character(char_id),
    ));
    test_server
        .server
        .on_game_thread(move |_, state| {
            state.insert_character(character_at(char_id, account_id, at.map, at.instance, at.x, at.y));
        })
        .expect("game thread answers");
    outbound
}

fn char_notification(char_id: u32, packet: Vec<u8>) -> Notification {
    Notification::Char(CharNotification::new(char_id, packet))
}

fn fov_notification(map: &str, instance: u8, x: u16, y: u16, exclude_id: Option<u32>, packet: Vec<u8>) -> Notification {
    Notification::Area(AreaNotification::new(
        map.to_string(),
        instance,
        AreaNotificationRangeType::Fov { x, y, exclude_id },
        packet,
    ))
}

fn received_bytes(outbound: &Receiver<Vec<u8>>, expected_len: usize) -> Vec<u8> {
    let deadline = Instant::now() + DELIVERY_TIMEOUT;
    let mut bytes = Vec::new();
    while bytes.len() < expected_len {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match outbound.recv_timeout(remaining) {
            Ok(chunk) => bytes.extend(chunk),
            Err(_) => break,
        }
    }
    bytes
}

fn nothing_received(outbound: &Receiver<Vec<u8>>, wait: Duration) -> bool {
    outbound.recv_timeout(wait).is_err()
}

fn test_server() -> TestServer {
    create_test_server(MockedRepository::default())
}

#[test]
fn per_char_packet_order_is_kept_across_buffers() {
    let server = test_server();
    let _driver = JobDriver::start(&server.server);
    let char_id = 150_001;
    let outbound = enter_game(&server, char_id, spot(CITY_MAP, 0, 100, 100));
    let notifications = NotificationThread::start(&server.server);
    let packet_len = BUFFER_CAPACITY * 3 / 4;

    for marker in 1u8..=3 {
        notifications.send(char_notification(char_id, vec![marker; packet_len]));
    }

    let expected: Vec<u8> = (1u8..=3).flat_map(|marker| vec![marker; packet_len]).collect();
    assert_eq!(received_bytes(&outbound, expected.len()), expected);
    notifications.stop();
}

#[test]
#[cfg_attr(not(debug_assertions), ignore = "debug assertion is compiled out in release")]
#[should_panic(expected = "server state read outside the game thread")]
fn state_read_off_game_thread_is_rejected_in_debug() {
    let server = test_server();
    let _driver = JobDriver::start(&server.server);

    let _ = server.server.state().characters().len();
}

#[test]
fn notification_flush_uses_directory() {
    let server = test_server();
    let _driver = JobDriver::start(&server.server);
    let char_id = 150_002;
    let outbound = enter_game(&server, char_id, spot(CITY_MAP, 0, 100, 100));
    let notifications = NotificationThread::start(&server.server);
    let packet = vec![7u8; 64];

    notifications.send(char_notification(char_id, packet.clone()));

    assert_eq!(received_bytes(&outbound, packet.len()), packet);
    notifications.stop();
}
