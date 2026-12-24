use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use configuration::configuration::{Config, NetLimits};
use packets::framing::{FrameLen, frame_len};
use packets::packets::{
    Packet, PacketCaLogin, PacketChDeleteChar3, PacketChDeleteChar3Cancel, PacketChDeleteChar3Reserved, PacketChDeleteChar4Reserved,
    PacketChEnter, PacketChMakeChar, PacketChMakeChar2, PacketChMakeChar3, PacketChSelectChar, PacketCzAckSelectDealtype,
    PacketCzBlockingPlayCancel, PacketCzCameraViewSave, PacketCzCancelLockon, PacketCzChooseMenu, PacketCzContactnpc, PacketCzEnter2,
    PacketCzInputEditdlg, PacketCzInputEditdlgstr, PacketCzItemPickup, PacketCzItemThrow, PacketCzNotifyActorinit,
    PacketCzPcPurchaseItemlist, PacketCzPcSellItemlist, PacketCzPlayerChat, PacketCzReqDisconnect2, PacketCzReqItemcomposition,
    PacketCzReqItemcompositionList, PacketCzReqMobStatus, PacketCzReqNextScript, PacketCzReqTakeoffEquip, PacketCzReqWearEquip,
    PacketCzReqname, PacketCzReqnameall2, PacketCzRequestAct, PacketCzRequestMove, PacketCzRequestMove2, PacketCzRequestTime,
    PacketCzRestart, PacketCzShortcutKeyChange, PacketCzStatusChange, PacketCzUpgradeSkilllevel, PacketCzUseItem, PacketCzUseSkill,
};
use packets::packets_parser::parse;

use crate::server::Server;
use crate::server::model::connection::{Connection, ConnectionLimiter, FrameOutcome, FrameRate, drain_frames};
use crate::server::model::events::game_event::GameEvent;
use crate::server::model::session::{Session, Sessions, SocketRole};
use crate::server::request_handler::login::{proxy_login_to, refuse_login_packet};
use crate::server::service::global_config_service::GlobalConfigService;
use crate::tests::common::character_helper::create_character;
use crate::tests::common::mocked_repository::MockedRepository;
use crate::tests::common::server_helper::{HandlerOutcome, TestServer, create_test_server, create_test_server_with_config, join_within};

const PV_2012: u32 = 20120307;
const PV_2011: u32 = 20111102;
const ACCOUNT_ID: u32 = 2000000;
const CHAR_ID: u32 = 150000;
const AUTH_CODE: i32 = 42;
const USER_LEVEL: u32 = 7;

fn limits() -> NetLimits {
    NetLimits::default()
}

fn loopback(port: u16) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
}

fn detached(id: u64) -> (Arc<Connection>, Receiver<Vec<u8>>) {
    Connection::detached(id, loopback(40000 + id as u16), 64)
}

fn connected_pair() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server_side, _) = listener.accept().unwrap();
    (server_side, client)
}

fn real_connection(id: u64, limits: &NetLimits) -> (Arc<Connection>, TcpStream) {
    let (server_side, peer) = connected_pair();
    (Connection::spawn(server_side, id, limits).unwrap(), peer)
}

fn raw_of(mut packet: impl Packet, pv: u32) -> Vec<u8> {
    packet.fill_raw_with_packetver(Some(pv));
    packet.raw().clone()
}

fn cz_restart(pv: u32) -> Vec<u8> {
    raw_of(PacketCzRestart::new(pv), pv)
}

fn cz_request_move(pv: u32) -> Vec<u8> {
    raw_of(PacketCzRequestMove::new(pv), pv)
}

fn chat_with_declared_len(declared: u16, body_len: usize) -> Vec<u8> {
    let mut raw = vec![0xF3, 0x00];
    raw.extend_from_slice(&declared.to_le_bytes());
    raw.resize(4 + body_len, b'a');
    raw
}

fn read_exactly(peer: &mut TcpStream, len: usize) -> Vec<u8> {
    peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let mut data = vec![0u8; len];
    peer.read_exact(&mut data).unwrap();
    data
}

