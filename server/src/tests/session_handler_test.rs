use std::net::TcpStream;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use packets::packets::{
    Packet, PacketChEnter, PacketChMakeChar2, PacketChSelectChar, PacketCzEnter2, PacketCzReqDisconnect2, PacketCzRequestMove,
    PacketCzRestart,
};

use crate::server::model::events::game_event::GameEvent;
use crate::server::model::session::Session;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::tests::common::character_helper::create_character;
use crate::tests::common::mocked_repository::MockedRepository;
use crate::tests::common::server_helper::{
    HandlerOutcome, TestServer, create_test_server, join_within, peer_sees_closed_connection, socket_pair,
};

const ACCOUNT_ID: u32 = 2000000;
const CHAR_ID: u32 = 150000;
const AUTH_CODE: i32 = 42;
const USER_LEVEL: u32 = 7;
const HANDLER_TIME_LIMIT: Duration = Duration::from_secs(1);
const HC_REFUSE_ENTER: [u8; 2] = [0x6C, 0x00];

fn packetver() -> u32 {
    GlobalConfigService::instance().packetver()
}

fn server() -> TestServer {
    create_test_server(MockedRepository::default())
}

fn char_session() -> Session {
    Session::create_empty(ACCOUNT_ID, AUTH_CODE, USER_LEVEL, packetver())
}

fn session_with_char_socket(char_socket: &Arc<RwLock<TcpStream>>) -> Session {
    char_session().recreate_with_char_socket(char_socket.clone())
}

fn session_in_game(char_socket: &Arc<RwLock<TcpStream>>, map_socket: &Arc<RwLock<TcpStream>>) -> Session {
    session_with_char_socket(char_socket)
        .recreate_with_character(CHAR_ID)
        .recreate_with_map_socket(map_socket.clone())
}

fn put_character_in_game(server: &TestServer) {
    server.server.state_mut().insert_character(create_character());
}

fn ch_enter(aid: u32, auth_code: i32) -> Box<dyn Packet> {
    let mut packet = PacketChEnter::new(packetver());
    packet.set_aid(aid);
    packet.set_auth_code(auth_code);
    packet.set_user_level(USER_LEVEL);
    Box::new(packet)
}

fn cz_enter2(aid: u32, gid: u32, auth_code: i32) -> Box<dyn Packet> {
    let mut packet = PacketCzEnter2::new(packetver());
    packet.set_aid(aid);
    packet.set_gid(gid);
    packet.set_auth_code(auth_code);
    Box::new(packet)
}

fn ch_select_char(char_num: u8) -> Box<dyn Packet> {
    let mut packet = PacketChSelectChar::new(packetver());
    packet.set_char_num(char_num);
    Box::new(packet)
}

fn ch_make_char2() -> Box<dyn Packet> {
    let mut packet = PacketChMakeChar2::new(packetver());
    let mut name = ['\0'; 24];
    "Bob".chars().enumerate().for_each(|(i, c)| name[i] = c);
    packet.set_name(name);
    packet.set_head(1);
    Box::new(packet)
}

fn run(
    server: &TestServer,
    socket: &Arc<RwLock<TcpStream>>,
    make_packet: impl FnOnce() -> Box<dyn Packet> + Send + 'static,
) -> HandlerOutcome {
    join_within(server.dispatch(socket, make_packet), HANDLER_TIME_LIMIT)
}

fn sessions_poisoned(server: &TestServer) -> bool {
    server.server.state().sessions().is_poisoned()
}

fn same_socket(left: &Option<Arc<RwLock<TcpStream>>>, right: &Arc<RwLock<TcpStream>>) -> bool {
    left.as_ref().is_some_and(|socket| Arc::ptr_eq(socket, right))
}

#[test]
fn ch_enter_with_wrong_auth_code_refuses_without_touching_victim_session() {
    let server = server();
    let (victim_socket, _victim_peer) = socket_pair();
    server.add_session(session_with_char_socket(&victim_socket));
    let (attacker_socket, _attacker_peer) = socket_pair();

    let outcome = run(&server, &attacker_socket, || ch_enter(ACCOUNT_ID, AUTH_CODE - 1));

    assert_eq!(outcome, HandlerOutcome::Completed);
    let session = server.session(ACCOUNT_ID).expect("victim session must survive");
    assert!(
        same_socket(&session.char_server_socket, &victim_socket),
        "victim char socket was replaced"
    );
    let responses = server.drain_responses();
    assert_eq!(responses.len(), 1);
    assert_eq!(responses[0][..2], HC_REFUSE_ENTER);
}

