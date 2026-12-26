use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::server::model::connection::Connection;
use crate::server::model::events::client_notification::Notification as _;
use crate::server::model::events::client_notification::{AreaNotification, AreaNotificationRangeType, CharNotification, Notification};
use crate::server::model::session::Session;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::state::character::Character;
use crate::server::state::server::{CharacterDirectory, ServerState};
use crate::server::{NotificationRouter, Server};
use crate::tests::common::character_helper::create_character;
use crate::tests::common::mocked_repository::MockedRepository;
use crate::tests::common::server_helper::{JobDriver, TestServer, create_empty_server_state, create_test_server};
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
    enter_game_on(&test_server.server, char_id, at)
}

fn enter_game_on(server: &Server, char_id: u32, at: Spot) -> Receiver<Vec<u8>> {
    let account_id = account_of(char_id);
    let (connection, outbound) = Connection::detached(
        char_id as u64,
        SocketAddr::new(Ipv4Addr::LOCALHOST.into(), 30000 + (char_id % 30000) as u16),
        4096,
    );
    server.add_session(Arc::new(
        Session::create_empty(account_id, AUTH_CODE, USER_LEVEL, 0)
            .recreate_with_map_connection(connection)
            .recreate_with_character(char_id),
    ));
    server
        .on_game_thread(move |_, state| {
            state
                .insert_character(character_at(char_id, account_id, at.map, at.instance, at.x, at.y))
                .unwrap_or_else(|_| panic!("character inserted"));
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

const START: u128 = 1_000_000;
const AFTER_BUFFER_AGE: u128 = START + 25;

struct Population {
    directory: CharacterDirectory,
    outbound: HashMap<u32, Receiver<Vec<u8>>>,
}

struct Resident {
    char_id: u32,
    at: Spot,
    loaded: bool,
}

fn resident(char_id: u32, at: Spot) -> Resident {
    Resident { char_id, at, loaded: true }
}

fn register_in(state: &mut ServerState, resident: &Resident) -> Receiver<Vec<u8>> {
    let account_id = account_of(resident.char_id);
    let (connection, outbound) = Connection::detached(
        resident.char_id as u64,
        SocketAddr::new(Ipv4Addr::LOCALHOST.into(), 30000 + (resident.char_id % 30000) as u16),
        4096,
    );
    state.sessions().write().unwrap().insert(Arc::new(
        Session::create_empty(account_id, AUTH_CODE, USER_LEVEL, 0)
            .recreate_with_map_connection(connection)
            .recreate_with_character(resident.char_id),
    ));
    let mut character = character_at(
        resident.char_id,
        account_id,
        resident.at.map,
        resident.at.instance,
        resident.at.x,
        resident.at.y,
    );
    character.loaded_from_client_side = resident.loaded;
    state.insert_character(character).unwrap_or_else(|_| panic!("character inserted"));
    outbound
}

fn populate(residents: &[Resident]) -> Population {
    let mut state = create_empty_server_state();
    let outbound = residents
        .iter()
        .map(|resident| (resident.char_id, register_in(&mut state, resident)))
        .collect();
    Population {
        directory: state.build_directory(),
        outbound,
    }
}

fn player_fov() -> u16 {
    crate::tests::common::before_all();
    GlobalConfigService::instance().config().game.player_fov
}

fn route_and_flush(router: &mut NotificationRouter, directory: &CharacterDirectory, notification: Notification) {
    router.route(directory, notification, player_fov(), START);
    router.flush(directory, AFTER_BUFFER_AGE, false);
}

fn delivered(population: &Population, char_id: u32) -> Vec<u8> {
    population.outbound[&char_id].try_iter().flatten().collect()
}

#[test]
fn area_fov_targets_only_same_instance_in_range() {
    let near = spot(CITY_MAP, 0, 100, 100);
    let population = populate(&[
        resident(1, near),
        resident(2, spot(CITY_MAP, 0, 100 + player_fov() + 1, 100)),
        resident(3, spot(CITY_MAP, 0, 101, 100)),
        resident(4, spot(CITY_MAP, 1, 100, 100)),
        resident(5, spot(REAL_MAP, 0, 100, 100)),
        Resident {
            char_id: 6,
            at: near,
            loaded: false,
        },
    ]);
    let mut router = NotificationRouter::new(false);
    let packet = vec![9u8; 32];

    route_and_flush(
        &mut router,
        &population.directory,
        fov_notification(CITY_MAP, 0, 100, 100, Some(3), packet.clone()),
    );

    assert_eq!(delivered(&population, 1), packet);
    for char_id in 2..=6 {
        assert!(
            delivered(&population, char_id).is_empty(),
            "char {char_id} must not receive the area packet"
        );
    }
}

#[test]
fn area_notification_map_name_ext_is_ignored() {
    let population = populate(&[resident(1, spot(CITY_MAP, 0, 100, 100))]);
    let mut router = NotificationRouter::new(false);
    let packet = vec![5u8; 16];

    route_and_flush(
        &mut router,
        &population.directory,
        fov_notification("prontera.gat", 0, 100, 100, None, packet.clone()),
    );

    assert_eq!(delivered(&population, 1), packet);
}

#[test]
fn departed_character_packets_are_dropped() {
    let population = populate(&[]);
    let mut router = NotificationRouter::new(false);
    router.route(&population.directory, char_notification(77, vec![1u8; 8]), player_fov(), START);

    router.flush(&population.directory, START + 500, false);

    assert_eq!(router.pending_chars(), 0);
}

#[test]
fn fresh_character_packets_wait_for_directory() {
    let mut router = NotificationRouter::new(false);
    let packet = vec![3u8; 12];
    router.route(
        &populate(&[]).directory,
        char_notification(1, packet.clone()),
        player_fov(),
        START,
    );

    router.flush(&populate(&[]).directory, AFTER_BUFFER_AGE, false);
    assert_eq!(router.pending_chars(), 1, "packet for a char not yet published must be held");

    let published = populate(&[resident(1, spot(CITY_MAP, 0, 100, 100))]);
    router.flush(&published.directory, START + 50, false);

    assert_eq!(delivered(&published, 1), packet);
    assert_eq!(router.pending_chars(), 0);
}

#[test]
fn recording_sessions_are_thread_safe() {
    const ROUNDS: usize = 200;
    let server = test_server();
    let _driver = JobDriver::start(&server.server);
    let char_id = 150_010;
    let account_id = account_of(char_id);
    let _outbound = enter_game(&server, char_id, spot(CITY_MAP, 0, 100, 100));
    let finished = Arc::new(AtomicBool::new(false));

    let readers: Vec<JoinHandle<usize>> = (0..2)
        .map(|_| {
            let server = server.server.clone();
            let finished = finished.clone();
            thread::spawn(move || {
                let mut seen = 0;
                while !finished.load(Ordering::Acquire) {
                    if let Some(record) = server.get_recording_session(account_id) {
                        assert_eq!(record.session_id, account_id);
                        seen += 1;
                    }
                }
                seen
            })
        })
        .collect();

    for _ in 0..ROUNDS {
        server.server.start_recording_session(char_id);
        assert!(server.server.is_recording_session(char_id));
        server.server.stop_recording_session(char_id);
        assert!(!server.server.is_recording_session(char_id));
    }
    finished.store(true, Ordering::Release);

    for reader in readers {
        reader.join().expect("reader must not panic");
    }
    assert!(server.server.get_recording_session(account_id).is_none());
}

struct Lcg(u64);

impl Lcg {
    fn next(&mut self, bound: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % bound
    }
}

const STRESS_MAPS: [&str; 10] = [
    "prontera",
    "geffen",
    "payon",
    "morocc",
    "alberta",
    "aldebaran",
    "izlude",
    "comodo",
    "yuno",
    "amatsu",
];

#[test]
#[cfg_attr(debug_assertions, ignore = "timing comparison needs --release")]
fn area_fanout_scales_with_map_population() {
    const CHARS: u32 = 1000;
    const NOTIFICATIONS: usize = 10_000;
    const ATTEMPTS: usize = 5;
    let mut rng = Lcg(0xDEC0DE);
    let placements: Vec<(u32, &'static str, u16, u16)> = (0..CHARS)
        .map(|index| {
            (
                index + 1,
                STRESS_MAPS[(index % 10) as usize],
                rng.next(400) as u16,
                rng.next(400) as u16,
            )
        })
        .collect();
    let population = populate(
        &placements
            .iter()
            .map(|(char_id, map, x, y)| resident(*char_id, spot(map, 0, *x, *y)))
            .collect::<Vec<_>>(),
    );
    let queries: Vec<(&'static str, u16, u16)> = (0..NOTIFICATIONS)
        .map(|_| (STRESS_MAPS[rng.next(10) as usize], rng.next(400) as u16, rng.next(400) as u16))
        .collect();
    let fov = player_fov();
    let packet = vec![1u8; 32];

    let routed = (0..ATTEMPTS)
        .map(|_| {
            let mut router = NotificationRouter::new(false);
            let started = Instant::now();
            for (map, x, y) in &queries {
                router.route(
                    &population.directory,
                    fov_notification(map, 0, *x, *y, None, packet.clone()),
                    fov,
                    START,
                );
            }
            std::hint::black_box(router.pending_chars());
            started.elapsed()
        })
        .min()
        .unwrap();

    let full_scan = (0..ATTEMPTS)
        .map(|_| {
            let mut buffers: HashMap<u32, Vec<u8>> = HashMap::new();
            let started = Instant::now();
            for (map, x, y) in &queries {
                for (char_id, char_map, char_x, char_y) in &placements {
                    if char_map == map && crate::server::model::path::manhattan_distance(*char_x, *char_y, *x, *y) <= fov {
                        buffers.entry(*char_id).or_default().extend_from_slice(&packet);
                    }
                }
            }
            std::hint::black_box(buffers.len());
            started.elapsed()
        })
        .min()
        .unwrap();

    assert!(
        routed * 5 <= full_scan,
        "directory fan-out {routed:?} must be at least 5x faster than a full scan {full_scan:?}"
    );
}

#[test]
#[cfg_attr(debug_assertions, ignore = "stress run needs --release")]
fn notification_thread_stress_no_race() {
    const MUTATORS: u32 = 8;
    const IDS_PER_MUTATOR: u32 = 100;
    let server = test_server();
    let _driver = JobDriver::start(&server.server);
    let notifications = NotificationThread::start(&server.server);
    let deadline = Instant::now() + Duration::from_secs(3);
    let id_of = |mutator: u32, slot: u32| 170_000 + mutator * IDS_PER_MUTATOR + slot;

    let mutators: Vec<JoinHandle<()>> = (0..MUTATORS)
        .map(|mutator| {
            let server = server.server.clone();
            thread::spawn(move || {
                let mut rng = Lcg(0x5EED + mutator as u64);
                while Instant::now() < deadline {
                    let char_id = id_of(mutator, rng.next(IDS_PER_MUTATOR as u64) as u32);
                    let map = STRESS_MAPS[rng.next(10) as usize];
                    let (x, y) = (rng.next(300) as u16, rng.next(300) as u16);
                    match rng.next(3) {
                        0 => {
                            let _ = enter_game_on(&server, char_id, spot(map, 0, x, y));
                        }
                        1 => {
                            server
                                .on_game_thread(move |_, state| {
                                    state.remove_character(char_id);
                                })
                                .expect("game thread answers");
                        }
                        _ => {
                            server
                                .on_game_thread(move |server, state| {
                                    if let Some(character) = state.characters_mut().get_mut(&char_id) {
                                        character.set_current_map(map.to_string(), 0);
                                        character.x = x;
                                        character.y = y;
                                        server.publish_directory();
                                    }
                                })
                                .expect("game thread answers");
                        }
                    }
                }
            })
        })
        .collect();

    let sender = {
        let sender = notifications.sender.clone();
        thread::spawn(move || {
            let mut rng = Lcg(0xFEED);
            while Instant::now() < deadline {
                let map = STRESS_MAPS[rng.next(10) as usize];
                let char_id = id_of(rng.next(MUTATORS as u64) as u32, rng.next(IDS_PER_MUTATOR as u64) as u32);
                let packet = vec![2u8; 16];
                let notification = if rng.next(2) == 0 {
                    fov_notification(map, 0, rng.next(300) as u16, rng.next(300) as u16, None, packet)
                } else {
                    char_notification(char_id, packet)
                };
                if sender.send(notification).is_err() {
                    break;
                }
            }
        })
    };

    for mutator in mutators {
        mutator.join().expect("mutator must not panic");
    }
    sender.join().expect("sender must not panic");

    let present: Vec<(u32, bool)> = server
        .server
        .on_game_thread(|server, state| {
            server.publish_directory();
            (0..MUTATORS * IDS_PER_MUTATOR)
                .map(|offset| {
                    let char_id = 170_000 + offset;
                    (char_id, state.get_character(char_id).is_some())
                })
                .collect()
        })
        .expect("game thread answers");
    let directory = server.server.directory();
    for (char_id, in_state) in present {
        assert_eq!(
            directory.entry(char_id).is_some(),
            in_state,
            "directory out of sync for char {char_id}"
        );
    }
    notifications.stop();
}