fn wait_until(limit: Duration, mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    condition()
}

fn names(packets: &[Box<dyn Packet>]) -> Vec<String> {
    packets.iter().map(|packet| packet.name().to_string()).collect()
}

#[test]
fn truncated_header_waits_for_more_bytes() {
    for initial in [vec![], vec![0xF3]] {
        let mut buf = initial.clone();
        let (packets, outcome) = drain_frames(&mut buf, PV_2012, &limits());
        assert!(packets.is_empty());
        assert_eq!(outcome, FrameOutcome::Continue);
        assert_eq!(buf, initial, "incomplete bytes must be kept");
    }
}

#[test]
fn malformed_known_packet_closes_connection() {
    let mut buf = vec![0xF3, 0x00, 0x04, 0x00];
    let (packets, outcome) = drain_frames(&mut buf, PV_2012, &limits());
    assert!(packets.is_empty());
    assert_eq!(outcome, FrameOutcome::Close);
}

#[test]
fn fixed_packet_split_across_reads_is_reassembled() {
    let full = cz_request_move(PV_2012);
    let mut buf = full[..2].to_vec();
    let (packets, outcome) = drain_frames(&mut buf, PV_2012, &limits());
    assert!(packets.is_empty());
    assert_eq!(outcome, FrameOutcome::Continue);
    assert_eq!(buf, full[..2].to_vec());

    buf.extend_from_slice(&full[2..]);
    let (packets, outcome) = drain_frames(&mut buf, PV_2012, &limits());
    assert_eq!(outcome, FrameOutcome::Continue);
    assert_eq!(names(&packets), vec!["PacketCzRequestMove".to_string()]);
    assert!(buf.is_empty());
}

#[test]
fn coalesced_packets_are_all_dispatched() {
    let mut buf = cz_restart(PV_2012);
    buf.extend(cz_request_move(PV_2012));
    buf.extend(cz_restart(PV_2012));
    let (packets, outcome) = drain_frames(&mut buf, PV_2012, &limits());
    assert_eq!(outcome, FrameOutcome::Continue);
    assert_eq!(
        names(&packets),
        vec![
            "PacketCzRestart".to_string(),
            "PacketCzRequestMove".to_string(),
            "PacketCzRestart".to_string()
        ]
    );
    assert!(buf.is_empty());
}

#[test]
fn oversized_or_unbounded_frame_closes_connection() {
    let mut declared_too_big = chat_with_declared_len(9000, 4);
    let (_, outcome) = drain_frames(&mut declared_too_big, PV_2012, &limits());
    assert_eq!(outcome, FrameOutcome::Close);

    let tiny = NetLimits {
        max_packet_len: 2,
        ..limits()
    };
    let mut unbounded = vec![0xF3, 0x00, 0x09];
    let (_, outcome) = drain_frames(&mut unbounded, PV_2012, &tiny);
    assert_eq!(outcome, FrameOutcome::Close);
}

#[test]
fn packet_exactly_max_len_is_accepted() {
    let limits = NetLimits {
        max_packet_len: 64,
        ..limits()
    };
    let mut buf = chat_with_declared_len(64, 60);
    buf[63] = 0;
    let (packets, outcome) = drain_frames(&mut buf, PV_2012, &limits);
    assert_eq!(outcome, FrameOutcome::Continue);
    assert_eq!(names(&packets), vec!["PacketCzPlayerChat".to_string()]);
}

#[test]
fn unknown_packet_id_is_dropped_like_before() {
    let mut buf = vec![0xFF, 0xFF, 0x00, 0x00, 0x01];
    let (packets, outcome) = drain_frames(&mut buf, PV_2012, &limits());
    assert!(packets.is_empty());
    assert_eq!(outcome, FrameOutcome::Continue);
    assert!(buf.is_empty());
}