#[test]
fn enter2_with_wrong_auth_code_closes_only_caller() {
    let server = server();
    let (victim_socket, _victim_peer) = socket_pair();
    server.add_session(session_with_char_socket(&victim_socket).recreate_with_character(CHAR_ID));
    let (attacker_socket, mut attacker_peer) = socket_pair();

    let outcome = run(&server, &attacker_socket, || cz_enter2(ACCOUNT_ID, CHAR_ID, AUTH_CODE - 1));

    assert_eq!(outcome, HandlerOutcome::Completed);
    assert!(peer_sees_closed_connection(&mut attacker_peer), "caller socket must be closed");
    let session = server.session(ACCOUNT_ID).expect("victim session must survive");
    assert!(same_socket(&session.char_server_socket, &victim_socket));
}

#[test]
fn enter2_before_char_select_is_rejected_without_poisoning() {
    let server = server();
    let (char_socket, _char_peer) = socket_pair();
    server.add_session(session_with_char_socket(&char_socket));
    let (map_socket, mut map_peer) = socket_pair();

    let outcome = run(&server, &map_socket, || cz_enter2(ACCOUNT_ID, CHAR_ID, AUTH_CODE));

    assert_eq!(outcome, HandlerOutcome::Completed);
    assert!(!sessions_poisoned(&server), "sessions lock was poisoned by client input");
    server.server.state().add_session(
        ACCOUNT_ID + 1,
        Arc::new(Session::create_empty(ACCOUNT_ID + 1, 1, 1, packetver())),
    );
    assert!(peer_sees_closed_connection(&mut map_peer));
}

fn cz_restart() -> Box<dyn Packet> {
    Box::new(PacketCzRestart::new(packetver()))
}

fn cz_req_disconnect2() -> Box<dyn Packet> {
    Box::new(PacketCzReqDisconnect2::new(packetver()))
}

fn assert_nothing_happened(server: &TestServer) {
    assert!(!sessions_poisoned(server), "sessions lock was poisoned");
    assert!(server.drain_responses().is_empty(), "dropped packet must not be answered");
    assert!(
        server.queued_events().iter().all(|tick| tick.is_empty()),
        "dropped packet must not schedule events"
    );
}

#[test]
fn enter2_with_foreign_gid_is_rejected() {
    let server = server();
    put_character_in_game(&server);
    let (char_socket, _char_peer) = socket_pair();
    server.add_session(session_with_char_socket(&char_socket).recreate_with_character(CHAR_ID));
    let (map_socket, mut map_peer) = socket_pair();

    let outcome = run(&server, &map_socket, || cz_enter2(ACCOUNT_ID, CHAR_ID + 1, AUTH_CODE));

    assert_eq!(outcome, HandlerOutcome::Completed);
    let session = server.session(ACCOUNT_ID).expect("session must survive");
    assert!(session.map_server_socket.is_none(), "foreign gid must not attach a map socket");
    assert!(peer_sees_closed_connection(&mut map_peer));
}

#[test]
fn restart_before_char_select_is_dropped() {
    let server = server();
    let (char_socket, _char_peer) = socket_pair();
    server.add_session(session_with_char_socket(&char_socket));

    let outcome = run(&server, &char_socket, cz_restart);

    assert_eq!(outcome, HandlerOutcome::Completed);
    assert_nothing_happened(&server);
    assert!(server.session(ACCOUNT_ID).unwrap().char_id.is_none());
}

#[test]
fn disconnect_before_char_select_is_dropped() {
    let server = server();
    let (char_socket, _char_peer) = socket_pair();
    server.add_session(session_with_char_socket(&char_socket));

    let outcome = run(&server, &char_socket, cz_req_disconnect2);

    assert_eq!(outcome, HandlerOutcome::Completed);
    assert_nothing_happened(&server);
    assert!(server.session(ACCOUNT_ID).is_some(), "session must survive a dropped packet");
}

#[test]
fn map_packet_without_character_in_game_is_dropped() {
    let server = server();
    let (char_socket, _char_peer) = socket_pair();
    let (map_socket, _map_peer) = socket_pair();
    server.add_session(session_in_game(&char_socket, &map_socket));

    let outcome = run(&server, &map_socket, || Box::new(PacketCzRequestMove::new(packetver())));

    assert_eq!(outcome, HandlerOutcome::Completed);
    assert_nothing_happened(&server);
}

