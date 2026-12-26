use std::sync::Arc;
use std::thread;
use std::time::Duration;

use packets::packets::{Packet, PacketCzPlayerChat, PacketZcNotifyChat, PacketZcNotifyPlayerChat};
use packets::parse_server_packet;

use crate::server::model::events::client_notification::{AreaNotificationRangeType, Notification};
use crate::server::model::session::Session;
use crate::server::request_handler::chat::handle_chat;
use crate::server::state::character::Character;
use crate::tests::common::character_helper::create_character;
use crate::tests::common::mocked_repository::MockedRepository;
use crate::tests::common::server_helper::{TestServer, create_test_server};

const SENDER_ID: u32 = 150_000;
const LISTENER_ID: u32 = 150_001;
const SENDER_ACCOUNT_ID: u32 = 2_000_000;
const GM_GROUP_ID: i16 = 99;
const MAP: &str = "prontera";
const ZC_NOTIFY_CHAT_ID: i16 = 0x8D;
const ZC_NOTIFY_PLAYERCHAT_ID: i16 = 0x8E;

fn character(char_id: u32, name: &str, x: u16) -> Character {
    let mut character = create_character();
    character.char_id = char_id;
    character.account_id = char_id + 1_000_000;
    character.name = name.to_string();
    character.x = x;
    character.y = 100;
    character.set_current_map(MAP.to_string(), 0);
    character
}

fn server_with_two_characters() -> TestServer {
    let server = create_test_server(MockedRepository::default());
    server
        .server
        .state_mut()
        .insert_character(character(SENDER_ID, "A", 100))
        .unwrap_or_else(|_| panic!("character inserted"));
    server
        .server
        .state_mut()
        .insert_character(character(LISTENER_ID, "B", 105))
        .unwrap_or_else(|_| panic!("character inserted"));
    server
}

fn send_chat(server: &TestServer, char_id: u32, msg: &str) {
    let mut packet = PacketCzPlayerChat::new();
    packet.set_msg(msg.to_string());
    packet.fill_raw();
    let connection = server.connection();
    let session = Arc::new(Session::create_empty(SENDER_ACCOUNT_ID, 42, 7, GM_GROUP_ID).recreate_with_character(char_id));
    let request = server.request_with_session(&connection, &packet, session);
    handle_chat(&server.server, request);
}

fn sent(server: &TestServer) -> Vec<Notification> {
    let received = server.test_context.received_notification();
    let mut previous_len = usize::MAX;
    for _ in 0..100 {
        thread::sleep(Duration::from_millis(20));
        let len = received.lock().unwrap().len();
        if len == previous_len {
            break;
        }
        previous_len = len;
    }
    let notifications = received.lock().unwrap().clone();
    notifications
}

fn raw_of(notification: &Notification) -> Vec<u8> {
    match notification {
        Notification::Area(area) => area.packet.clone(),
        Notification::Char(char_notification) => char_notification.serialized_packet().clone(),
    }
}

fn area_chats(
    notifications: &[Notification],
) -> Vec<(
    &crate::server::model::events::client_notification::AreaNotification,
    PacketZcNotifyChat,
)> {
    notifications
        .iter()
        .filter_map(|notification| match notification {
            Notification::Area(area) if area.packet.len() > 1 && area.packet[..2] == [0x8D, 0x00] => {
                let parsed = parse_server_packet(&area.packet).unwrap();
                let chat = parsed.as_any().downcast_ref::<PacketZcNotifyChat>().unwrap().clone();
                Some((area, chat))
            }
            _ => None,
        })
        .collect()
}

