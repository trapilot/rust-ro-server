use std::sync::Arc;

use crate::server::model::map_item::MapItemType;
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
