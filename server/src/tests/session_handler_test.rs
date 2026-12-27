use std::sync::Arc;
use std::time::Duration;

use packets::packets::{
    Packet, PacketChEnter, PacketChMakeChar, PacketChSelectChar, PacketCzEnter, PacketCzPing, PacketCzReqDisconnect, PacketCzReqName,
    PacketCzRequestMove, PacketCzRequestTime, PacketCzRestart, PacketCzUseItem,
};
use packets::parse_client_packet;

use crate::server::boot::check_packetver;
use crate::server::model::connection::Connection;
use crate::server::model::events::game_event::GameEvent;
use crate::server::model::session::Session;
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::tests::common::character_helper::create_character;
use crate::tests::common::map_instance_helper::create_named_map_instance;
use crate::tests::common::mob_helper::create_mob;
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

fn server() -> TestServer {
    create_test_server(MockedRepository::default())
}

fn char_session() -> Session {
    Session::create_empty(ACCOUNT_ID, AUTH_CODE, USER_LEVEL, 0)
}

fn session_with_char_connection(char_connection: &Arc<Connection>) -> Session {
    char_session().recreate_with_char_connection(char_connection.clone())
}

fn session_in_game(char_connection: &Arc<Connection>, map_connection: &Arc<Connection>) -> Session {
    session_with_char_connection(char_connection)
        .recreate_with_character(CHAR_ID)
        .recreate_with_map_connection(map_connection.clone())
}

fn put_character_in_game(server: &TestServer) {
    server
        .server
        .state_mut()
        .insert_character(create_character())
        .unwrap_or_else(|_| panic!("character inserted"));
}

fn ch_enter(aid: u32, auth_code: i32) -> Box<dyn Packet> {
    let mut packet = PacketChEnter::new();
    packet.set_aid(aid);
    packet.set_auth_code(auth_code);
    packet.set_user_level(USER_LEVEL);
    Box::new(packet)
}

fn cz_enter2(aid: u32, gid: u32, auth_code: i32) -> Box<dyn Packet> {
    let mut packet = PacketCzEnter::new();
    packet.set_aid(aid);
    packet.set_gid(gid);
    packet.set_auth_code(auth_code);
    Box::new(packet)
}

fn ch_select_char(char_num: u8) -> Box<dyn Packet> {
    let mut packet = PacketChSelectChar::new();
    packet.set_char_num(char_num);
    Box::new(packet)
}

fn ch_make_char2() -> Box<dyn Packet> {
    let mut packet = PacketChMakeChar::new();
    let mut name = ['\0'; 24];
    "Bob".chars().enumerate().for_each(|(i, c)| name[i] = c);
    packet.set_name(name);
    packet.set_head(1);
    Box::new(packet)
}

fn run(server: &TestServer, socket: &Arc<Connection>, make_packet: impl FnOnce() -> Box<dyn Packet> + Send + 'static) -> HandlerOutcome {
    join_within(server.dispatch(socket, make_packet), HANDLER_TIME_LIMIT)
}

fn sessions_poisoned(server: &TestServer) -> bool {
    server.server.sessions().is_poisoned()
}

fn same_connection(left: &Option<Arc<Connection>>, right: &Arc<Connection>) -> bool {
    left.as_ref().is_some_and(|connection| Arc::ptr_eq(connection, right))
}

#[test]
fn ch_enter_with_wrong_auth_code_refuses_without_touching_victim_session() {
    let server = server();
    let victim_connection = server.connection();
    server.add_session(session_with_char_connection(&victim_connection));
    let attacker_connection = server.connection();

    let outcome = run(&server, &attacker_connection, || ch_enter(ACCOUNT_ID, AUTH_CODE - 1));

    assert_eq!(outcome, HandlerOutcome::Completed);
    let session = server.session(ACCOUNT_ID).expect("victim session must survive");
    assert!(
        same_connection(&session.char_server_socket, &victim_connection),
        "victim char socket was replaced"
    );
    let responses = server.drain_responses();
    assert_eq!(responses.len(), 1);
    assert_eq!(responses[0][..2], HC_REFUSE_ENTER);
}

#[test]
fn enter2_with_wrong_auth_code_closes_only_caller() {
    let server = server();
    let victim_connection = server.connection();
    server.add_session(session_with_char_connection(&victim_connection).recreate_with_character(CHAR_ID));
    let (attacker_connection, mut attacker_peer) = socket_pair();

    let outcome = run(&server, &attacker_connection, || cz_enter2(ACCOUNT_ID, CHAR_ID, AUTH_CODE - 1));

    assert_eq!(outcome, HandlerOutcome::Completed);
    assert!(peer_sees_closed_connection(&mut attacker_peer), "caller socket must be closed");
    let session = server.session(ACCOUNT_ID).expect("victim session must survive");
    assert!(same_connection(&session.char_server_socket, &victim_connection));
}