macro_rules! assert_frames_to_own_length {
    ($pv:expr, fixed [$($fixed:ident),* $(,)?], variable [$($variable:ident),* $(,)?]) => {{
        $(
            let mut packet = $fixed::new($pv);
            packet.fill_raw_with_packetver(Some($pv));
            check_frames_to_own_length(stringify!($fixed), packet.raw().clone(), $pv, false);
        )*
        $(
            let mut packet = $variable::new($pv);
            packet.set_packet_length($variable::base_len($pv) as i16);
            packet.fill_raw_with_packetver(Some($pv));
            check_frames_to_own_length(stringify!($variable), packet.raw().clone(), $pv, true);
        )*
    }};
}

fn check_frames_to_own_length(name: &str, raw: Vec<u8>, pv: u32, variable: bool) {
    let parsed = std::panic::catch_unwind(|| {
        let packet = parse(&raw, pv);
        (packet.name().to_string(), packet.base_len(pv))
    });
    if matches!(&parsed, Ok((parsed_name, _)) if parsed_name == "PacketUnknown") {
        assert_eq!(
            frame_len(&raw, pv),
            FrameLen::Unusable,
            "{name} is unknown at {pv}, so it must be unusable"
        );
        return;
    }
    let expected = match &parsed {
        Ok((_, base_len)) if !variable => *base_len,
        _ => raw.len(),
    };
    assert_eq!(
        frame_len(&raw, pv),
        FrameLen::Known(expected),
        "{name} at {pv}, parsed as {parsed:?}"
    );
    for k in 0..expected {
        let mut prefix = raw[..k].to_vec();
        let (packets, outcome) = drain_frames(&mut prefix, pv, &NetLimits::default());
        assert!(packets.is_empty(), "{name} at {pv}: prefix of {k} bytes produced a packet");
        assert_eq!(
            outcome,
            FrameOutcome::Continue,
            "{name} at {pv}: prefix of {k} bytes closed the connection"
        );
    }
}

#[test]
fn every_handled_packet_frames_to_its_own_length() {
    for pv in [PV_2011, PV_2012] {
        assert_frames_to_own_length!(
            pv,
            fixed [
                PacketCaLogin, PacketChDeleteChar3, PacketChDeleteChar3Cancel, PacketChDeleteChar3Reserved,
                PacketChDeleteChar4Reserved, PacketChEnter, PacketChMakeChar, PacketChMakeChar2, PacketChMakeChar3,
                PacketChSelectChar, PacketCzAckSelectDealtype, PacketCzBlockingPlayCancel, PacketCzCameraViewSave,
                PacketCzCancelLockon, PacketCzChooseMenu, PacketCzContactnpc, PacketCzEnter2, PacketCzInputEditdlg,
                PacketCzItemPickup, PacketCzItemThrow, PacketCzNotifyActorinit, PacketCzReqDisconnect2,
                PacketCzReqItemcomposition, PacketCzReqItemcompositionList, PacketCzReqMobStatus, PacketCzReqname,
                PacketCzReqnameall2, PacketCzReqNextScript, PacketCzReqTakeoffEquip, PacketCzRequestAct,
                PacketCzRequestMove, PacketCzRequestMove2, PacketCzRequestTime, PacketCzReqWearEquip, PacketCzRestart,
                PacketCzShortcutKeyChange, PacketCzStatusChange, PacketCzUpgradeSkilllevel, PacketCzUseItem,
                PacketCzUseSkill,
            ],
            variable [PacketCzInputEditdlgstr, PacketCzPcPurchaseItemlist, PacketCzPcSellItemlist, PacketCzPlayerChat]
        );
    }
}

#[test]
fn packet_flood_closes_connection() {
    let limits = limits();
    let mut buf = Vec::new();
    for _ in 0..(limits.max_packets_per_second + 1) {
        buf.extend(cz_restart(PV_2012));
    }
    let (_, outcome) = drain_frames(&mut buf, PV_2012, &limits);
    assert_eq!(outcome, FrameOutcome::Close);
}

