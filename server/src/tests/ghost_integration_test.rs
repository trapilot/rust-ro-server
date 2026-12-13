#![cfg(feature = "integration_tests")]

use std::thread;
use std::time::Duration;

use crate::repository::model::char_model::CharInsertModel;
use crate::server::model::events::game_event::{CharacterEnterServer, GameEvent, NewCharacter};
use crate::server::request_handler::char::enter_server_after_pending_leave;
use crate::tests::common::character_helper::create_character;
use crate::tests::common::integration_test::before_all;

const MAP: &str = "prt_fild09";
const GHOST_ZENY: u32 = 777;

fn new_char(account_id: i32, name: &str) -> CharInsertModel {
    CharInsertModel {
        account_id,
        char_num: 0,
        name: name.to_string(),
        class: 0,
        zeny: 0,
        status_point: 0,
        str: 1,
        agi: 1,
        vit: 1,
        int: 1,
        dex: 1,
        luk: 1,
        max_hp: 40,
        hp: 40,
        max_sp: 11,
        sp: 11,
        hair: 1,
        hair_color: 1,
        last_map: MAP.to_string(),
        last_x: 150,
        last_y: 150,
        save_map: MAP.to_string(),
        save_x: 150,
        save_y: 150,
        sex: "M".to_string(),
        inventory_slots: 100,
    }
}

fn selected(char_id: u32, account_id: u32, zeny: u32) -> NewCharacter {
    let mut status = create_character().status;
    status.zeny = zeny;
    NewCharacter {
        name: format!("Ghost{char_id}"),
        char_id,
        account_id,
        status,
        x: 150,
        y: 150,
        dir: 0,
        map_name: MAP.to_string(),
        sex: 1,
        hotkeys: vec![],
        inventory: vec![],
        temporary_bonuses: Default::default(),
    }
}

#[tokio::test]
async fn s4_ghost_reselect_same_char_no_rollback() {
    let server = before_all().await;
    let run = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .subsec_nanos()
        % 1_000_000;
    let account_id = 7_000_000 + run;
    let name = format!("Gh{run}");

    // A thread of its own: the handlers block on the runtime, which a tokio test
    // thread must not do.
    let zeny_loaded_on_reselect = thread::spawn(move || {
        let runtime = server.runtime();
        let repository = server.repository.clone();
        runtime
            .block_on(repository.character_insert(&new_char(account_id as i32, &name)))
            .unwrap();
        let char_id = runtime
            .block_on(repository.character_info(account_id as i32, &name))
            .unwrap()
            .data
            .gid;

        let (enter, entered) = CharacterEnterServer::new(selected(char_id, account_id, GHOST_ZENY));
        server.add_to_next_tick(GameEvent::CharacterEnterServer(enter));
        entered
            .recv_timeout(Duration::from_secs(5))
            .expect("the ghost never entered the server");
        server.add_to_next_tick(GameEvent::CharacterLoadedFromClientSide(char_id));

        let mut zeny_in_database = None;
        let reselected = enter_server_after_pending_leave(&server, account_id, Duration::from_secs(10), || {
            let zeny = runtime.block_on(repository.character_zeny_fetch(char_id)).unwrap();
            zeny_in_database = Some(zeny);
            selected(char_id, account_id, zeny as u32)
        });
        assert!(reselected);
        zeny_in_database
    })
    .join()
    .unwrap();

    assert_eq!(
        zeny_loaded_on_reselect,
        Some(GHOST_ZENY as i32),
        "the reselected character was rolled back to its last save"
    );
}
