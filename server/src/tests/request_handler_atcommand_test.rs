#![cfg(not(feature = "integration_tests"))]

use std::sync::{Arc, Mutex};

use crate::server::model::events::game_event::{CharacterWarp, GameEvent};
use crate::server::model::map::RANDOM_CELL;
use crate::server::model::session::Session;
use crate::server::request_handler::atcommand::{can_use_atcommand, handle_go, handle_warp};
use crate::server::service::global_config_service::GlobalConfigService;
use crate::tests::server_service_test::{ServerServiceTestContext, before_each};

const CHAR_ID: u32 = 150000;

fn session() -> Arc<Session> {
    Arc::new(Session {
        char_server_socket: None,
        map_server_socket: None,
        char_connection_id: None,
        map_connection_id: None,
        account_id: 2000000,
        auth_code: 0,
        user_level: 0,
        group_id: 0,
        char_id: Some(CHAR_ID),
        packetver: GlobalConfigService::instance().packetver(),
        is_simulated: false,
        start_map_index: None,
        handoff_started_at: None,
        script_handler_channel_sender: Mutex::new(None),
    })
}

fn assert_only_warp_queued(context: &ServerServiceTestContext, map_name: &str, x: u16, y: u16) {
    let expected = GameEvent::CharacterWarp(CharacterWarp {
        char_id: CHAR_ID,
        map_name: map_name.to_string(),
        x,
        y,
    });
    assert_eq!(context.server_task_queue.pop(), Some(vec![expected]));
    assert_eq!(context.server_task_queue.pop(), None);
    assert!(context.server.state().map_instances().is_empty());
}

#[test]
fn off_loop_warp_atcommand_warp_queues_event() {
    let context = before_each();

    let message = handle_warp(&context.server, session(), vec!["prontera", "150", "150"]);

    assert_eq!(message, "Warp to map prontera at 150,150");
    assert_only_warp_queued(&context, "prontera", 150, 150);
}

#[test]
fn off_loop_warp_atcommand_random_cell_message() {
    let context = before_each();

    let message = handle_warp(&context.server, session(), vec!["prontera"]);

    assert_eq!(message, "Warp to map prontera at a random cell");
    assert_only_warp_queued(&context, "prontera", RANDOM_CELL.0, RANDOM_CELL.1);
}

// A single unreadable coordinate used to be queued next to `u16::MAX`.
#[test]
fn off_loop_warp_atcommand_partial_coordinates_use_random_cell() {
    let context = before_each();

    let message = handle_warp(&context.server, session(), vec!["prontera", "150", "abc"]);

    assert_eq!(message, "Warp to map prontera at a random cell");
    assert_only_warp_queued(&context, "prontera", RANDOM_CELL.0, RANDOM_CELL.1);
}

#[test]
fn off_loop_warp_atcommand_unknown_map() {
    let context = before_each();

    let message = handle_warp(&context.server, session(), vec!["no_such_map"]);

    assert_eq!(message, "Map not found: no_such_map");
    assert_eq!(context.server_task_queue.pop(), None);
}

#[test]
fn off_loop_warp_atcommand_go_queues_event() {
    let context = before_each();

    let message = handle_go(&context.server, session(), vec!["prontera"]);

    assert_eq!(message, "Warping at prontera 156,191");
    assert_only_warp_queued(&context, "prontera", 156, 191);
}

#[test]
fn off_loop_warp_atcommand_go_tanthu() {
    let context = before_each();

    let message = handle_go(&context.server, session(), vec!["tanthu"]);

    assert_eq!(message, "Warping at tanthu 162,233");
    assert_only_warp_queued(&context, "tanthu", 162, 233);
}

#[test]
fn go_default_and_aliases_point_to_tanthu() {
    for argument in ["0", "startpoint", "beginning", "tanthuthon"] {
        let context = before_each();

        let message = handle_go(&context.server, session(), vec![argument]);

        assert_eq!(message, "Warping at tanthu 162,233", "@go {argument}");
        assert_only_warp_queued(&context, "tanthu", 162, 233);
    }
}

#[test]
fn atcommand_denied_for_player_group() {
    assert!(!can_use_atcommand(0, 10));
}

#[test]
fn atcommand_allowed_at_min_group() {
    assert!(can_use_atcommand(10, 10));
}

#[test]
fn atcommand_allowed_for_admin_group() {
    assert!(can_use_atcommand(99, 10));
}
