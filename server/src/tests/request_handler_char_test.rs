// Building a `Request` needs a live socket and a session, so the handlers'
// decisions live in pure functions that are tested here.
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use configuration::configuration::{CityConfig, Config};

use crate::repository::model::char_model::char_list_map_name;
use crate::server::model::events::game_event::{CharacterRemoveFromMap, GameEvent};
use crate::server::model::session::Session;
use crate::server::request_handler::char::{
    DELETE_RESERVE_RESULT_DISABLED, DeleteCancelAck, DeleteCharReplies, DeleteReserveAck, apply_char_enter, can_select_character,
    char_enter_auth_ok, delete_cancel_ack, delete_char_replies, delete_reserve_ack, disconnect_events, free_char_slot, leave_game_events,
    pick_starting_map, refuse_unconfirmed_reserve_ack, resolve_last_position,
};

const CHAR_ID: u32 = 150000;

#[test]
fn disconnect_removes_character_from_map_then_leaves_game() {
    let events = disconnect_events(Some(CHAR_ID), |char_id| {
        assert_eq!(char_id, CHAR_ID);
        Some(("prontera".to_string(), 0))
    });

    assert_eq!(
        events,
        vec![
            (
                GameEvent::CharacterRemoveFromMap(CharacterRemoveFromMap {
                    char_id: CHAR_ID,
                    map_name: "prontera".to_string(),
                    instance_id: 0,
                }),
                1
            ),
            (GameEvent::CharacterLeaveGame((CHAR_ID, 0)), 2),
        ]
    );
}

#[test]
fn disconnect_without_selected_character_queues_nothing() {
    let events = disconnect_events(None, |_| panic!("must not look up a character when the session has none"));

    assert!(events.is_empty());
}

#[test]
fn disconnect_with_character_missing_from_state_queues_nothing() {
    let events = disconnect_events(Some(CHAR_ID), |_| None);

    assert!(events.is_empty());
}

#[test]
fn restart_and_disconnect_share_the_leave_order() {
    let events = leave_game_events(CHAR_ID, "geffen".to_string(), 1, 1);

    assert!(matches!(events[0], (GameEvent::CharacterRemoveFromMap(_), 1)));
    assert_eq!(events[1], (GameEvent::CharacterLeaveGame((CHAR_ID, 1)), 2));
}

#[test]
fn delete_reserve_ack_sends_absolute_delete_date() {
    let now = UNIX_EPOCH + Duration::from_secs(1_700_000_000);

    let ack = delete_reserve_ack(CHAR_ID, true, now);

    assert_eq!(
        ack,
        DeleteReserveAck {
            gid: CHAR_ID,
            result: 1,
            delete_reserved_date: 1_700_086_400,
        }
    );
}

#[test]
fn delete_reserve_ack_reports_db_error_instead_of_success() {
    let ack = delete_reserve_ack(CHAR_ID, false, SystemTime::now());

    // The client opens the delete dialog for result 0 or 1 and shows "A database
    // error occurred." for 3.
    assert_eq!(ack.result, 3);
    assert_eq!(ack.delete_reserved_date, 0);
}

fn city(name: &str, x: u16, y: u16) -> CityConfig {
    CityConfig {
        name: name.to_string(),
        x,
        y,
    }
}

fn configured_starting_maps() -> Vec<CityConfig> {
    vec![city("tanthu", 162, 233), city("new_1-1", 53, 111), city("prontera", 156, 191)]
}

#[test]
fn starting_map_falls_back_to_tanthu_when_none_configured() {
    assert_eq!(pick_starting_map(&[], None), ("tanthu".to_string(), 162, 233));
    assert_eq!(pick_starting_map(&[], Some(3)), ("tanthu".to_string(), 162, 233));
}

#[test]
fn starting_map_defaults_to_first_entry_without_or_with_out_of_range_selection() {
    let maps = configured_starting_maps();

    assert_eq!(pick_starting_map(&maps, None), ("tanthu".to_string(), 162, 233));
    assert_eq!(pick_starting_map(&maps, Some(99)), ("tanthu".to_string(), 162, 233));
}

#[test]
fn starting_map_honours_a_valid_selected_index() {
    let maps = configured_starting_maps();

    assert_eq!(pick_starting_map(&maps, Some(0)), ("tanthu".to_string(), 162, 233));
    assert_eq!(pick_starting_map(&maps, Some(1)), ("new_1-1".to_string(), 53, 111));
    assert_eq!(pick_starting_map(&maps, Some(2)), ("prontera".to_string(), 156, 191));
}

fn template_config_json() -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string("../config.template.json").unwrap()).unwrap()
}

#[test]
fn config_template_starts_new_characters_on_the_tanthu_square() {
    let config: Config = serde_json::from_value(template_config_json()).unwrap();

    let first = &config.maps.starting_maps[0];

    assert_eq!((first.name.as_str(), first.x, first.y), ("tanthu", 162, 233));
}

