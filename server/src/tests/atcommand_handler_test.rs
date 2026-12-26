use std::sync::Arc;

use configuration::configuration::CityConfig;
use packets::packets::{Packet, PacketCzPlayerChat};

use crate::server::model::events::game_event::{CharacterChangeLevel, GameEvent};
use crate::server::model::session::Session;
use crate::server::request_handler::atcommand::{can_use_atcommand, city_index, find_city, handle_atcommand};
use crate::tests::common::character_helper::create_character;
use crate::tests::common::mocked_repository::MockedRepository;
use crate::tests::common::server_helper::{TestServer, create_test_server};

const ACCOUNT_ID: u32 = 2000000;
const CHAR_ID: u32 = 150000;
const CITIES_LEN: usize = 27;

fn city(name: &str) -> CityConfig {
    CityConfig {
        name: name.to_string(),
        x: 1,
        y: 2,
    }
}

fn cities() -> Vec<CityConfig> {
    ["prontera", "morroc", "geffen"].into_iter().map(city).collect()
}

fn chat(msg: &str) -> PacketCzPlayerChat {
    let mut packet = PacketCzPlayerChat::new();
    packet.set_msg(msg.to_string());
    packet
}

fn send_atcommand(server: &TestServer, group_id: i16, msg: &str) -> Vec<Vec<u8>> {
    server
        .server
        .state_mut()
        .insert_character(create_character())
        .unwrap_or_else(|_| panic!("character inserted"));
    let connection = server.connection();
    let session = Arc::new(Session::create_empty(ACCOUNT_ID, 1, 1, group_id).recreate_with_character(CHAR_ID));
    let packet = chat(msg);
    handle_atcommand(
        &server.server,
        server.request_with_session(&connection, &packet, session),
        &packet,
    );
    server.drain_responses()
}

fn contains_text(raw: &[u8], text: &str) -> bool {
    raw.windows(text.len()).any(|window| window == text.as_bytes())
}

fn queued_level_changes(server: &TestServer) -> Vec<CharacterChangeLevel> {
    server
        .queued_events()
        .into_iter()
        .flatten()
        .filter_map(|event| match event {
            GameEvent::CharacterChangeLevel(change) => Some(change),
            _ => None,
        })
        .collect()
}

#[test]
fn atcommand_denied_below_min_group() {
    assert!(!can_use_atcommand(0, 99));
    assert!(!can_use_atcommand(98, 99));
    assert!(!can_use_atcommand(-1, 99));
}

#[test]
fn atcommand_allowed_at_or_above_min_group() {
    assert!(can_use_atcommand(99, 99));
    assert!(can_use_atcommand(100, 99));
}

#[test]
fn go_index_bounds() {
    assert_eq!(city_index("0", CITIES_LEN), Some(0));
    assert_eq!(city_index("26", CITIES_LEN), Some(26));
    assert_eq!(city_index("27", CITIES_LEN), None);
    assert_eq!(city_index("99999999999999999999999", CITIES_LEN), None);
}

#[test]
fn go_negative_index_is_rejected() {
    assert_eq!(city_index("-1", CITIES_LEN), None);
    assert_eq!(city_index("-128", CITIES_LEN), None);
}

#[test]
fn find_city_by_index_or_alias() {
    let cities = cities();

    assert!(find_city(&cities, "-1").is_none());
    assert_eq!(find_city(&cities, "morocc").unwrap().name, "morroc");
    assert_eq!(find_city(&cities, "2").unwrap().name, "geffen");
    assert_eq!(find_city(&cities, "prontera").unwrap().name, "prontera");
}

#[test]
fn non_gm_atcommand_is_rejected_like_unknown() {
    let server = create_test_server(MockedRepository::default());

    let responses = send_atcommand(&server, 0, "admin1 : @setblvl 99");

    assert!(queued_level_changes(&server).is_empty());
    assert_eq!(responses.len(), 1);
    assert!(contains_text(&responses[0], "@setblvl is an Unknown Command."));
}

#[test]
fn gm_atcommand_is_executed() {
    let server = create_test_server(MockedRepository::default());

    send_atcommand(&server, 99, "admin1 : @setblvl 99");

    assert_eq!(
        queued_level_changes(&server),
        vec![CharacterChangeLevel {
            char_id: CHAR_ID,
            set_level: Some(99),
            add_level: None,
        }]
    );
}
