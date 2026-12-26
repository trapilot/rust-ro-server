use crate::server::game_loop::final_save_characters;
use crate::server::model::events::game_event::{
    CharacterAddItems, CharacterEquipItem, CharacterMovement, CharacterPickUpItem, CharacterRemoveItem, CharacterRemoveItems,
    CharacterSlotCard, CharacterTakeoffEquipItem, CharacterUseItem, CharacterZeny, GameEvent, MovementKind,
};
use crate::server::state::server::MAX_DEFERRED_CLIENT_REQUESTS;
use crate::tests::common::character_helper::create_character;
use crate::tests::common::server_helper::create_empty_server_state;
use movement::position::Position;

const CHAR_ID: u32 = 150_000;
const OTHER_CHAR_ID: u32 = 150_001;

fn sit(char_id: u32) -> GameEvent {
    GameEvent::CharacterSit(char_id)
}

fn init_inventory(char_id: u32) -> GameEvent {
    GameEvent::CharacterInitInventory(char_id)
}

fn drained(state: &mut crate::server::state::server::ServerState, char_id: u32) -> Vec<GameEvent> {
    std::iter::from_fn(|| state.next_deferred(char_id)).collect()
}

#[test]
fn db_gate_open_holds_character() {
    let mut state = create_empty_server_state();

    assert!(!state.db_gate_holds(CHAR_ID));
    let job_id = state.open_db_gate(CHAR_ID);

    assert!(state.db_gate_holds(CHAR_ID));
    assert!(!state.db_gate_holds(OTHER_CHAR_ID));
    assert!(state.finish_db_job(CHAR_ID, job_id));
    assert!(!state.db_gate_holds(CHAR_ID));
}

#[test]
fn db_gate_replays_deferred_in_order() {
    let mut state = create_empty_server_state();
    let job_id = state.open_db_gate(CHAR_ID);
    state.defer_on_db_gate(CHAR_ID, init_inventory(CHAR_ID));
    state.defer_on_db_gate(CHAR_ID, sit(CHAR_ID));
    state.defer_on_db_gate(CHAR_ID, GameEvent::CharacterCancelMove(CHAR_ID));

    assert!(state.db_gate_holds(CHAR_ID));
    assert_eq!(state.next_deferred(CHAR_ID), None, "nothing is replayed while the job runs");
    assert!(state.finish_db_job(CHAR_ID, job_id));

    assert_eq!(
        drained(&mut state, CHAR_ID),
        vec![init_inventory(CHAR_ID), sit(CHAR_ID), GameEvent::CharacterCancelMove(CHAR_ID)]
    );
    assert!(!state.db_gate_holds(CHAR_ID));
}

#[test]
fn db_gate_stops_replay_when_new_job_starts() {
    let mut state = create_empty_server_state();
    let first_job = state.open_db_gate(CHAR_ID);
    state.defer_on_db_gate(CHAR_ID, init_inventory(CHAR_ID));
    state.defer_on_db_gate(CHAR_ID, sit(CHAR_ID));
    assert!(state.finish_db_job(CHAR_ID, first_job));

    assert_eq!(state.next_deferred(CHAR_ID), Some(init_inventory(CHAR_ID)));
    let second_job = state.open_db_gate(CHAR_ID);
    assert_ne!(first_job, second_job);

    assert_eq!(state.next_deferred(CHAR_ID), None, "replay must wait for the new job");
    assert!(state.db_gate_holds(CHAR_ID));
    assert!(state.finish_db_job(CHAR_ID, second_job));
    assert_eq!(drained(&mut state, CHAR_ID), vec![sit(CHAR_ID)]);
    assert!(!state.db_gate_holds(CHAR_ID));
}

#[test]
fn db_gate_ignores_stale_job_id() {
    let mut state = create_empty_server_state();
    let job_id = state.open_db_gate(CHAR_ID);
    state.defer_on_db_gate(CHAR_ID, sit(CHAR_ID));

    assert!(!state.finish_db_job(CHAR_ID, job_id + 1));
    assert!(!state.finish_db_job(OTHER_CHAR_ID, job_id));

    assert!(state.db_gate_holds(CHAR_ID));
    assert!(state.finish_db_job(CHAR_ID, job_id));
    assert_eq!(drained(&mut state, CHAR_ID), vec![sit(CHAR_ID)]);
}