#[test]
fn packet_rate_is_counted_per_one_second_window() {
    let limits = NetLimits {
        max_packets_per_second: 10,
        ..limits()
    };
    let start = Instant::now();
    let mut rate = FrameRate::new(start);
    assert!(rate.record(6, start, &limits));
    assert!(!rate.record(5, start + Duration::from_millis(500), &limits));

    let mut rate = FrameRate::new(start);
    assert!(rate.record(10, start, &limits));
    assert!(
        rate.record(10, start + Duration::from_millis(1100), &limits),
        "a new window starts after one second"
    );
}

#[test]
fn send_after_peer_close_never_panics_and_isolates() {
    let limits = limits();
    let (closed_connection, peer) = real_connection(1, &limits);
    let (healthy_connection, mut healthy_peer) = real_connection(2, &limits);
    drop(peer);

    let mut delivered_false = false;
    for _ in 0..3 {
        delivered_false |= !closed_connection.send(vec![0u8; 2048]);
        thread::sleep(Duration::from_millis(50));
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    while !delivered_false && Instant::now() < deadline {
        delivered_false = !closed_connection.send(vec![0u8; 2048]);
        thread::sleep(Duration::from_millis(20));
    }
    assert!(delivered_false, "send must report false once the writer saw the closed peer");
    assert!(closed_connection.is_closed());

    assert!(healthy_connection.send(vec![1, 2, 3]));
    assert_eq!(read_exactly(&mut healthy_peer, 3), vec![1, 2, 3]);
}

#[test]
fn slow_consumer_is_closed_without_blocking_others() {
    let limits = NetLimits {
        outbound_queue_len: 8,
        ..limits()
    };
    let (slow_connection, _silent_peer) = real_connection(1, &limits);
    let (other_connection, mut other_peer) = real_connection(2, &limits);

    let started = Instant::now();
    for _ in 0..10_000 {
        slow_connection.send(vec![7u8; 2048]);
    }
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "send blocked for {:?}",
        started.elapsed()
    );
    assert!(slow_connection.is_closed());

    assert!(other_connection.send(vec![9, 9]));
    assert_eq!(read_exactly(&mut other_peer, 2), vec![9, 9]);
}

#[test]
fn stuck_writer_times_out_and_closes() {
    let limits = NetLimits {
        write_timeout_ms: 200,
        outbound_queue_len: 100_000,
        ..limits()
    };
    let (connection, _silent_peer) = real_connection(1, &limits);
    let started = Instant::now();
    while !connection.is_closed() && started.elapsed() < Duration::from_secs(5) {
        connection.send(vec![5u8; 64 * 1024]);
        thread::sleep(Duration::from_millis(2));
    }
    assert!(connection.is_closed(), "writer must give up on a peer that never reads");
}

#[test]
fn outbound_preserves_order() {
    let limits = limits();
    let (connection, mut peer) = real_connection(1, &limits);
    let mut expected = Vec::new();
    for index in 0u8..100 {
        let message = vec![index; 16];
        expected.extend_from_slice(&message);
        assert!(connection.send(message));
    }
    assert_eq!(read_exactly(&mut peer, expected.len()), expected);
}

fn session_with_char_connection(account_id: u32, connection: &Arc<Connection>) -> Session {
    Session::create_empty(account_id, AUTH_CODE, USER_LEVEL, PV_2012).recreate_with_char_connection(connection.clone())
}

#[test]
fn find_by_connection_is_constant_time() {
    let mut sessions = Sessions::default();
    let mut connections = Vec::new();
    for index in 0..2000u32 {
        let (connection, _receiver) = Connection::detached(index as u64, loopback(1), 1);
        sessions.insert(Arc::new(session_with_char_connection(ACCOUNT_ID + index, &connection)));
        connections.push(connection);
    }
    let started = Instant::now();
    for round in 0..10_000usize {
        let index = (round * 7919) % connections.len();
        assert_eq!(
            sessions.find_by_connection(&connections[index]),
            Some((ACCOUNT_ID + index as u32, SocketRole::Char))
        );
    }
    assert!(started.elapsed() < Duration::from_millis(200), "took {:?}", started.elapsed());
}