#[test]
fn config_template_max_character_slots_is_20() {
    let config: Config = serde_json::from_value(template_config_json()).unwrap();

    assert_eq!(config.game.max_character_slots, 20);
}

#[test]
fn game_config_defaults_max_character_slots_to_20() {
    let mut json = template_config_json();
    assert!(json["game"].as_object_mut().unwrap().remove("max_character_slots").is_some());

    let config: Config = serde_json::from_value(json).unwrap();

    assert_eq!(config.game.max_character_slots, 20);
}

#[test]
fn free_char_slot_respects_configured_max() {
    assert_eq!(free_char_slot(&[0, 2], 20), Some(1));
    let all_used: Vec<i16> = (0..20).collect();
    assert_eq!(free_char_slot(&all_used, 20), None);
}

#[test]
fn free_char_slot_allows_slots_past_old_limit_12() {
    let used: Vec<i16> = (0..12).collect();

    assert_eq!(free_char_slot(&used, 20), Some(12));
}

#[test]
fn pending_deletion_character_cannot_be_selected() {
    let now = 1_700_000_000_i32;

    assert!(can_select_character(0));
    assert!(!can_select_character(now + 3600));
    assert!(!can_select_character(now - 3600));
}

#[test]
fn delete_char_valid_password_accepts_and_reports_date() {
    let now = UNIX_EPOCH + Duration::from_secs(1_700_000_000);

    let replies = delete_char_replies(CHAR_ID, true, Some(true), now);

    assert_eq!(
        replies,
        DeleteCharReplies::AcceptAndReserved(DeleteReserveAck {
            gid: CHAR_ID,
            result: 1,
            delete_reserved_date: 1_700_086_400,
        })
    );
}

#[test]
fn delete_char_wrong_password_refuses() {
    let replies = delete_char_replies(CHAR_ID, false, None, SystemTime::now());

    assert_eq!(replies, DeleteCharReplies::Refuse { error_code: 1 });
}

#[test]
fn delete_char_db_error_refuses_without_panic() {
    let replies = delete_char_replies(CHAR_ID, true, Some(false), SystemTime::now());

    assert_eq!(replies, DeleteCharReplies::Refuse { error_code: 0 });
}

#[test]
fn delete_reserve_without_password_is_refused() {
    let ack = refuse_unconfirmed_reserve_ack(CHAR_ID);

    assert_eq!(
        ack,
        DeleteReserveAck {
            gid: CHAR_ID,
            result: 2,
            delete_reserved_date: 0,
        }
    );
    assert_eq!(DELETE_RESERVE_RESULT_DISABLED, 2);
}

#[test]
fn delete_reserve_refusal_echoes_any_gid() {
    for gid in [0, 1, CHAR_ID, u32::MAX] {
        let ack = refuse_unconfirmed_reserve_ack(gid);

        assert_eq!(ack.gid, gid);
        assert_eq!(ack.result, 2);
        assert_eq!(ack.delete_reserved_date, 0);
    }
}

#[test]
fn delete_cancel_success_ack() {
    assert_eq!(delete_cancel_ack(CHAR_ID, true), DeleteCancelAck { gid: CHAR_ID, result: 1 });
}

#[test]
fn delete_cancel_failure_ack() {
    assert_eq!(delete_cancel_ack(CHAR_ID, false), DeleteCancelAck { gid: CHAR_ID, result: 2 });
    assert_eq!(delete_cancel_ack(u32::MAX, false), DeleteCancelAck { gid: u32::MAX, result: 2 });
}

#[cfg(feature = "integration_tests")]
mod characters_info_integration {
    use crate::repository::model::char_model::CharInsertModel;
    use crate::tests::common::integration_test::{before_all, server};

