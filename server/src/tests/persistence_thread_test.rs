use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use models::enums::skill_enums::SkillEnum;
use packets::packets::{Packet, PacketZcParChange};
use sqlx::postgres::PgPoolOptions;
use tokio::runtime::Runtime;

use crate::THREAD_CHANNEL_CAPACITY;
use crate::repository::{CharacterRepository, PgRepository};
use crate::server::Server;
use crate::server::model::events::persistence_event::{DeleteItems, IncreaseSkillLevel, PersistenceEvent, ResetSkills, StatusUpdate};
use crate::server::service::character::character_service::CharacterService;
use crate::server::service::character::skill_tree_service::SkillTreeService;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::status_service::StatusService;
use crate::tests::character_service_tests::before_each;
use crate::tests::common::character_helper::create_character;
use crate::tests::common::db_job_helper::disconnect_now;
use crate::tests::common::mocked_repository::MockedRepository;
use crate::tests::common::server_helper::{HandlerOutcome, TestServer, create_test_server, join_within};

const CHAR_ID: u32 = 1;
const JOIN_LIMIT: Duration = Duration::from_secs(5);

fn status(char_id: u32, column: &str, value: u32) -> PersistenceEvent {
    PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
        char_id,
        db_column: column.to_string(),
        value,
    })
}

fn reset_skills() -> PersistenceEvent {
    PersistenceEvent::ResetSkills(ResetSkills {
        char_id: CHAR_ID as i32,
        skills: vec![1],
    })
}

fn increase_skill() -> PersistenceEvent {
    PersistenceEvent::IncreaseSkillLevel(IncreaseSkillLevel {
        char_id: CHAR_ID as i32,
        skill: SkillEnum::NvBasic,
        increment: 1,
    })
}

fn delete_items() -> PersistenceEvent {
    PersistenceEvent::DeleteItemsFromInventory(DeleteItems {
        char_id: CHAR_ID as i32,
        item_inventory_id: 1,
        consumed: 1,
    })
}

fn prepare(repository: MockedRepository, capacity: usize) -> (TestServer, SyncSender<PersistenceEvent>, Receiver<PersistenceEvent>) {
    let server = create_test_server(repository);
    let (sender, receiver) = sync_channel(capacity);
    (server, sender, receiver)
}

fn spawn_persistence(server: &TestServer, receiver: Receiver<PersistenceEvent>) -> JoinHandle<()> {
    let server_ref = server.server.clone();
    let repository = server.server.repository.clone();
    thread::spawn(move || Server::persistence_thread(server_ref, receiver, repository))
}

fn start(repository: MockedRepository) -> (TestServer, SyncSender<PersistenceEvent>, JoinHandle<()>) {
    let (server, sender, receiver) = prepare(repository, THREAD_CHANNEL_CAPACITY);
    let handle = spawn_persistence(&server, receiver);
    (server, sender, handle)
}

#[test]
fn persistence_retries_transient_error_without_losing_writes() {
    let (server, sender, handle) = start(MockedRepository::with_transient_write_failures(2));

    let sent = [
        sender.send(status(CHAR_ID, "base_exp", 10)).is_ok(),
        sender.send(status(CHAR_ID, "base_exp", 20)).is_ok(),
        sender.send(status(CHAR_ID, "zeny", 5)).is_ok(),
        sender.send(PersistenceEvent::Shutdown).is_ok(),
    ];

    assert_eq!(join_within(handle, JOIN_LIMIT), HandlerOutcome::Completed);
    assert!(sent.iter().all(|ok| *ok), "{sent:?}");
    assert_eq!(server.repository.last_status(CHAR_ID, "base_exp"), Some(20));
    assert_eq!(server.repository.last_status(CHAR_ID, "zeny"), Some(5));
}

#[test]
fn persistence_drops_only_permanently_failing_write() {
    let repository = MockedRepository {
        permanent_failure_column: Some("bad_col".to_string()),
        ..Default::default()
    };
    let (server, sender, handle) = start(repository);

    let _ = sender.send(status(CHAR_ID, "bad_col", 1));
    let _ = sender.send(status(CHAR_ID, "base_exp", 7));
    let _ = sender.send(status(CHAR_ID, "base_exp", 8));
    let _ = sender.send(PersistenceEvent::Shutdown);

    assert_eq!(join_within(handle, JOIN_LIMIT), HandlerOutcome::Completed);
    assert_eq!(server.repository.last_status(CHAR_ID, "base_exp"), Some(8));
    assert_eq!(server.repository.last_status(CHAR_ID, "bad_col"), None);
}