#[test]
fn enter2_before_char_select_is_rejected_without_poisoning() {
    let server = server();
    let char_connection = server.connection();
    server.add_session(session_with_char_connection(&char_connection));
    let (map_connection, mut map_peer) = socket_pair();

    let outcome = run(&server, &map_connection, || cz_enter2(ACCOUNT_ID, CHAR_ID, AUTH_CODE));

    assert_eq!(outcome, HandlerOutcome::Completed);
    assert!(!sessions_poisoned(&server), "sessions lock was poisoned by client input");
    server.server.add_session(Arc::new(Session::create_empty(ACCOUNT_ID + 1, 1, 1, 0)));
    assert!(peer_sees_closed_connection(&mut map_peer));
}

fn cz_restart() -> Box<dyn Packet> {
    Box::new(PacketCzRestart::new())
}

fn cz_req_disconnect() -> Box<dyn Packet> {
    Box::new(PacketCzReqDisconnect::new())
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
    let char_connection = server.connection();
    server.add_session(session_with_char_connection(&char_connection).recreate_with_character(CHAR_ID));
    let (map_connection, mut map_peer) = socket_pair();

    let outcome = run(&server, &map_connection, || cz_enter2(ACCOUNT_ID, CHAR_ID + 1, AUTH_CODE));

    assert_eq!(outcome, HandlerOutcome::Completed);
    let session = server.session(ACCOUNT_ID).expect("session must survive");
    assert!(
        session.map_server_socket.is_none(),
        "foreign gid must not attach a map connection"
    );
    assert!(peer_sees_closed_connection(&mut map_peer));
}

#[test]
fn restart_before_char_select_is_dropped() {
    let server = server();
    let char_connection = server.connection();
    server.add_session(session_with_char_connection(&char_connection));

    let outcome = run(&server, &char_connection, cz_restart);

    assert_eq!(outcome, HandlerOutcome::Completed);
    assert_nothing_happened(&server);
    assert!(server.session(ACCOUNT_ID).unwrap().char_id.is_none());
}

#[test]
fn disconnect_before_char_select_is_dropped() {
    let server = server();
    let char_connection = server.connection();
    server.add_session(session_with_char_connection(&char_connection));

    let outcome = run(&server, &char_connection, cz_req_disconnect);

    assert_eq!(outcome, HandlerOutcome::Completed);
    assert_nothing_happened(&server);
    assert!(server.session(ACCOUNT_ID).is_some(), "session must survive a dropped packet");
}

#[test]
fn map_packet_without_character_in_game_is_dropped() {
    let server = server();
    let char_connection = server.connection();
    let map_connection = server.connection();
    server.add_session(session_in_game(&char_connection, &map_connection));

    let outcome = run(&server, &map_connection, || Box::new(PacketCzRequestMove::new()));

    assert_eq!(outcome, HandlerOutcome::Completed);
    assert_nothing_happened(&server);
}

#[test]
fn char_packet_on_map_socket_is_dropped() {
    let server = server();
    put_character_in_game(&server);
    let char_connection = server.connection();
    let map_connection = server.connection();
    server.add_session(session_in_game(&char_connection, &map_connection));

    let outcome = run(&server, &map_connection, ch_make_char2);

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
    let char_connection = server.connection();
    server.add_session(session_with_char_connection(&char_connection).recreate_with_character(CHAR_ID));

    let outcome = run(&server, &char_connection, || ch_select_char(0));

    assert_eq!(outcome, HandlerOutcome::Completed);
    assert_eq!(server.server.state().get_character(CHAR_ID).unwrap().status.zeny, 777);
    assert!(server.drain_responses().is_empty());
}