    /// Pool connections stay bound to the runtime that opened them, and each
    /// `#[tokio::test]` has its own: run the database calls on the shared
    /// server runtime like the handlers do, or the first test to finish
    /// kills the connections the others still use.
    async fn on_server_runtime<F: std::future::Future<Output = ()> + Send + 'static>(future: F) {
        if let Err(e) = server().runtime().spawn(future).await {
            std::panic::resume_unwind(e.into_panic());
        }
    }

    fn new_char(account_id: i32, char_num: i16, name: &str) -> CharInsertModel {
        CharInsertModel {
            account_id,
            char_num,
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
            last_map: "prontera".to_string(),
            last_x: 150,
            last_y: 150,
            save_map: "prontera".to_string(),
            save_x: 150,
            save_y: 150,
            sex: "M".to_string(),
            inventory_slots: 100,
        }
    }

    #[tokio::test]
    async fn characters_info_lists_pending_hides_expired() {
        before_all().await;
        on_server_runtime(async move {
            let repository = server().repository.clone();
            let since_epoch = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
            let now = since_epoch.as_secs() as u32;
            // The database container is reused between runs: account and names must be
            // fresh.
            let run = since_epoch.subsec_nanos() % 1_000_000;
            let account_id = 3_000_000 + run as i32;
            let names = [format!("PlNormal{run}"), format!("PlPending{run}"), format!("PlExpired{run}")];
            for (num, name) in names.iter().enumerate() {
                repository.character_insert(&new_char(account_id, num as i16, name)).await.unwrap();
            }
            let pending = repository.character_info(account_id, &names[1]).await.unwrap().data.gid;
            let expired = repository.character_info(account_id, &names[2]).await.unwrap().data.gid;
            repository
                .character_update_status(pending, "delete_date".to_string(), now + 3600)
                .await
                .unwrap();
            repository
                .character_update_status(expired, "delete_date".to_string(), now - 3600)
                .await
                .unwrap();

            let listed = repository.characters_info(account_id as u32).await;

            let mut listed_names: Vec<String> = listed
                .iter()
                .map(|c| c.data.name.iter().take_while(|ch| **ch != '\0').collect())
                .collect();
            listed_names.sort();
            assert_eq!(listed_names, vec![names[0].clone(), names[1].clone()]);
            let pending_entry = listed.iter().find(|c| c.data.gid == pending).unwrap();
            assert_eq!(pending_entry.data.delete_date, now + 3600);
        })
        .await;
    }

    fn now_unix() -> u32 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as u32
    }

    /// The database container is reused between runs: account and names must be
    /// fresh.
    fn fresh_account() -> (i32, u32) {
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .subsec_nanos()
            % 1_000_000;
        (4_000_000 + run as i32 * 10, run)
    }

    async fn seed_char(
        repository: &std::sync::Arc<dyn crate::repository::Repository>,
        account_id: i32,
        name: &str,
        delete_date: u32,
    ) -> u32 {
        repository.character_insert(&new_char(account_id, 0, name)).await.unwrap();
        let gid = repository.character_info(account_id, name).await.unwrap().data.gid;
        if delete_date != 0 {
            repository
                .character_update_status(gid, "delete_date".to_string(), delete_date)
                .await
                .unwrap();
        }
        gid
    }

    async fn delete_date_of(repository: &std::sync::Arc<dyn crate::repository::Repository>, account_id: i32, name: &str) -> u32 {
        repository.character_info(account_id, name).await.unwrap().data.delete_date
    }

    #[tokio::test]
    async fn delete_cancel_restores_pending_character() {
        before_all().await;
        on_server_runtime(async move {
            let repository = server().repository.clone();
            let (account_id, run) = fresh_account();
            let name = format!("PlCancel{run}");
            let gid = seed_char(&repository, account_id, &name, now_unix() + 3600).await;

            let cancelled = repository.character_delete_cancel(account_id as u32, gid).await.unwrap();

            assert!(cancelled);
            assert_eq!(delete_date_of(&repository, account_id, &name).await, 0);
            let listed = repository.characters_info(account_id as u32).await;
            assert!(listed.iter().any(|c| c.data.gid == gid));
        })
        .await;
    }

    #[tokio::test]
    async fn delete_cancel_refuses_character_not_pending() {
        before_all().await;
        on_server_runtime(async move {
            let repository = server().repository.clone();
            let (account_id, run) = fresh_account();
            let name = format!("PlNotPend{run}");
            let gid = seed_char(&repository, account_id, &name, 0).await;

            let cancelled = repository.character_delete_cancel(account_id as u32, gid).await.unwrap();

            assert!(!cancelled);
            assert_eq!(delete_date_of(&repository, account_id, &name).await, 0);
        })
        .await;
    }

    #[tokio::test]
    async fn delete_cancel_refuses_expired_character() {
        before_all().await;
        on_server_runtime(async move {
            let repository = server().repository.clone();
            let (account_id, run) = fresh_account();
            let name = format!("PlExpCan{run}");
            let expired = now_unix() - 3600;
            let gid = seed_char(&repository, account_id, &name, expired).await;

            let cancelled = repository.character_delete_cancel(account_id as u32, gid).await.unwrap();

            assert!(!cancelled);
            assert_eq!(delete_date_of(&repository, account_id, &name).await, expired);
            assert!(
                repository
                    .characters_info(account_id as u32)
                    .await
                    .iter()
                    .all(|c| c.data.gid != gid)
            );
        })
        .await;
    }

    #[tokio::test]
    async fn delete_cancel_refuses_other_account() {
        before_all().await;
        on_server_runtime(async move {
            let repository = server().repository.clone();
            let (owner, run) = fresh_account();
            let name = format!("PlOtherCan{run}");
            let pending = now_unix() + 3600;
            let gid = seed_char(&repository, owner, &name, pending).await;

            let cancelled = repository.character_delete_cancel(owner as u32 + 1, gid).await.unwrap();

            assert!(!cancelled);
            assert_eq!(delete_date_of(&repository, owner, &name).await, pending);
        })
        .await;
    }

    #[tokio::test]
    async fn delete_reserve_does_not_extend_pending_date() {
        before_all().await;
        on_server_runtime(async move {
            let repository = server().repository.clone();
            let (account_id, run) = fresh_account();
            let name = format!("PlNoExtend{run}");
            let pending = now_unix() + 3600;
            let gid = seed_char(&repository, account_id, &name, pending).await;

            let reserved = repository.character_delete_reserved(account_id as u32, gid).await.unwrap();

            assert!(!reserved);
            assert_eq!(delete_date_of(&repository, account_id, &name).await, pending);
        })
        .await;
    }

    #[tokio::test]
    async fn delete_reserve_refuses_other_account() {
        before_all().await;
        on_server_runtime(async move {
            let repository = server().repository.clone();
            let (owner, run) = fresh_account();
            let name = format!("PlOtherRes{run}");
            let gid = seed_char(&repository, owner, &name, 0).await;

            let reserved = repository.character_delete_reserved(owner as u32 + 1, gid).await.unwrap();

            assert!(!reserved);
            assert_eq!(delete_date_of(&repository, owner, &name).await, 0);
        })
        .await;
    }

    #[tokio::test]
    async fn delete_reserve_sets_one_day_date() {
        before_all().await;
        on_server_runtime(async move {
            let repository = server().repository.clone();
            let (account_id, run) = fresh_account();
            let name = format!("PlOneDay{run}");
            let gid = seed_char(&repository, account_id, &name, 0).await;
            let before = now_unix();

            let reserved = repository.character_delete_reserved(account_id as u32, gid).await.unwrap();

            assert!(reserved);
            let date = delete_date_of(&repository, account_id, &name).await;
            assert!(
                date >= before + 86_400 - 5 && date <= before + 86_400 + 5,
                "delete_date {date} not within now+86400 +-5 (now {before})"
            );
        })
        .await;
    }

    #[tokio::test]
    async fn delete_reserve_cancel_reserve_cycle() {
        before_all().await;
        on_server_runtime(async move {
            let repository = server().repository.clone();
            let (account_id, run) = fresh_account();
            let name = format!("PlCycle{run}");
            let gid = seed_char(&repository, account_id, &name, 0).await;
            let account = account_id as u32;

            assert!(repository.character_delete_reserved(account, gid).await.unwrap());
            assert!(repository.character_delete_cancel(account, gid).await.unwrap());
            assert_eq!(delete_date_of(&repository, account_id, &name).await, 0);
            assert!(repository.character_delete_reserved(account, gid).await.unwrap());

            assert_ne!(delete_date_of(&repository, account_id, &name).await, 0);
        })
        .await;
    }
}