fn player_chats(notifications: &[Notification]) -> Vec<(u32, PacketZcNotifyPlayerChat)> {
    notifications
        .iter()
        .filter_map(|notification| match notification {
            Notification::Char(char_notification) if char_notification.serialized_packet()[..2] == [0x8E, 0x00] => {
                let parsed = parse_server_packet(char_notification.serialized_packet()).unwrap();
                let chat = parsed.as_any().downcast_ref::<PacketZcNotifyPlayerChat>().unwrap().clone();
                Some((char_notification.char_id(), chat))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn public_chat_is_relayed_to_area_and_echoed_to_sender() {
    let server = server_with_two_characters();

    send_chat(&server, SENDER_ID, "A : hi\0");

    let notifications = sent(&server);
    let area = area_chats(&notifications);
    assert_eq!(area.len(), 1);
    let (area_notification, chat) = &area[0];
    assert_eq!(chat.gid, SENDER_ID);
    assert_eq!(chat.msg, "A : hi");
    assert!(area_notification.packet.ends_with(b"A : hi\0"));
    let expected_map = server.on_state(|state| state.get_character(SENDER_ID).unwrap().current_map_name().clone());
    assert_eq!(area_notification.map_name, expected_map);
    assert_eq!(area_notification.map_instance_id, 0);
    assert_eq!(
        area_notification.range_type,
        AreaNotificationRangeType::Fov {
            x: 100,
            y: 100,
            exclude_id: Some(SENDER_ID)
        }
    );
    let echo = player_chats(&notifications);
    assert_eq!(echo.len(), 1);
    assert_eq!(echo[0].0, SENDER_ID);
    assert_eq!(echo[0].1.msg, "A : hi");
}

#[test]
fn public_chat_packets_have_correct_length() {
    let server = server_with_two_characters();

    send_chat(&server, SENDER_ID, "A : hi\0");

    let notifications = sent(&server);
    let msg_len = "A : hi\0".len();
    let area_raw = notifications
        .iter()
        .filter(|n| matches!(n, Notification::Area(_)))
        .map(raw_of)
        .next()
        .expect("area notification");
    assert_eq!(area_raw.len(), 8 + msg_len);
    let area_packet = parse_server_packet(&area_raw).unwrap();
    let area_chat = area_packet.as_any().downcast_ref::<PacketZcNotifyChat>().unwrap();
    assert_eq!(area_chat.packet_id, ZC_NOTIFY_CHAT_ID);
    assert_eq!(area_chat.packet_length as usize, 8 + msg_len);
    let echo_raw = notifications
        .iter()
        .filter(|n| matches!(n, Notification::Char(_)))
        .map(raw_of)
        .next()
        .expect("char notification");
    assert_eq!(echo_raw.len(), 4 + msg_len);
    let echo_packet = parse_server_packet(&echo_raw).unwrap();
    let echo_chat = echo_packet.as_any().downcast_ref::<PacketZcNotifyPlayerChat>().unwrap();
    assert_eq!(echo_chat.packet_id, ZC_NOTIFY_PLAYERCHAT_ID);
    assert_eq!(echo_chat.packet_length as usize, 4 + msg_len);
}

#[test]
fn atcommand_is_not_relayed() {
    let server = server_with_two_characters();

    send_chat(&server, SENDER_ID, "A : @rates");

    let notifications = sent(&server);
    assert!(area_chats(&notifications).is_empty());
    let responses = server.drain_responses();
    assert_eq!(responses.len(), 1, "atcommand reply must still reach the sender");
    let reply = parse_server_packet(&responses[0]).unwrap();
    let reply = reply.as_any().downcast_ref::<PacketZcNotifyPlayerChat>().unwrap();
    assert!(reply.msg.starts_with("Experience rates"));
}

#[test]
fn chat_from_character_not_in_game_is_ignored() {
    let server = create_test_server(MockedRepository::default());

    send_chat(&server, SENDER_ID, "A : hi\0");

    assert!(sent(&server).is_empty());
}

#[test]
fn public_chat_flood_drops_extra_messages() {
    let server = server_with_two_characters();

    for _ in 0..7 {
        send_chat(&server, SENDER_ID, "A : hi\0");
    }

    let notifications = sent(&server);
    assert_eq!(area_chats(&notifications).len(), 5);
    assert_eq!(player_chats(&notifications).len(), 5);
}