#[test]
fn reinserting_session_unindexes_old_connection() {
    let mut sessions = Sessions::default();
    let (old_connection, _old_receiver) = detached(1);
    let (new_connection, _new_receiver) = detached(2);
    sessions.insert(Arc::new(session_with_char_connection(ACCOUNT_ID, &old_connection)));
    sessions.insert(Arc::new(session_with_char_connection(ACCOUNT_ID, &new_connection)));

    assert_eq!(sessions.find_by_connection(&old_connection), None);
    assert_eq!(
        sessions.find_by_connection(&new_connection),
        Some((ACCOUNT_ID, SocketRole::Char))
    );
}

#[test]
fn pending_simulated_session_binds_on_first_packet() {
    let mut sessions = Sessions::default();
    let simulator_addr = loopback(51234);
    sessions.insert(Arc::new(
        Session::create_empty(ACCOUNT_ID, 0, 99, PV_2012).recreate_with_character(CHAR_ID),
    ));
    sessions.add_pending_simulated(simulator_addr, ACCOUNT_ID);
    let (connection, _receiver) = Connection::detached(77, simulator_addr, 1);

    assert_eq!(sessions.find_by_connection(&connection), None);
    assert_eq!(
        sessions.bind_pending_simulated(&connection),
        Some((ACCOUNT_ID, SocketRole::Map))
    );
    assert_eq!(sessions.find_by_connection(&connection), Some((ACCOUNT_ID, SocketRole::Map)));
    assert_eq!(sessions.bind_pending_simulated(&connection), None, "pending entry is consumed");
}

fn server() -> TestServer {
    create_test_server(MockedRepository::default())
}

fn session_in_game(char_connection: &Arc<Connection>, map_connection: &Arc<Connection>) -> Session {
    session_with_char_connection(ACCOUNT_ID, char_connection)
        .recreate_with_character(CHAR_ID)
        .recreate_with_map_connection(map_connection.clone())
}

fn has_leave_events(server: &TestServer) -> bool {
    let ticks = server.queued_events();
    let removes = ticks
        .iter()
        .flatten()
        .any(|event| matches!(event, GameEvent::CharacterRemoveFromMap(remove) if remove.char_id == CHAR_ID));
    let leaves = ticks
        .iter()
        .flatten()
        .any(|event| matches!(event, GameEvent::CharacterLeaveGame((CHAR_ID, 0))));
    removes && leaves
}

#[test]
fn closing_map_connection_logs_character_out() {
    let server = server();
    server.server.state_mut().insert_character(create_character());
    let (char_connection, _char_receiver) = detached(1);
    let (map_connection, _map_receiver) = detached(2);
    server.add_session(session_in_game(&char_connection, &map_connection));

    server.server.on_connection_closed(&map_connection);

    assert!(
        has_leave_events(&server),
        "map close must schedule remove-from-map and leave-game"
    );
    assert!(server.session(ACCOUNT_ID).is_none());
}

#[test]
fn closing_char_connection_keeps_session_only_after_select() {
    let server = server();
    let (char_connection, _receiver) = detached(1);
    server.add_session(session_with_char_connection(ACCOUNT_ID, &char_connection));
    server.server.on_connection_closed(&char_connection);
    assert!(
        server.session(ACCOUNT_ID).is_none(),
        "closing at the select screen drops the session"
    );

    let (char_connection, _receiver) = detached(3);
    server.add_session(session_with_char_connection(ACCOUNT_ID, &char_connection).recreate_with_character(CHAR_ID));
    server.server.on_connection_closed(&char_connection);
    assert!(
        server.session(ACCOUNT_ID).is_some(),
        "after char select the client reopens a map connection, keep the session"
    );
}