#[cfg(not(feature = "integration_tests"))]
mod enter_server {
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc::{TryRecvError, sync_channel};
    use std::sync::{Arc, RwLock};
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    use packets::packets::{Packet, PacketChEnter, PacketHcRefuseEnter};
    use rand::rngs::StdRng;
    use rand::{Rng, SeedableRng};

    use crate::server::Server;
    use crate::server::model::events::game_event::{CharacterEnterServer, GameEvent, LoopBarrier, NewCharacter};
    use crate::server::model::request::Request;
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::server::request_handler::char::{
        ENTER_SERVER_TICK_INDEX, enter_server_after_pending_leave, handle_char_enter_with_flush_timeout, leave_game_events,
        wait_enter_server, wait_enter_server_ack,
    };
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::tests::common::character_helper::create_character;
    use crate::tests::server_service_test::before_each;
    use crate::tests::world_loop_test::{insert_idle_character, saving_server, saving_server_observing_persistence};

    const CHAR_ID: u32 = 150000;

    fn selected_character(x: u16) -> NewCharacter {
        let mut status = create_character().status;
        status.str = 7;
        NewCharacter {
            name: "Selected".to_string(),
            char_id: CHAR_ID,
            account_id: 2000000,
            status,
            x,
            y: 43,
            dir: 4,
            map_name: "geffen".to_string(),
            sex: 1,
            hotkeys: vec![],
            inventory: vec![],
            temporary_bonuses: Default::default(),
        }
    }