#[test]
fn select_char_on_empty_slot_refuses() {
    let server = create_test_server(MockedRepository::with_empty_char_slots());
    let char_connection = server.connection();
    server.add_session(session_with_char_connection(&char_connection));

    let outcome = run(&server, &char_connection, || ch_select_char(5));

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
    let char_connection = server.connection();
    let map_connection = server.connection();
    server.add_session(session_in_game(&char_connection, &map_connection));

    let outcome = run(&server, &map_connection, cz_req_disconnect);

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
    let (server_side_connection, simulator_socket) = socket_pair();
    server.add_session(Session::create_simulated(ACCOUNT_ID, CHAR_ID));
    server.add_pending_simulated(simulator_socket.local_addr().unwrap(), ACCOUNT_ID);

    let select = run(&server, &server_side_connection, || ch_select_char(0));
    assert_eq!(select, HandlerOutcome::Completed);
    assert!(
        server.server.state().get_character(CHAR_ID).is_some(),
        "simulated select must load the character"
    );

    let enter = run(&server, &server_side_connection, || cz_enter2(ACCOUNT_ID, CHAR_ID, 0));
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

const MOB_MAP: &str = "reqname";
const MOB_ID: u32 = 82_322;

#[test]
fn packetver_mismatch_is_rejected_at_boot() {
    assert!(check_packetver(20111102).is_err());
    assert!(check_packetver(packets::PACKETVER).is_ok());
}

#[test]
fn time_request_is_answered_and_ping_is_ignored() {
    let server = server();
    put_character_in_game(&server);
    let char_connection = server.connection();
    let map_connection = server.connection();
    server.add_session(session_in_game(&char_connection, &map_connection));

    let outcome = run(&server, &map_connection, || Box::new(PacketCzRequestTime::new()));
    assert_eq!(outcome, HandlerOutcome::Completed);
    let answered = server.drain_responses();
    assert_eq!(answered.len(), 1);
    assert_eq!(answered[0][..2], [0x7F, 0x00]);

    let outcome = run(&server, &map_connection, || Box::new(PacketCzPing::new()));
    assert_eq!(outcome, HandlerOutcome::Completed);
    assert!(server.drain_responses().is_empty());
}

#[test]
fn cz_req_disconnect_is_handled_and_acked() {
    let server = server();
    put_character_in_game(&server);
    let char_connection = server.connection();
    let map_connection = server.connection();
    server.add_session(session_in_game(&char_connection, &map_connection));

    let outcome = run(&server, &map_connection, || {
        parse_client_packet(&[0x8A, 0x01, 0x00, 0x00]).unwrap()
    });

    assert_eq!(outcome, HandlerOutcome::Completed);
    assert_eq!(server.drain_responses(), vec![vec![0x8B, 0x01, 0x00, 0x00]]);
    assert!(server.session(ACCOUNT_ID).is_none(), "session must be removed on disconnect");
    assert!(
        server
            .queued_events()
            .iter()
            .flatten()
            .any(|event| matches!(event, GameEvent::CharacterLeaveGame((CHAR_ID, _)))),
        "character must be scheduled to leave the game"
    );
}

#[test]
fn reqname_reply_is_zc_ack_reqnameall() {
    let server = server();
    let mob = create_mob(MOB_ID, "PORING");
    let mob_name = mob.name_english.to_string();
    let instance = create_named_map_instance(
        MOB_MAP,
        server.test_context.client_notification_sender(),
        Arc::new(TasksQueue::new()),
    );
    instance.state_mut().insert_mob(mob);
    instance.publish_view();
    server
        .server
        .state_mut()
        .map_instances_mut()
        .entry(MOB_MAP.to_string())
        .or_default()
        .push(Arc::new(instance));
    let mut character = create_character();
    character.set_current_map(MOB_MAP.to_string(), 0);
    server
        .server
        .state_mut()
        .insert_character(character)
        .unwrap_or_else(|_| panic!("character inserted"));
    let char_connection = server.connection();
    let map_connection = server.connection();
    server.add_session(session_in_game(&char_connection, &map_connection));

    let outcome = run(&server, &map_connection, || {
        let mut packet = PacketCzReqName::new();
        packet.set_aid(MOB_ID);
        Box::new(packet)
    });

    assert_eq!(outcome, HandlerOutcome::Completed);
    let responses = server.drain_responses();
    assert_eq!(responses.len(), 1);
    let reply = &responses[0];
    assert_eq!(u16::from_le_bytes([reply[0], reply[1]]), 0x0195);
    assert_eq!(u32::from_le_bytes([reply[2], reply[3], reply[4], reply[5]]), MOB_ID);
    let cname: String = reply[6..30].iter().take_while(|b| **b != 0).map(|b| *b as char).collect();
    assert_eq!(cname, mob_name);
}

#[test]
fn handle_player_use_item_should_reject_index_equal_to_max_inventory() {
    let server = server();
    put_character_in_game(&server);
    let char_connection = server.connection();
    let map_connection = server.connection();
    server.add_session(session_in_game(&char_connection, &map_connection));
    let max_inventory = GlobalConfigService::instance().config().game.max_inventory;

    let outcome = run(&server, &map_connection, move || {
        let mut packet = PacketCzUseItem::new();
        packet.set_index(max_inventory);
        packet.set_aid(CHAR_ID);
        packet.fill_raw();
        Box::new(packet)
    });

    assert_eq!(outcome, HandlerOutcome::Completed);
    assert_eq!(server.drain_responses().len(), 1, "a failed ZcUseItemAck is expected");
    assert!(
        !server
            .queued_events()
            .iter()
            .flatten()
            .any(|event| matches!(event, GameEvent::CharacterUseItem(_))),
        "no CharacterUseItem must be queued"
    );
}

#[test]
fn session_keeps_group_id_across_recreate() {
    let server = server();
    let char_connection = server.connection();
    let map_connection = server.connection();
    let session = Session::create_empty(ACCOUNT_ID, AUTH_CODE, USER_LEVEL, 99);

    let recreated = [
        session.recreate_with_char_connection(char_connection.clone()),
        session.recreate_with_map_connection(map_connection.clone()),
        session.recreate_with_character(CHAR_ID),
        session
            .recreate_with_character(CHAR_ID)
            .recreate_with_map_connection(map_connection.clone())
            .recreate_without_character(),
        session.snapshot(),
    ];

    assert_eq!(session.group_id, 99);
    assert!(recreated.iter().all(|recreated| recreated.group_id == 99));
    assert_eq!(Session::create_simulated(ACCOUNT_ID, CHAR_ID).group_id, 0);
}