#[test]
fn closing_stale_connection_does_not_touch_new_session() {
    let server = server();
    server.server.state_mut().insert_character(create_character());
    let (stale_connection, _stale_receiver) = detached(1);
    let (fresh_connection, _fresh_receiver) = detached(2);
    server.add_session(session_with_char_connection(ACCOUNT_ID, &stale_connection));
    server.add_session(session_with_char_connection(ACCOUNT_ID, &fresh_connection).recreate_with_character(CHAR_ID));

    server.server.on_connection_closed(&stale_connection);

    assert!(server.session(ACCOUNT_ID).is_some());
    assert!(
        server.queued_events().iter().flatten().next().is_none(),
        "no game event for a stale connection"
    );
}

#[test]
fn idle_connection_times_out() {
    let server = server();
    let limits = NetLimits {
        idle_timeout_ms: 200,
        max_connections: 1,
        ..limits()
    };
    let limiter = ConnectionLimiter::new(&limits);
    let permit = limiter.try_acquire(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1))).expect("first permit");
    let (server_side, _silent_peer) = connected_pair();
    let connection = Connection::spawn(server_side.try_clone().unwrap(), 1, &limits).unwrap();
    let notification_sender = server.test_context.client_notification_sender();
    let server_ref = server.server.clone();
    let handle = thread::spawn(move || Server::serve_connection(server_ref, server_side, connection, permit, limits, notification_sender));

    assert_eq!(join_within(handle, Duration::from_secs(2)), HandlerOutcome::Completed);
    assert!(
        limiter.try_acquire(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 2))).is_some(),
        "permit must be returned"
    );
}

#[test]
fn connection_limiter_caps_per_ip_and_total() {
    let limits = NetLimits {
        max_connections_per_ip: 1,
        max_connections: 3,
        ..limits()
    };
    let limiter = ConnectionLimiter::new(&limits);
    let ip = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));
    let first = limiter.try_acquire(ip).expect("first");
    assert!(limiter.try_acquire(ip).is_none(), "per-ip cap");
    drop(first);
    let again = limiter.try_acquire(ip).expect("permit released on drop");

    let loopback_ip = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let loopback_one = limiter.try_acquire(loopback_ip).expect("loopback exempt from per-ip cap");
    let loopback_two = limiter.try_acquire(loopback_ip).expect("loopback exempt from per-ip cap");
    assert!(
        limiter.try_acquire(loopback_ip).is_none(),
        "total cap still applies to loopback"
    );
    drop((again, loopback_one, loopback_two));
}

fn config_with_remote_login(remote_port: u16, server_port: u16) -> &'static Config {
    crate::tests::common::before_all();
    let mut config = GlobalConfigService::instance().config().clone();
    config.server.port = server_port;
    config.proxy.remote_login_server_ip = "127.0.0.1".to_string();
    config.proxy.remote_login_server_port = remote_port;
    Box::leak(Box::new(config))
}

fn login_request(pv: u32) -> Box<dyn Packet> {
    let mut packet = PacketCaLogin::new(pv);
    packet.fill_raw();
    Box::new(packet)
}

fn refuse_bytes(pv: u32) -> Vec<u8> {
    let mut packet = refuse_login_packet(pv);
    packet.fill_raw();
    packet.raw().clone()
}

#[test]
fn proxy_to_self_is_refused() {
    let self_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    self_listener.set_nonblocking(true).unwrap();
    let port = self_listener.local_addr().unwrap().port();
    let server = create_test_server_with_config(MockedRepository::default(), config_with_remote_login(port, port));
    let (connection, receiver) = detached(1);
    let pv = server.server.packetver();

    proxy_login_to(&server.server, login_request(pv).as_ref(), &connection);

    assert_eq!(receiver.try_recv().unwrap(), refuse_bytes(pv));
    assert!(self_listener.accept().is_err(), "proxy must not connect to itself");
}

#[test]
fn proxy_unreachable_remote_refuses() {
    let unused_port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let server = create_test_server_with_config(MockedRepository::default(), config_with_remote_login(unused_port, 6900));
    let (connection, receiver) = detached(1);
    let pv = server.server.packetver();

    proxy_login_to(&server.server, login_request(pv).as_ref(), &connection);

    assert_eq!(receiver.try_recv().unwrap(), refuse_bytes(pv));
}