    #[test]
    fn char_enter_refused_when_flush_times_out() {
        // Given a persistence thread that never acknowledges the flush
        let (context, _persistence_events) = saving_server_observing_persistence();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let _client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (socket, _) = listener.accept().unwrap();
        let packetver = GlobalConfigService::instance().packetver();
        let mut packet = PacketChEnter::new(packetver);
        packet.set_aid(2000000);
        let (response_sender, responses) = sync_channel(4);
        let (notification_sender, _notifications) = sync_channel(4);
        let request = Request::new(
            context.server.configuration,
            None,
            1,
            packetver,
            Arc::new(RwLock::new(socket)),
            &packet,
            response_sender,
            notification_sender,
        );
        let mut refuse = PacketHcRefuseEnter::new(packetver);
        refuse.set_error_code(0);
        refuse.fill_raw();
        // When
        handle_char_enter_with_flush_timeout(&context.server, request, Duration::from_millis(50));
        // Then
        let response = responses.try_recv().expect("the enter must be refused");
        assert_eq!(response.serialized_packet(), &refuse.raw);
        assert!(responses.try_recv().is_err());
        assert!(context.server.state().sessions().read().unwrap().is_empty());
    }

    #[test]
    fn enter_server_clone_is_ignored() {
        // Given
        let context = before_each();
        let (event, ack) = CharacterEnterServer::new(selected_character(42));
        context.server.add_to_next_tick(GameEvent::CharacterEnterServer(event.clone()));
        Server::game_loop_iteration(&context.server, 0);
        assert_eq!(ack.try_recv(), Ok(()));
        context.server.state_mut().characters_mut().get_mut(&CHAR_ID).unwrap().x = 99;
        context.server.add_to_next_tick(GameEvent::CharacterEnterServer(event));
        // When
        Server::game_loop_iteration(&context.server, 40);
        // Then
        assert_eq!(context.server.state().characters().len(), 1);
        assert_eq!(context.server.state().get_character(CHAR_ID).map(|c| c.x), Some(99));
        assert!(ack.try_recv().is_err(), "the clone must not ack again");
    }

    #[test]
    fn enter_server_replaces_stale_character() {
        // Given
        let context = before_each();
        let mut stale = create_character();
        stale.loaded_from_client_side = false;
        stale.x = 1;
        context.server.state_mut().insert_character(stale);
        let (event, ack) = CharacterEnterServer::new(selected_character(42));
        context.server.add_to_next_tick(GameEvent::CharacterEnterServer(event));
        // When
        Server::game_loop_iteration(&context.server, 0);
        // Then
        assert_eq!(context.server.state().characters().len(), 1);
        assert_eq!(context.server.state().get_character(CHAR_ID).map(|c| c.x), Some(42));
        assert_eq!(ack.try_recv(), Ok(()));
    }

    #[test]
    fn enter_server_ack_timeout_and_success() {
        let (sender, receiver) = sync_channel::<()>(1);
        assert!(!wait_enter_server_ack(&receiver, Duration::from_millis(20)));

        sender.send(()).unwrap();
        assert!(wait_enter_server_ack(&receiver, Duration::from_secs(60)));

        drop(sender);
        let started = Instant::now();
        assert!(!wait_enter_server_ack(&receiver, Duration::from_secs(60)));
        assert!(started.elapsed() < Duration::from_secs(60), "a dropped sender must not wait");
        assert_eq!(receiver.try_recv(), Err(TryRecvError::Disconnected));
    }

    #[test]
    fn enter_server_ack_without_receiver_does_not_panic() {
        // Given
        let context = before_each();
        let (event, ack) = CharacterEnterServer::new(selected_character(42));
        drop(ack);
        context.server.add_to_next_tick(GameEvent::CharacterEnterServer(event));
        // When
        Server::game_loop_iteration(&context.server, 0);
        // Then
        assert_eq!(context.server.state().get_character(CHAR_ID).map(|c| c.x), Some(42));
    }

    #[test]
    fn enter_server_runs_after_pending_leave_game() {
        // Given a restart immediately followed by a character selection
        let queue = TasksQueue::new();
        for (event, tick) in leave_game_events(CHAR_ID, "prontera".to_string(), 0, 1) {
            queue.add_to_index(event, tick);
        }
        let (event, _ack) = CharacterEnterServer::new(selected_character(42));
        queue.add_to_index(GameEvent::CharacterEnterServer(event), ENTER_SERVER_TICK_INDEX);
        // When
        let ticks: Vec<Vec<GameEvent>> = std::iter::from_fn(|| queue.pop()).collect();
        // Then
        let tick_of = |matches_event: fn(&GameEvent) -> bool| {
            ticks
                .iter()
                .position(|events| events.iter().any(matches_event))
                .expect("event should be queued")
        };
        let leave_tick = tick_of(|event| matches!(event, GameEvent::CharacterLeaveGame(_)));
        let enter_tick = tick_of(|event| matches!(event, GameEvent::CharacterEnterServer(_)));
        assert!(leave_tick < enter_tick, "leave tick {leave_tick}, enter tick {enter_tick}");
    }