#[test]
fn persistence_does_not_retry_increment_after_ambiguous_error() {
    let repository = MockedRepository {
        ambiguous_failures: true,
        transient_write_failures: 1.into(),
        ..Default::default()
    };
    let (server, sender, handle) = start(repository);

    let _ = sender.send(increase_skill());
    let _ = sender.send(reset_skills());
    let _ = sender.send(PersistenceEvent::Shutdown);

    assert_eq!(join_within(handle, JOIN_LIMIT), HandlerOutcome::Completed);
    let log = server.repository.write_log();
    assert!(!log.iter().any(|entry| entry.starts_with("skill_up:")), "{log:?}");
    assert!(log.contains(&format!("reset_skills:{CHAR_ID}")), "{log:?}");
}

#[test]
fn consume_is_not_retried_on_ambiguous() {
    let repository = MockedRepository {
        ambiguous_failures: true,
        transient_write_failures: 1.into(),
        ..Default::default()
    };
    let (server, sender, handle) = start(repository);

    let _ = sender.send(delete_items());
    let _ = sender.send(reset_skills());
    let _ = sender.send(PersistenceEvent::Shutdown);

    assert_eq!(join_within(handle, JOIN_LIMIT), HandlerOutcome::Completed);
    let log = server.repository.write_log();
    assert!(!log.iter().any(|entry| entry.starts_with("inventory_consume:")), "{log:?}");
    assert!(log.contains(&format!("reset_skills:{CHAR_ID}")), "{log:?}");
}

#[test]
fn persistence_keeps_order_of_ordered_writes() {
    let (server, sender, handle) = start(MockedRepository::with_transient_write_failures(1));

    let _ = sender.send(reset_skills());
    let _ = sender.send(increase_skill());
    let _ = sender.send(delete_items());
    let _ = sender.send(PersistenceEvent::Shutdown);

    assert_eq!(join_within(handle, JOIN_LIMIT), HandlerOutcome::Completed);
    assert_eq!(
        server.repository.write_log(),
        vec![
            format!("reset_skills:{CHAR_ID}"),
            format!("skill_up:{CHAR_ID}:{}", SkillEnum::NvBasic.id()),
            format!("inventory_consume:{CHAR_ID}"),
        ]
    );
}

#[test]
fn persistence_flushes_queued_writes_after_shutdown_request() {
    let (server, sender, receiver) = prepare(MockedRepository::default(), 16);
    for (column, value) in [("base_exp", 1), ("job_exp", 2), ("zeny", 3)] {
        sender.send(status(CHAR_ID, column, value)).unwrap();
    }
    sender.send(PersistenceEvent::Shutdown).unwrap();
    server.server.request_shutdown();

    let handle = spawn_persistence(&server, receiver);

    assert_eq!(join_within(handle, JOIN_LIMIT), HandlerOutcome::Completed);
    assert_eq!(server.repository.last_status(CHAR_ID, "base_exp"), Some(1));
    assert_eq!(server.repository.last_status(CHAR_ID, "job_exp"), Some(2));
    assert_eq!(server.repository.last_status(CHAR_ID, "zeny"), Some(3));
}

const COLUMNS: [&str; 3] = ["base_exp", "job_exp", "zeny"];

fn flood(sender: &SyncSender<PersistenceEvent>) -> (HashMap<(u32, &'static str), u32>, bool) {
    let mut expected = HashMap::new();
    let mut all_sent = true;
    for index in 0..3000u32 {
        let char_id = index % 10 + 1;
        let column = COLUMNS[(index / 10 % 3) as usize];
        expected.insert((char_id, column), index);
        all_sent &= sender.send(status(char_id, column, index)).is_ok();
    }
    (expected, all_sent)
}

#[test]
fn persistence_send_does_not_wait_for_slow_db() {
    let repository = MockedRepository {
        write_delay_millis: 2,
        ..Default::default()
    };
    let (server, sender, handle) = start(repository);

    let started = Instant::now();
    let (expected, all_sent) = flood(&sender);
    let sending_took = started.elapsed();
    let _ = sender.send(PersistenceEvent::Shutdown);

    assert!(all_sent);
    assert!(sending_took < Duration::from_millis(500), "sending took {sending_took:?}");
    assert_eq!(join_within(handle, Duration::from_secs(15)), HandlerOutcome::Completed);
    for ((char_id, column), value) in expected {
        assert_eq!(
            server.repository.last_status(char_id, column),
            Some(value),
            "{char_id} {column}"
        );
    }
    assert!(server.repository.log_count("batch") < 100);
}

#[test]
fn persistence_send_does_not_wait_while_db_is_down() {
    let repository = MockedRepository {
        write_delay_millis: 300,
        transient_write_failures: 5.into(),
        ..Default::default()
    };
    let (server, sender, handle) = start(repository);

    let started = Instant::now();
    let (expected, all_sent) = flood(&sender);
    let sending_took = started.elapsed();
    let _ = sender.send(PersistenceEvent::Shutdown);

    assert!(all_sent);
    assert!(sending_took < Duration::from_millis(500), "sending took {sending_took:?}");
    assert_eq!(join_within(handle, Duration::from_secs(20)), HandlerOutcome::Completed);
    for ((char_id, column), value) in expected {
        assert_eq!(
            server.repository.last_status(char_id, column),
            Some(value),
            "{char_id} {column}"
        );
    }
}

#[test]
fn status_update_survives_dead_persistence_channel() {
    let context = before_each(Arc::new(MockedRepository::default()));
    let (dead_sender, dead_receiver) = sync_channel::<PersistenceEvent>(1);
    drop(dead_receiver);
    let character_service = CharacterService::new(
        context.test_context.client_notification_sender(),
        dead_sender,
        Arc::new(MockedRepository::default()),
        GlobalConfigService::instance(),
        SkillTreeService::new(
            context.test_context.client_notification_sender(),
            GlobalConfigService::instance(),
        ),
        StatusService::instance(),
        Arc::new(Default::default()),
    );
    let mut character = create_character();
    character.status.base_exp = 10;
    character.status.base_level = 10;

    character_service.gain_base_exp(&mut character, 10);

    context
        .test_context
        .increment_latch()
        .wait_expected_count_with_timeout(1, Duration::from_millis(500));
    assert_eq!(character.status.base_exp, 20);
    assert_eq!(
        context.test_context.get_sent_packet(vec![PacketZcParChange::PACKET_ID]).len(),
        1
    );
}

#[test]
fn repository_returns_pool_error_without_panic() {
    let runtime = Arc::new(Runtime::new().unwrap());
    let pool = runtime.block_on(async {
        PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(300))
            .connect_lazy("postgresql://user:password@127.0.0.1:1/db")
            .unwrap()
    });
    let repository = PgRepository::from_pools(pool.clone(), pool, runtime.clone());

    let reset = runtime.block_on(repository.character_reset_skills(CHAR_ID as i32, vec![1]));
    let allocate = runtime.block_on(repository.character_allocate_skill_point(CHAR_ID as i32, 1, 1));

    assert!(reset.is_err());
    assert!(allocate.is_err());
}