#[test]
fn gated_events_cover_inventory_zeny_and_leave() {
    let remove_item = CharacterRemoveItem {
        char_id: CHAR_ID,
        index: 0,
        amount: 1,
        price: 0,
    };
    let remove_items = CharacterRemoveItems {
        char_id: CHAR_ID,
        sell: false,
        items: vec![remove_item],
        notify_client: true,
    };
    let equip = CharacterEquipItem {
        char_id: CHAR_ID,
        index: 0,
    };
    let gated = vec![
        GameEvent::CharacterAddItems(CharacterAddItems {
            char_id: CHAR_ID,
            should_perform_check: false,
            buy_cost: None,
            items: vec![],
        }),
        GameEvent::CharacterSellItems(remove_items),
        GameEvent::CharacterDropItem(remove_item),
        GameEvent::CharacterPickUpItem(CharacterPickUpItem {
            char_id: CHAR_ID,
            map_item_id: 1,
        }),
        GameEvent::CharacterSlotCard(CharacterSlotCard {
            char_id: CHAR_ID,
            card_index: 0,
            equip_index: 1,
        }),
        GameEvent::CharacterUpdateZeny(CharacterZeny { char_id: CHAR_ID, zeny: 5 }),
        init_inventory(CHAR_ID),
        GameEvent::CharacterUseItem(CharacterUseItem {
            char_id: CHAR_ID,
            target_char_id: CHAR_ID,
            index: 0,
        }),
        GameEvent::CharacterEquipItem(equip.clone()),
        GameEvent::CharacterTakeoffEquipItem(CharacterTakeoffEquipItem {
            char_id: CHAR_ID,
            index: 0,
        }),
        GameEvent::CharacterRequestCardCompositionList(equip),
        GameEvent::CharacterLeaveGame((CHAR_ID, 0)),
    ];
    assert_eq!(gated.len(), 12);
    for event in gated {
        assert_eq!(event.gated_char_id(), Some(CHAR_ID), "{event:?}");
    }

    let ungated = vec![
        GameEvent::CharacterMove(CharacterMovement {
            char_id: CHAR_ID,
            requested_at: 0,
            kind: MovementKind::Walk {
                destination: Position { x: 1, y: 1, dir: 0 },
            },
        }),
        GameEvent::CharacterAttack(crate::server::model::events::game_event::CharacterAttack {
            char_id: CHAR_ID,
            target_id: 2,
            repeat: false,
            requested_at: 0,
        }),
        sit(CHAR_ID),
        GameEvent::CharacterUpdateWeight(CHAR_ID),
        GameEvent::MapNotifyItemRemoved(1),
    ];
    for event in ungated {
        assert_eq!(event.gated_char_id(), None, "{event:?}");
    }
}

#[test]
fn insert_character_refuses_duplicate() {
    let mut state = create_empty_server_state();
    let mut original = create_character();
    original.char_id = CHAR_ID;
    original.x = 33;
    let mut duplicate = create_character();
    duplicate.char_id = CHAR_ID;
    duplicate.x = 99;
    assert!(state.insert_character(original).is_ok());

    let refused = state.insert_character(duplicate).expect_err("duplicate char_id is refused");

    assert_eq!(refused.x, 99);
    assert_eq!(state.get_character(CHAR_ID).unwrap().x, 33);
}

#[test]
fn deferred_client_requests_are_capped() {
    let mut state = create_empty_server_state();
    state.open_db_gate(CHAR_ID);
    let use_item = |index: usize| {
        GameEvent::CharacterUseItem(CharacterUseItem {
            char_id: CHAR_ID,
            target_char_id: CHAR_ID,
            index,
        })
    };
    let add_items = GameEvent::CharacterAddItems(CharacterAddItems {
        char_id: CHAR_ID,
        should_perform_check: false,
        buy_cost: None,
        items: vec![],
    });
    let accepted: Vec<bool> = (0..40).map(|index| state.defer_on_db_gate(CHAR_ID, use_item(index))).collect();
    assert!(state.defer_on_db_gate(CHAR_ID, GameEvent::CharacterLeaveGame((CHAR_ID, 0))));
    assert!(state.defer_on_db_gate(CHAR_ID, add_items.clone()));

    assert_eq!(
        accepted.iter().filter(|accepted| **accepted).count(),
        MAX_DEFERRED_CLIENT_REQUESTS
    );
    assert!(accepted[..MAX_DEFERRED_CLIENT_REQUESTS].iter().all(|accepted| *accepted));
    let job_id = state.db_gate_job_id(CHAR_ID).unwrap();
    assert!(state.finish_db_job(CHAR_ID, job_id));
    let mut expected: Vec<GameEvent> = (0..MAX_DEFERRED_CLIENT_REQUESTS).map(use_item).collect();
    expected.push(GameEvent::CharacterLeaveGame((CHAR_ID, 0)));
    expected.push(add_items);
    assert_eq!(drained(&mut state, CHAR_ID), expected);
}

#[test]
fn insert_character_refuses_leaving_character() {
    let mut state = create_empty_server_state();
    let mut original = create_character();
    original.char_id = CHAR_ID;
    original.x = 33;
    assert!(state.insert_character(original).is_ok());
    assert!(state.park_leaving_character(CHAR_ID).is_some());
    let mut duplicate = create_character();
    duplicate.char_id = CHAR_ID;
    duplicate.x = 99;

    let refused = state.insert_character(duplicate).expect_err("a leaving char_id is refused");

    assert_eq!(refused.x, 99);
    assert!(state.character_present(CHAR_ID));
    assert!(state.get_character(CHAR_ID).is_none());
}

#[test]
fn final_save_includes_leaving_characters() {
    let mut state = create_empty_server_state();
    let mut staying = create_character();
    staying.char_id = CHAR_ID;
    let mut leaving = create_character();
    leaving.char_id = OTHER_CHAR_ID;
    assert!(state.insert_character(staying).is_ok());
    assert!(state.insert_character(leaving).is_ok());
    state.park_leaving_character(OTHER_CHAR_ID);

    let mut saved: Vec<u32> = final_save_characters(&state).iter().map(|character| character.char_id).collect();
    saved.sort();

    assert_eq!(saved, vec![CHAR_ID, OTHER_CHAR_ID]);
}