    #[test]
    fn enter_server_loop_arm_inserts_and_acks() {
        // Given
        let context = before_each();
        let (event, ack) = CharacterEnterServer::new(selected_character(42));
        context.server.add_to_next_tick(GameEvent::CharacterEnterServer(event));
        assert!(context.server.state().get_character(CHAR_ID).is_none());
        // When
        Server::game_loop_iteration(&context.server, 0);
        // Then
        let character = context.server.state().get_character(CHAR_ID).expect("character should be inserted");
        assert_eq!((character.name.as_str(), character.account_id), ("Selected", 2000000));
        assert_eq!((character.x, character.y, character.dir, character.sex), (42, 43, 4, 1));
        assert_eq!(character.current_map_name(), "geffen.gat");
        assert_eq!(character.status.str, 7);
        assert!(!character.loaded_from_client_side);
        assert_eq!(ack.try_recv(), Ok(()));
    }

    /// Plays the game loop until the selecting thread returns.
    fn run_game_loop_until_finished<T>(server: &Server, selection: &JoinHandle<T>, mut after_tick: impl FnMut()) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !selection.is_finished() {
            assert!(Instant::now() < deadline, "the selection never returned");
            Server::game_loop_iteration(server, 0);
            after_tick();
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn select_char_without_pending_leave_enters() {
        // Given
        let context = saving_server();
        let loads = Arc::new(AtomicUsize::new(0));
        // When
        let selection = {
            let (server, loads) = (context.server.clone(), loads.clone());
            thread::spawn(move || {
                enter_server_after_pending_leave(&server, 2000000, Duration::from_secs(5), || {
                    loads.fetch_add(1, Ordering::SeqCst);
                    selected_character(42)
                })
            })
        };
        run_game_loop_until_finished(&context.server, &selection, || {});
        // Then
        assert!(selection.join().unwrap());
        assert_eq!(loads.load(Ordering::SeqCst), 1);
        assert_eq!(context.server.state().get_character(CHAR_ID).map(|c| c.x), Some(42));
    }

    #[test]
    fn select_char_refused_when_flush_times_out() {
        // Given a persistence thread that never acknowledges
        let (context, _unread_persistence_events) = saving_server_observing_persistence();
        let loads = Arc::new(AtomicUsize::new(0));
        // When
        let selection = {
            let (server, loads) = (context.server.clone(), loads.clone());
            thread::spawn(move || {
                enter_server_after_pending_leave(&server, 2000000, Duration::from_millis(300), || {
                    loads.fetch_add(1, Ordering::SeqCst);
                    selected_character(42)
                })
            })
        };
        run_game_loop_until_finished(&context.server, &selection, || {});
        // Then
        assert!(!selection.join().unwrap());
        assert_eq!(
            loads.load(Ordering::SeqCst),
            0,
            "the database must not be read before pending saves are written"
        );
        assert!(context.server.state().get_character(CHAR_ID).is_none());
    }

    #[test]
    fn select_char_barrier_timeout_skips_load() {
        // Given nobody runs the game loop
        let context = before_each();
        let mut loaded = false;
        // When
        let entered = enter_server_after_pending_leave(&context.server, 2000000, Duration::from_millis(20), || {
            loaded = true;
            selected_character(42)
        });
        for tick in 0..=ENTER_SERVER_TICK_INDEX as u128 + 1 {
            Server::game_loop_iteration(&context.server, tick * 40);
        }
        // Then
        assert!(!entered);
        assert!(!loaded, "the database must not be read");
        assert!(context.server.state().get_character(CHAR_ID).is_none());
    }

    #[test]
    fn loop_barrier_runs_after_pending_leave_game() {
        // Given
        let queue = TasksQueue::new();
        for (event, tick) in leave_game_events(CHAR_ID, "prontera".to_string(), 0, 1) {
            queue.add_to_index(event, tick);
        }
        let (barrier, _passed) = LoopBarrier::new();
        queue.add_to_index(
            GameEvent::PrepareEnter {
                account_id: 2000000,
                barrier,
            },
            ENTER_SERVER_TICK_INDEX,
        );
        // When
        let ticks: Vec<Vec<GameEvent>> = std::iter::from_fn(|| queue.pop()).collect();
        // Then
        let tick_of = |matches_event: fn(&GameEvent) -> bool| {
            ticks
                .iter()
                .position(|events| events.iter().any(matches_event))
                .expect("event should be queued")
        };
        let leave_tick = tick_of(|event| matches!(event, GameEvent::CharacterLeaveGame(_)));
        let barrier_tick = tick_of(|event| matches!(event, GameEvent::PrepareEnter { .. }));
        assert!(
            leave_tick < barrier_tick,
            "leave tick {leave_tick}, barrier tick {barrier_tick}"
        );
    }

    #[test]
    fn loop_barrier_ack_without_receiver_does_not_panic() {
        // Given
        let context = before_each();
        insert_idle_character(&context.server, 1);
        let (barrier, passed) = LoopBarrier::new();
        drop(passed);
        context.server.add_to_next_tick(GameEvent::LoopBarrier(barrier));
        // When
        Server::game_loop_iteration(&context.server, 0);
        // Then
        assert_eq!(context.server.state().characters().len(), 1);
        assert_eq!(context.server.state().get_character(CHAR_ID).map(|c| c.x), Some(1));
    }

    #[test]
    fn enter_server_taken_and_dropped_does_not_hang() {
        // Given
        let (event, ack) = CharacterEnterServer::new(selected_character(42));
        let cancel = event.cancel_handle();
        assert!(event.take().is_some());
        drop(event);
        // When
        let started = Instant::now();
        let entered = wait_enter_server(&ack, &cancel, Duration::from_millis(20));
        // Then
        assert!(!entered);
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn enter_server_acked_is_not_cancelled() {
        // Given
        let context = before_each();
        let (event, ack) = CharacterEnterServer::new(selected_character(42));
        let cancel = event.cancel_handle();
        context.server.add_to_next_tick(GameEvent::CharacterEnterServer(event));
        Server::game_loop_iteration(&context.server, 0);
        // When
        let entered = wait_enter_server(&ack, &cancel, Duration::from_millis(20));
        // Then
        assert!(entered);
        assert!(!cancel.cancel());
        assert_eq!(context.server.state().get_character(CHAR_ID).map(|c| c.x), Some(42));
    }

    #[test]
    fn select_char_loads_after_pending_leave_save() {
        // Given a restart just queued the leave of the character selected next
        let context = saving_server();
        insert_idle_character(&context.server, 1);
        for (event, tick) in leave_game_events(CHAR_ID, "prontera.gat".to_string(), 0, 1) {
            context.server.add_to_tick(event, tick);
        }
        let leave_done = Arc::new(AtomicBool::new(false));
        let loaded_after_leave = Arc::new(AtomicBool::new(false));
        // When
        let selection = {
            let server = context.server.clone();
            let (leave_done, loaded_after_leave) = (leave_done.clone(), loaded_after_leave.clone());
            thread::spawn(move || {
                enter_server_after_pending_leave(&server, 2000000, Duration::from_secs(5), || {
                    loaded_after_leave.store(leave_done.load(Ordering::SeqCst), Ordering::SeqCst);
                    selected_character(42)
                })
            })
        };
        // The loop must not run before the selection queued its first event,
        // otherwise a premature load could still happen after the leave.
        let deadline = Instant::now() + Duration::from_secs(10);
        while !["PrepareEnter", "CharacterEnterServer"]
            .iter()
            .any(|event| context.tasks_queue.content_as_str().contains(event))
        {
            assert!(Instant::now() < deadline, "the selection queued nothing");
            thread::sleep(Duration::from_millis(1));
        }
        run_game_loop_until_finished(&context.server, &selection, || {
            if context.server.state().get_character(CHAR_ID).is_none() {
                leave_done.store(true, Ordering::SeqCst);
            }
        });
        // Then
        assert!(selection.join().unwrap());
        assert!(
            loaded_after_leave.load(Ordering::SeqCst),
            "the character was loaded before the pending leave saved it"
        );
        assert_eq!(context.server.state().get_character(CHAR_ID).map(|c| c.x), Some(42));
    }

    #[test]
    fn enter_server_timeout_cancels_insert() {
        // Given
        let context = before_each();
        let (event, ack) = CharacterEnterServer::new(selected_character(42));
        let cancel = event.cancel_handle();
        context.server.add_to_next_tick(GameEvent::CharacterEnterServer(event));
        // When
        let entered = wait_enter_server(&ack, &cancel, Duration::from_millis(20));
        Server::game_loop_iteration(&context.server, 0);
        // Then
        assert!(!entered);
        assert!(
            context.server.state().get_character(CHAR_ID).is_none(),
            "a character whose selection timed out was inserted"
        );
    }

    #[test]
    fn select_char_stress_result_matches_state() {
        let context = saving_server();
        let mut rng = StdRng::seed_from_u64(55);
        let (mut entered_count, mut timed_out_after_load_count) = (0, 0);
        for iteration in 0..200 {
            // Given
            let timeout = Duration::from_millis(rng.gen_range(0..=30));
            let stall = Duration::from_millis(rng.gen_range(0..=30));
            let loaded = Arc::new(AtomicBool::new(false));
            // When
            let selection = {
                let (server, loaded) = (context.server.clone(), loaded.clone());
                thread::spawn(move || {
                    enter_server_after_pending_leave(&server, 2000000, timeout, || {
                        loaded.store(true, Ordering::SeqCst);
                        selected_character(42)
                    })
                })
            };
            // The loop stalls once before the first tick following the load, so
            // that some enters time out with their event still queued.
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut stalled = false;
            while !selection.is_finished() {
                assert!(Instant::now() < deadline, "iteration {iteration}: the selection never returned");
                if !stalled && loaded.load(Ordering::SeqCst) {
                    thread::sleep(stall);
                    stalled = true;
                }
                Server::game_loop_iteration(&context.server, 0);
                thread::sleep(Duration::from_millis(1));
            }
            let entered = selection.join().unwrap();
            for _ in 0..2 {
                Server::game_loop_iteration(&context.server, 0);
            }
            // Then
            assert_eq!(
                entered,
                context.server.state().get_character(CHAR_ID).is_some(),
                "iteration {iteration}: result does not match state, timeout {timeout:?}, stall {stall:?}"
            );
            if entered {
                entered_count += 1;
            } else if loaded.load(Ordering::SeqCst) {
                timed_out_after_load_count += 1;
            }
            context.server.state_mut().characters_mut().remove(&CHAR_ID);
        }
        assert!(
            entered_count > 0 && timed_out_after_load_count > 0,
            "both outcomes must be exercised: entered {entered_count}, timed out {timed_out_after_load_count}"
        );
    }

    #[test]
    fn enter_server_late_ack_after_take_succeeds() {
        // Given the game loop took the character but has not acknowledged yet
        let (event, ack) = CharacterEnterServer::new(selected_character(42));
        let cancel = event.cancel_handle();
        let game_loop_event = event.clone();
        assert!(game_loop_event.take().is_some());
        let late_ack = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            game_loop_event.acknowledge();
        });
        // When
        let entered = wait_enter_server(&ack, &cancel, Duration::from_millis(20));
        // Then
        late_ack.join().unwrap();
        assert!(
            entered,
            "a character already taken by the game loop was reported as not entered"
        );
    }
}