#[test]
fn shutdown_writes_queued_events_before_final_save() {
    let repository = MockedRepository {
        write_delay_millis: 200,
        ..Default::default()
    };
    let (server, sender, receiver) = prepare(repository, 16);
    {
        let mut state = server.server.state_mut();
        let mut character = create_character();
        character.char_id = CHAR_ID;
        character.account_id = CHAR_ID;
        character.set_current_map("unmapped_test_map".to_string(), 0);
        state.insert_character(character).unwrap_or_else(|_| panic!("character inserted"));
    }
    sender.send(status(CHAR_ID, "base_exp", 9)).unwrap();
    let persistence = spawn_persistence(&server, receiver);
    let started = Instant::now();
    while server.repository.writes_started.load(Ordering::SeqCst) == 0 {
        assert!(started.elapsed() < JOIN_LIMIT, "persistence thread never started writing");
        thread::sleep(Duration::from_millis(5));
    }
    let jobs = server.server.take_state_jobs_receiver().unwrap();
    let game_thread = {
        let server_ref = server.server.clone();
        let notification_sender = server.test_context.client_notification_sender();
        thread::spawn(move || Server::game_thread_loop(server_ref, notification_sender, sender, jobs))
    };
    server.server.request_shutdown();

    assert_eq!(join_within(game_thread, Duration::from_secs(10)), HandlerOutcome::Completed);
    assert_eq!(join_within(persistence, Duration::from_secs(10)), HandlerOutcome::Completed);
    let status_at = server.repository.log_position("status:");
    let final_save_at = server.repository.log_position("characters_update:");
    assert!(
        status_at.is_some() && final_save_at.is_some(),
        "{:?}",
        server.repository.write_log()
    );
    assert!(status_at < final_save_at, "{:?}", server.repository.write_log());
}

#[test]
fn disconnect_removes_character_when_hotkey_save_fails() {
    let repository = MockedRepository {
        fail_hotkeys_save: true,
        ..Default::default()
    };
    let server = create_test_server(repository);
    {
        let mut state = server.server.state_mut();
        let mut character = create_character();
        character.char_id = CHAR_ID;
        character.account_id = CHAR_ID;
        character.set_current_map("unmapped_test_map".to_string(), 0);
        state.insert_character(character).unwrap_or_else(|_| panic!("character inserted"));
    }

    disconnect_now(&server.server, CHAR_ID);

    assert!(server.server.state().get_character(CHAR_ID).is_none());
}

#[test]
fn disconnect_character_removes_character_when_save_fails() {
    let repository = MockedRepository {
        fail_characters_update: true,
        ..Default::default()
    };
    let server = create_test_server(repository);
    {
        let mut state = server.server.state_mut();
        let mut character = create_character();
        character.char_id = CHAR_ID;
        character.account_id = CHAR_ID;
        character.set_current_map("unmapped_test_map".to_string(), 0);
        state.insert_character(character).unwrap_or_else(|_| panic!("character inserted"));
    }

    disconnect_now(&server.server, CHAR_ID);

    assert!(server.server.state().get_character(CHAR_ID).is_none());
}