#[test]
fn char_packet_on_map_socket_is_dropped() {
    let server = server();
    put_character_in_game(&server);
    let (char_socket, _char_peer) = socket_pair();
    let (map_socket, _map_peer) = socket_pair();
    server.add_session(session_in_game(&char_socket, &map_socket));

    let outcome = run(&server, &map_socket, ch_make_char2);

    assert_eq!(outcome, HandlerOutcome::Completed);
    assert_nothing_happened(&server);
    assert_eq!(server.repository.character_insert_calls(), 0);
    assert_eq!(server.repository.character_fetch_calls(), 0);
}

#[test]
fn select_char_while_in_game_does_not_replace_live_character() {
    let server = create_test_server(MockedRepository::with_stored_char(CHAR_ID as i32, "unmapped_test_map"));
    put_character_in_game(&server);
    server.server.state_mut().characters_mut().get_mut(&CHAR_ID).unwrap().status.zeny = 777;
    let (char_socket, _char_peer) = socket_pair();
    server.add_session(session_with_char_socket(&char_socket).recreate_with_character(CHAR_ID));

    let outcome = run(&server, &char_socket, || ch_select_char(0));

    assert_eq!(outcome, HandlerOutcome::Completed);
    assert_eq!(server.server.state().get_character(CHAR_ID).unwrap().status.zeny, 777);
    assert!(server.drain_responses().is_empty());
}

#[test]
fn select_char_on_empty_slot_refuses() {
    let server = create_test_server(MockedRepository::with_empty_char_slots());
    let (char_socket, _char_peer) = socket_pair();
    server.add_session(session_with_char_socket(&char_socket));

    let outcome = run(&server, &char_socket, || ch_select_char(5));

    assert_eq!(outcome, HandlerOutcome::Completed);
    let responses = server.drain_responses();
    assert_eq!(responses.len(), 1);
    assert_eq!(responses[0][..2], HC_REFUSE_ENTER);
    assert!(server.server.state().get_character(CHAR_ID).is_none());
}

#[test]
fn disconnect_in_game_schedules_leave_game() {
    let server = server();
    put_character_in_game(&server);
    let (char_socket, _char_peer) = socket_pair();
    let (map_socket, _map_peer) = socket_pair();
    server.add_session(session_in_game(&char_socket, &map_socket));

    let outcome = run(&server, &map_socket, cz_req_disconnect2);

    assert_eq!(outcome, HandlerOutcome::Completed);
    let ticks = server.queued_events();
    assert!(
        ticks.get(1).is_some_and(|events| events
            .iter()
            .any(|event| matches!(event, GameEvent::CharacterRemoveFromMap(remove) if remove.char_id == CHAR_ID))),
        "tick 1 must remove the character from its map: {ticks:?}"
    );
    assert!(
        ticks.get(2).is_some_and(|events| events
            .iter()
            .any(|event| matches!(event, GameEvent::CharacterLeaveGame((CHAR_ID, 0))))),
        "tick 2 must make the character leave the game: {ticks:?}"
    );
    assert!(server.session(ACCOUNT_ID).is_none());
}

#[test]
fn simulated_session_still_selects_and_enters() {
    let server = create_test_server(MockedRepository::with_stored_char(CHAR_ID as i32, "unmapped_test_map"));
    let (server_side_socket, simulator_socket) = socket_pair();
    let simulator_socket = Arc::new(RwLock::new(simulator_socket));
    server.add_session(Session::create_with_map_socket_and_char_id(
        ACCOUNT_ID,
        CHAR_ID,
        packetver(),
        simulator_socket,
    ));

    let select = run(&server, &server_side_socket, || ch_select_char(0));
    assert_eq!(select, HandlerOutcome::Completed);
    assert!(
        server.server.state().get_character(CHAR_ID).is_some(),
        "simulated select must load the character"
    );

    let enter = run(&server, &server_side_socket, || cz_enter2(ACCOUNT_ID, CHAR_ID, 0));
    assert_eq!(enter, HandlerOutcome::Completed);
    assert!(
        server
            .queued_events()
            .iter()
            .flatten()
            .any(|event| matches!(event, GameEvent::CharacterJoinGame(CHAR_ID))),
        "simulated enter must join the game"
    );
}