fn template_cities() -> Vec<CityConfig> {
    let config: Config = serde_json::from_value(template_config_json()).unwrap();
    config.maps.starting_maps
}

#[test]
fn empty_last_map_resolves_to_first_starting_map() {
    let resolved = resolve_last_position("", 0, 0, &template_cities());

    assert_eq!(resolved, ("tanthu".to_string(), 162, 233));
}

#[test]
fn empty_last_map_without_config_falls_back_to_tanthu() {
    let resolved = resolve_last_position("  ", 5, 6, &[]);

    assert_eq!(resolved, ("tanthu".to_string(), 162, 233));
}

#[test]
fn non_empty_last_map_is_kept() {
    let resolved = resolve_last_position("payon", 10, 20, &template_cities());

    assert_eq!(resolved, ("payon".to_string(), 10, 20));
}

#[test]
fn char_list_shows_tanthu_for_empty_last_map() {
    assert_eq!(char_list_map_name(""), "tanthu.gat");
    assert_eq!(char_list_map_name("payon"), "payon.gat");
}

#[test]
fn config_template_starting_maps_have_no_prontera() {
    let names: Vec<String> = template_cities().into_iter().map(|city| city.name).collect();

    assert_eq!(names, vec!["tanthu", "new_1-1"]);
}

#[test]
fn config_template_first_city_is_tanthu() {
    let config: Config = serde_json::from_value(template_config_json()).unwrap();
    let cities = &config.maps.cities;

    assert_eq!((cities[0].name.as_str(), cities[0].x, cities[0].y), ("tanthu", 162, 233));
    let prontera = cities.iter().find(|city| city.name == "prontera").unwrap();
    assert_eq!((prontera.x, prontera.y), (156, 191));
}

