use std::sync::Arc;
use std::thread;

use models::item::DroppedItem;
use movement::position::Position;

use crate::server::model::map_item::{MapItemType, ToMapItem, ToMapItemSnapshot};
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::request_handler::map::name_request_lookup_id;
use crate::server::state::server::ServerState;
use crate::tests::common;
use crate::tests::common::character_helper::create_character;
use crate::tests::common::create_mpsc;
use crate::tests::common::map_instance_helper::create_empty_map_instance;
use crate::tests::common::mob_helper::create_mob;
use crate::tests::common::server_helper::create_empty_server_state;

const CHAR_ID: u32 = 150000;
const ACCOUNT_ID: u32 = 2000000;
const MOB_ID: u32 = 300123;

fn state_with_character_and_mob(mob_map_item_id: u32) -> ServerState {
    common::before_all();
    let mut server_state = create_empty_server_state();
    server_state.insert_character(create_character());
    let (client_notification_sender, _) = create_mpsc();
    let map_instance = create_empty_map_instance(client_notification_sender, Arc::new(TasksQueue::new()));
    map_instance.state_mut().insert_mob(create_mob(mob_map_item_id, "PORING"));
    map_instance.publish_view();
    server_state
        .map_instances_mut()
        .insert("empty".to_string(), vec![Arc::new(map_instance)]);
    server_state
}

#[test]
fn name_request_for_own_account_id_looks_up_own_char_id() {
    assert_eq!(name_request_lookup_id(ACCOUNT_ID, ACCOUNT_ID, CHAR_ID), CHAR_ID);
}

#[test]
fn name_request_for_own_char_id_is_unchanged() {
    assert_eq!(name_request_lookup_id(CHAR_ID, ACCOUNT_ID, CHAR_ID), CHAR_ID);
}

#[test]
fn name_request_for_mob_id_is_unchanged() {
    assert_eq!(name_request_lookup_id(MOB_ID, ACCOUNT_ID, CHAR_ID), MOB_ID);
}

#[test]
fn mob_sharing_an_id_with_another_account_stays_a_mob() {
    let server_state = state_with_character_and_mob(ACCOUNT_ID);

    let lookup_id = name_request_lookup_id(ACCOUNT_ID, ACCOUNT_ID + 1, CHAR_ID + 1);
    let map_item = server_state
        .map_item(lookup_id, &"empty".to_string(), 0)
        .expect("mob should be found");

    assert!(matches!(map_item.object_type(), MapItemType::Mob));
    assert_eq!(map_item.id(), ACCOUNT_ID);
}

#[test]
fn unknown_id_has_no_map_item() {
    let server_state = state_with_character_and_mob(MOB_ID);

    assert!(server_state.map_item(999, &"empty".to_string(), 0).is_none());
}

// Mirrors handle_map_item_name minus the socket: the handler itself needs a
// live TcpStream, so these pin the lookup + name resolution it chains.
fn name_for_request(server_state: &ServerState, requested_id: u32, session_account_id: u32, session_char_id: u32) -> Option<String> {
    let lookup_id = name_request_lookup_id(requested_id, session_account_id, session_char_id);
    let map_item = server_state.map_item(lookup_id, &"empty".to_string(), 0)?;
    server_state.map_item_name(&map_item, &"empty".to_string(), 0)
}

#[test]
fn own_account_id_name_request_resolves_to_own_character_name() {
    let server_state = state_with_character_and_mob(MOB_ID);

    assert_eq!(
        name_for_request(&server_state, ACCOUNT_ID, ACCOUNT_ID, CHAR_ID).as_deref(),
        Some("Walkiry")
    );
}

#[test]
fn own_account_id_wins_over_mob_with_the_same_id_on_own_map() {
    let server_state = state_with_character_and_mob(ACCOUNT_ID);

    assert_eq!(
        name_for_request(&server_state, ACCOUNT_ID, ACCOUNT_ID, CHAR_ID).as_deref(),
        Some("Walkiry")
    );
}

#[test]
fn other_session_asking_colliding_id_gets_mob_name_not_character_name() {
    let server_state = state_with_character_and_mob(ACCOUNT_ID);

    assert_eq!(
        name_for_request(&server_state, ACCOUNT_ID, ACCOUNT_ID + 1, CHAR_ID + 1).as_deref(),
        Some("Poring")
    );
}

#[test]
fn other_session_asking_offline_account_id_gets_nothing() {
    let server_state = state_with_character_and_mob(MOB_ID);

    assert_eq!(name_for_request(&server_state, ACCOUNT_ID, ACCOUNT_ID + 1, CHAR_ID + 1), None);
}

// PL-52 S12
#[test]
fn server_state_reads_mobs_and_dropped_items_from_the_published_view() {
    const ITEM_ID: u32 = 300124;
    // Given
    common::before_all();
    let mut server_state = create_empty_server_state();
    let (client_notification_sender, receiver) = create_mpsc();
    thread::spawn(move || receiver.iter().for_each(drop));
    let map_instance = Arc::new(create_empty_map_instance(
        client_notification_sender,
        Arc::new(TasksQueue::new()),
    ));
    let mut mob = create_mob(MOB_ID, "PORING");
    mob.x = 10;
    mob.y = 12;
    mob.status.set_hp(33);
    let dropped_item = DroppedItem {
        map_item_id: ITEM_ID,
        item_id: 501,
        location: Position { x: 20, y: 22, dir: 0 },
        sub_location: Position { x: 3, y: 3, dir: 0 },
        owner_id: None,
        dropped_at: 0,
        amount: 1,
        is_identified: true,
    };
    map_instance.state_mut().insert_mob(mob.clone());
    map_instance.state_mut().insert_dropped_item(dropped_item);
    map_instance.publish_view();
    // The state moves on without publishing.
    {
        let mut state = map_instance.state_mut();
        let state_mob = state.mobs_mut().get_mut(&MOB_ID).unwrap();
        state_mob.update_position(11, 12);
        state_mob.status.set_hp(1);
        state_mob.name_english = "Changed".to_string();
        state.remove_dropped_item(ITEM_ID);
    }
    server_state
        .map_instances_mut()
        .insert("empty".to_string(), vec![map_instance.clone()]);
    let map_name = "empty".to_string();
    // When
    let mob_item = server_state.map_item(MOB_ID, &map_name, 0).unwrap();
    let mob_position = server_state.map_item_x_y(&mob_item, &map_name, 0).unwrap();
    let mob_name = server_state.map_item_name(&mob_item, &map_name, 0).unwrap();
    let mob_status = server_state.map_item_mob_status(&mob_item, &map_name, 0).unwrap();
    let mob_snapshot = server_state.map_item_snapshot(MOB_ID, &map_name, 0).unwrap();
    let item = dropped_item.to_map_item();
    let item_position = server_state.map_item_x_y(&item, &map_name, 0);
    let item_name = server_state.map_item_name(&item, &map_name, 0);
    // Then
    assert!(matches!(mob_item.object_type(), MapItemType::Mob));
    assert_eq!((mob_position.x, mob_position.y), (10, 12));
    assert_eq!(mob_name, mob.name_english);
    assert_eq!(mob_status.hp(), 33);
    assert_eq!(mob_snapshot, mob.to_map_item_snapshot());
    assert_eq!(item_position.map(|position| (position.x, position.y)), Some((20, 22)));
    assert_eq!(item_name, Some("501".to_string()));
}