#[test]
fn account_setup_characters_start_on_tanthu() {
    let characters: Vec<serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string("../tools/account-setup/characters.json").unwrap()).unwrap();

    assert_eq!(characters.len(), 17);
    for character in &characters {
        for (map, x, y) in [("last_map", "last_x", "last_y"), ("save_map", "save_x", "save_y")] {
            assert_eq!(character[map], "tanthu");
            assert_eq!((character[x].as_i64(), character[y].as_i64()), (Some(162), Some(233)));
        }
    }
}

#[test]
fn char_enter_refused_without_session() {
    assert!(!char_enter_auth_ok(None, 7, 9));
}

#[test]
fn char_enter_refused_on_wrong_auth_code() {
    assert!(!char_enter_auth_ok(Some((7, 9)), 8, 9));
}

#[test]
fn char_enter_refused_on_wrong_user_level() {
    assert!(!char_enter_auth_ok(Some((7, 9)), 7, 10));
}

#[test]
fn char_enter_accepted_on_matching_codes() {
    assert!(char_enter_auth_ok(Some((7, 9)), 7, 9));
}

#[test]
fn char_enter_mismatch_keeps_existing_session() {
    let existing = Session::create_empty(2000000, 7, 9, 0, 20120307);

    let result = apply_char_enter(Some(&existing), 8, 9, || panic!("socket must not be taken on mismatch"), 1);

    assert!(result.is_none());
    assert!(existing.char_server_socket.is_none());
    assert_eq!((existing.auth_code, existing.user_level), (7, 9));
}
