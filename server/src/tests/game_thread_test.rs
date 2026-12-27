use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Barrier, Mutex, mpsc};
use std::thread::{self, JoinHandle, ThreadId};
use std::time::{Duration, Instant};

use models::enums::EnumWithMaskValueU64;
use models::enums::bonus::BonusType;
use models::enums::skill_enums::SkillEnum;
use models::status_bonus::{StatusBonusFlag, TemporaryStatusBonus, TemporaryStatusBonuses};
use packets::packets::{Packet, PacketChSelectChar, PacketCzEnter, PacketCzRequestMove};

use crate::server::Server;
use crate::server::game_loop::{Step, StepSchedule};
use crate::server::model::connection::Connection;
use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::{CharacterApplyTemporaryBonuses, CharacterKillMonster, CharacterSkillUpgrade, GameEvent};
use crate::server::model::events::persistence_event::PersistenceEvent;
use crate::server::model::map_instance::MapInstanceKey;
use crate::server::model::session::Session;
use crate::server::request_handler::atcommand::{handle_go, handle_warp};
use crate::server::request_handler::movement::handle_char_move;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::state::character::{Character, CharacterAction};
use crate::tests::common::character_helper::create_character;
use crate::tests::common::mocked_repository::MockedRepository;
use crate::tests::common::server_helper::{HandlerOutcome, JobDriver, TestServer, create_test_server, join_within};
use crate::tests::common::{CITY_MAP, REAL_MAP};

const ACCOUNT_ID: u32 = 2_000_000;
const CHAR_ID: u32 = 150_000;
const AUTH_CODE: i32 = 42;
const USER_LEVEL: u32 = 7;
const HANDLER_TIME_LIMIT: Duration = Duration::from_secs(5);

fn server_with_stored_char() -> TestServer {
    create_test_server(MockedRepository::with_stored_char(CHAR_ID as i32, "unmapped_test_map"))
}

fn char_connection_session(char_connection: &Arc<Connection>) -> Session {
    Session::create_empty(ACCOUNT_ID, AUTH_CODE, USER_LEVEL, 0).recreate_with_char_connection(char_connection.clone())
}

fn ch_select_char() -> Box<dyn Packet> {
    let mut packet = PacketChSelectChar::new();
    packet.set_char_num(0);
    Box::new(packet)
}

fn cz_enter2(aid: u32, gid: u32) -> Box<dyn Packet> {
    let mut packet = PacketCzEnter::new();
    packet.set_aid(aid);
    packet.set_gid(gid);
    packet.set_auth_code(AUTH_CODE);
    Box::new(packet)
}

fn character_on_map(char_id: u32, account_id: u32, map: &str) -> Character {
    let mut character = create_character();
    character.char_id = char_id;
    character.account_id = account_id;
    character.set_current_map(map.to_string(), 0);
    character
}

fn session_of(account_id: u32, char_id: u32) -> Arc<Session> {
    Arc::new(Session::create_empty(account_id, AUTH_CODE, USER_LEVEL, 0).recreate_with_character(char_id))
}

fn change_map_events(server: &TestServer, char_id: u32) -> Vec<(String, u8)> {
    server
        .queued_events()
        .into_iter()
        .flatten()
        .filter_map(|event| match event {
            GameEvent::CharacterChangeMap(change) if change.char_id == char_id => Some((change.new_map_name, change.new_instance_id)),
            _ => None,
        })
        .collect()
}

#[test]
fn select_char_inserts_character_on_game_thread() {
    let server = server_with_stored_char();
    let char_connection = server.connection();
    server.add_session(char_connection_session(&char_connection));
    let _driver = JobDriver::start(&server.server);

    let outcome = join_within(server.dispatch(&char_connection, ch_select_char), HANDLER_TIME_LIMIT);

    assert_eq!(outcome, HandlerOutcome::Completed);
    assert!(server.on_state(|state| state.get_character(CHAR_ID).is_some()));
}

#[test]
fn concurrent_first_entry_creates_one_map_instance() {
    let server = server_with_stored_char();
    let second_char_id = CHAR_ID + 1;
    let second_account_id = ACCOUNT_ID + 1;
    let first_connection = server.connection();
    let second_connection = server.connection();
    {
        let mut state = server.server.state_mut();
        state
            .insert_character(character_on_map(CHAR_ID, ACCOUNT_ID, REAL_MAP))
            .unwrap_or_else(|_| panic!("character inserted"));
        state
            .insert_character(character_on_map(second_char_id, second_account_id, REAL_MAP))
            .unwrap_or_else(|_| panic!("character inserted"));
    }
    server.add_session(
        Session::create_empty(ACCOUNT_ID, AUTH_CODE, USER_LEVEL, 0)
            .recreate_with_char_connection(first_connection.clone())
            .recreate_with_character(CHAR_ID),
    );
    server.add_session(
        Session::create_empty(second_account_id, AUTH_CODE, USER_LEVEL, 0)
            .recreate_with_char_connection(second_connection.clone())
            .recreate_with_character(second_char_id),
    );
    let _driver = JobDriver::start(&server.server);
    let barrier = Arc::new(Barrier::new(2));

    let first = {
        let barrier = barrier.clone();
        server.dispatch(&first_connection, move || {
            barrier.wait();
            cz_enter2(ACCOUNT_ID, CHAR_ID)
        })
    };
    let second = {
        let barrier = barrier.clone();
        server.dispatch(&second_connection, move || {
            barrier.wait();
            cz_enter2(second_account_id, second_char_id)
        })
    };

    assert_eq!(join_within(first, HANDLER_TIME_LIMIT), HandlerOutcome::Completed);
    assert_eq!(join_within(second, HANDLER_TIME_LIMIT), HandlerOutcome::Completed);
    let instances = server.on_state(|state| state.map_instances().get(REAL_MAP).map(|instances| instances.len()));
    assert_eq!(instances, Some(1));
    assert_eq!(server.on_state(|state| state.map_instances_count().load(Ordering::SeqCst)), 1);
    let (total_instances, misfiled) = server.on_state(|state| {
        let total: usize = state.map_instances().values().map(|instances| instances.len()).sum();
        let misfiled: Vec<String> = state
            .map_instances()
            .iter()
            .flat_map(|(key, instances)| instances.iter().map(move |instance| (key, instance)))
            .filter(|(key, instance)| key.as_str() != instance.name())
            .map(|(key, instance)| format!("{key} holds {}", instance.name()))
            .collect();
        (total, misfiled)
    });
    assert_eq!(total_instances, 1);
    assert!(misfiled.is_empty(), "{misfiled:?}");
    let events: Vec<(u32, String, u8)> = server
        .queued_events()
        .into_iter()
        .flatten()
        .filter_map(|event| match event {
            GameEvent::CharacterChangeMap(change) => Some((change.char_id, change.new_map_name, change.new_instance_id)),
            _ => None,
        })
        .collect();
    assert!(events.contains(&(CHAR_ID, REAL_MAP.to_string(), 0)), "{events:?}");
    assert!(events.contains(&(second_char_id, REAL_MAP.to_string(), 0)), "{events:?}");
}

#[test]
fn warp_paths_run_on_game_thread() {
    let server = server_with_stored_char();
    server
        .server
        .state_mut()
        .insert_character(character_on_map(CHAR_ID, ACCOUNT_ID, REAL_MAP))
        .unwrap_or_else(|_| panic!("character inserted"));
    let _driver = JobDriver::start(&server.server);
    let session = session_of(ACCOUNT_ID, CHAR_ID);

    let warp_reply = {
        let server_ref = server.server.clone();
        let session = session.clone();
        thread::spawn(move || handle_warp(server_ref.as_ref(), session, vec![CITY_MAP, "150", "150"]))
            .join()
            .expect("handle_warp must not panic")
    };
    let go_reply = {
        let server_ref = server.server.clone();
        let session = session.clone();
        thread::spawn(move || handle_go(server_ref.as_ref(), session, vec![CITY_MAP]))
            .join()
            .expect("handle_go must not panic")
    };
    let teleport = {
        let server_ref = server.server.clone();
        thread::spawn(move || {
            let skill = GlobalConfigService::instance().get_skill_config_by_name("AL_TELEPORT");
            server_ref
                .script_skill_service()
                .handle_skill(server_ref.as_ref(), skill, 1, false, CHAR_ID);
        })
        .join()
    };

    let (x, y) = server.on_state(|state| {
        let character = state.get_character(CHAR_ID).unwrap();
        (character.x(), character.y())
    });
    assert_eq!(warp_reply, format!("Warp to map {CITY_MAP} at {x},{y}"));
    assert!(go_reply.starts_with("Warping at"), "{go_reply}");
    assert!(teleport.is_ok(), "AL_TELEPORT must not panic");
    let changes = change_map_events(&server, CHAR_ID);
    assert_eq!(changes.len(), 3, "{changes:?}");
}

#[test]
fn steps_run_on_one_thread_in_fixed_order() {
    let start = 1_000_000u128;
    let mut schedule = StepSchedule::starting_at(start);
    let mut log: Vec<(u128, Step, ThreadId)> = Vec::new();
    let mut in_step = false;

    for now in start..start + 400 {
        schedule.run_due(now, |step| {
            assert!(!in_step, "a step started while another one was running");
            in_step = true;
            log.push((now, step, thread::current().id()));
            in_step = false;
        });
    }

    let movement = log.iter().filter(|(_, step, _)| *step == Step::Movement).count();
    let game = log.iter().filter(|(_, step, _)| *step == Step::Game).count();
    assert_eq!((movement, game), (20, 10));
    for (index, (now, step, _)) in log.iter().enumerate() {
        if *step == Step::Game && (now - start) % 20 == 0 {
            assert_eq!(log[index - 1].0, *now);
            assert_eq!(log[index - 1].1, Step::Movement, "movement must run before game at {now}");
        }
    }
    assert!(log.iter().all(|(_, _, thread_id)| *thread_id == thread::current().id()));
}

#[test]
fn late_schedule_does_not_burst() {
    let start = 1_000_000u128;
    let mut schedule = StepSchedule::starting_at(start);
    let now = start + 130;
    let mut ran = Vec::new();

    schedule.run_due(now, |step| ran.push(step));

    assert_eq!(ran, vec![Step::Movement, Step::Game]);
    assert_eq!(schedule.next_movement, now + 20);
    assert_eq!(schedule.next_game, now + 40);
}

#[test]
fn panic_in_step_does_not_stop_game_thread() {
    let server = server_with_stored_char();
    server
        .server
        .state_mut()
        .insert_character(character_on_map(CHAR_ID, ACCOUNT_ID, "unmapped_test_map"))
        .unwrap_or_else(|_| panic!("character inserted"));
    server
        .tasks_queue
        .add_to_first_index(GameEvent::CharacterKillMonster(CharacterKillMonster {
            char_id: CHAR_ID,
            mob_id: 1002,
            mob_x: 10,
            mob_y: 10,
            map_instance_key: MapInstanceKey::new("no_such_map".to_string(), 0),
            mob_base_exp: 1,
            mob_job_exp: 1,
        }));
    server.tasks_queue.add_to_index(GameEvent::CharacterJoinGame(CHAR_ID), 1);
    let mut schedule = StepSchedule::starting_at(1_000);
    let notifications = server.test_context.received_notification();
    let notification_sender = server.test_context.client_notification_sender();
    let persistence_sender = server.test_context.persistence_event_sender();

    server
        .server
        .run_due_steps(1_000, &mut schedule, &notification_sender, &persistence_sender);
    server
        .server
        .run_due_steps(1_040, &mut schedule, &notification_sender, &persistence_sender);

    assert_eq!(server.server.game_thread_panics(), 1);
    let deadline = Instant::now() + Duration::from_secs(2);
    while notifications.lock().unwrap().is_empty() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(
        !notifications.lock().unwrap().is_empty(),
        "CharacterJoinGame after the panic was not processed"
    );
}

const OTHER_CHAR_ID: u32 = CHAR_ID + 1;
const STEP_TICK: u128 = 100_000;

fn panicking_kill_event() -> GameEvent {
    GameEvent::CharacterKillMonster(CharacterKillMonster {
        char_id: CHAR_ID,
        mob_id: 1002,
        mob_x: 10,
        mob_y: 10,
        map_instance_key: MapInstanceKey::new("no_such_map".to_string(), 0),
        mob_base_exp: 1,
        mob_job_exp: 1,
    })
}

fn run_one_game_step(server: &TestServer) {
    let mut schedule = StepSchedule::starting_at(STEP_TICK);
    let notification_sender = server.test_context.client_notification_sender();
    let persistence_sender = server.test_context.persistence_event_sender();
    server
        .server
        .run_due_steps(STEP_TICK, &mut schedule, &notification_sender, &persistence_sender);
}

fn notified_char_ids(server: &TestServer) -> Vec<u32> {
    let notifications = server.test_context.received_notification();
    let deadline = Instant::now() + Duration::from_millis(500);
    while notifications.lock().unwrap().is_empty() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    notifications
        .lock()
        .unwrap()
        .iter()
        .filter_map(|notification| match notification {
            Notification::Char(char_notification) => Some(char_notification.char_id()),
            Notification::Area(_) => None,
        })
        .collect()
}

#[test]
fn panicking_event_does_not_drop_rest_of_batch() {
    let server = server_with_stored_char();
    server
        .server
        .state_mut()
        .insert_character(character_on_map(CHAR_ID, ACCOUNT_ID, "unmapped_test_map"))
        .unwrap_or_else(|_| panic!("character inserted"));
    server.tasks_queue.add_to_first_index(panicking_kill_event());
    server.tasks_queue.add_to_first_index(GameEvent::CharacterJoinGame(CHAR_ID));

    run_one_game_step(&server);

    assert_eq!(server.server.game_thread_panics(), 1);
    assert!(
        notified_char_ids(&server).contains(&CHAR_ID),
        "CharacterJoinGame queued after the panicking event in the same batch was dropped"
    );
}

#[test]
fn two_panicking_events_are_counted_and_isolated() {
    let server = server_with_stored_char();
    {
        let mut state = server.server.state_mut();
        state
            .insert_character(character_on_map(CHAR_ID, ACCOUNT_ID, "unmapped_test_map"))
            .unwrap_or_else(|_| panic!("character inserted"));
        state
            .insert_character(character_on_map(OTHER_CHAR_ID, ACCOUNT_ID + 1, "unmapped_test_map"))
            .unwrap_or_else(|_| panic!("character inserted"));
    }
    server.tasks_queue.add_to_first_index(panicking_kill_event());
    server.tasks_queue.add_to_first_index(GameEvent::CharacterJoinGame(CHAR_ID));
    server.tasks_queue.add_to_first_index(panicking_kill_event());
    server.tasks_queue.add_to_first_index(GameEvent::CharacterJoinGame(OTHER_CHAR_ID));

    run_one_game_step(&server);

    assert_eq!(server.server.game_thread_panics(), 2);
    let notified = notified_char_ids(&server);
    assert!(notified.contains(&CHAR_ID), "first normal event did not run");
    assert!(notified.contains(&OTHER_CHAR_ID), "second normal event did not run");
}

#[test]
fn panicking_character_does_not_skip_others() {
    let server = server_with_stored_char();
    {
        let mut state = server.server.state_mut();
        let mut first = character_on_map(CHAR_ID, ACCOUNT_ID, "unmapped_test_map");
        let mut second = character_on_map(OTHER_CHAR_ID, ACCOUNT_ID + 1, "unmapped_test_map");
        first.status.hp = 1;
        second.status.hp = 1;
        state.insert_character(first).unwrap_or_else(|_| panic!("character inserted"));
        state.insert_character(second).unwrap_or_else(|_| panic!("character inserted"));
    }
    let (panicking_id, healthy_id) = {
        let state = server.server.state();
        let mut ids = state.characters().keys().copied();
        (ids.next().unwrap(), ids.next().unwrap())
    };
    {
        let mut state = server.server.state_mut();
        let panicking = state.characters_mut().get_mut(&panicking_id).unwrap();
        panicking.action = CharacterAction::UsingSkill {
            target_id: None,
            skill_id: 5,
        };
        panicking.skill_in_use = None;
    }

    run_one_game_step(&server);

    assert_eq!(server.server.game_thread_panics(), 1);
    let healthy_hp = server.server.state().characters().get(&healthy_id).unwrap().status.hp;
    assert!(
        healthy_hp > 1,
        "character after the panicking one did not regen, hp {}",
        healthy_hp
    );
}

#[test]
fn skill_upgrade_with_unknown_id_is_ignored() {
    let server = server_with_stored_char();
    let mut character = character_on_map(CHAR_ID, ACCOUNT_ID, "unmapped_test_map");
    character.status.skill_point = 5;
    server
        .server
        .state_mut()
        .insert_character(character)
        .unwrap_or_else(|_| panic!("character inserted"));
    server
        .tasks_queue
        .add_to_first_index(GameEvent::CharacterSkillUpgrade(CharacterSkillUpgrade {
            char_id: CHAR_ID,
            skill_id: 60000,
        }));

    run_one_game_step(&server);

    assert_eq!(server.server.game_thread_panics(), 0);
    assert_eq!(server.server.state().characters().get(&CHAR_ID).unwrap().status.skill_point, 5);
}

fn agi_buff_event(char_id: u32) -> GameEvent {
    GameEvent::CharacterApplyTemporaryBonuses(CharacterApplyTemporaryBonuses {
        char_id,
        bonuses: TemporaryStatusBonuses::new(vec![TemporaryStatusBonus::with_duration(
            BonusType::Agi(12),
            StatusBonusFlag::Default.as_flag(),
            0,
            60_000,
            SkillEnum::AlIncagi.id() as u16,
        )]),
    })
}

#[test]
fn test_target_buff_for_player_who_left_is_dropped() {
    let server = server_with_stored_char();
    {
        let mut state = server.server.state_mut();
        state
            .insert_character(character_on_map(CHAR_ID, ACCOUNT_ID, "unmapped_test_map"))
            .unwrap_or_else(|_| panic!("character inserted"));
        state
            .insert_character(character_on_map(OTHER_CHAR_ID, ACCOUNT_ID + 1, "unmapped_test_map"))
            .unwrap_or_else(|_| panic!("character inserted"));
        state.remove_character(CHAR_ID);
    }
    server.tasks_queue.add_to_first_index(agi_buff_event(CHAR_ID));
    server.tasks_queue.add_to_first_index(agi_buff_event(OTHER_CHAR_ID));

    run_one_game_step(&server);

    assert_eq!(server.server.game_thread_panics(), 0);
    let state = server.server.state();
    assert!(state.characters().get(&CHAR_ID).is_none());
    assert!(
        !state.characters().get(&OTHER_CHAR_ID).unwrap().status.temporary_bonuses.is_empty(),
        "event queued after the dropped one was not applied"
    );
}

#[test]
fn test_target_buff_skips_dead_player() {
    let server = server_with_stored_char();
    {
        let mut state = server.server.state_mut();
        let mut dead = character_on_map(CHAR_ID, ACCOUNT_ID, "unmapped_test_map");
        dead.action = CharacterAction::Dead;
        state.insert_character(dead).unwrap_or_else(|_| panic!("character inserted"));
        state
            .insert_character(character_on_map(OTHER_CHAR_ID, ACCOUNT_ID + 1, "unmapped_test_map"))
            .unwrap_or_else(|_| panic!("character inserted"));
    }
    server.tasks_queue.add_to_first_index(agi_buff_event(CHAR_ID));
    server.tasks_queue.add_to_first_index(agi_buff_event(OTHER_CHAR_ID));

    run_one_game_step(&server);

    assert_eq!(server.server.game_thread_panics(), 0);
    let state = server.server.state();
    assert!(state.characters().get(&CHAR_ID).unwrap().status.temporary_bonuses.is_empty());
    assert!(!state.characters().get(&OTHER_CHAR_ID).unwrap().status.temporary_bonuses.is_empty());
}

#[test]
fn panic_in_job_returns_none_and_loop_continues() {
    let server = server_with_stored_char();
    let _driver = JobDriver::start(&server.server);

    let panicking: Option<u8> = server.server.on_game_thread(|_, _| panic!("job failure"));
    let normal = server.server.on_game_thread(|_, _| 5u8);

    assert_eq!(panicking, None);
    assert_eq!(normal, Some(5));
    assert_eq!(server.server.game_thread_panics(), 1);
}

#[test]
fn on_game_thread_times_out_when_loop_stopped() {
    let server = server_with_stored_char();
    let server_ref = server.server.clone();
    thread::spawn(move || server_ref.bind_game_thread()).join().unwrap();
    let started = Instant::now();

    let result = server.server.on_game_thread(|_, _| 1u8);

    assert_eq!(result, None);
    assert!(
        started.elapsed() <= Duration::from_millis(2500),
        "waited {:?}",
        started.elapsed()
    );
}

#[test]
fn timed_out_job_never_runs_later() {
    let server = server_with_stored_char();
    let receiver = server.server.take_state_jobs_receiver().unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let driver = {
        let server_ref = server.server.clone();
        let barrier = barrier.clone();
        thread::spawn(move || {
            server_ref.bind_game_thread();
            barrier.wait();
            while let Ok(job) = receiver.try_recv() {
                server_ref.run_state_job(job);
            }
        })
    };
    let ran = Arc::new(AtomicBool::new(false));
    let ran_in_job = ran.clone();
    thread::sleep(Duration::from_millis(50));

    let result = server.server.on_game_thread(move |_, _| ran_in_job.store(true, Ordering::SeqCst));
    barrier.wait();
    driver.join().unwrap();

    assert_eq!(result, None);
    assert!(!ran.load(Ordering::SeqCst), "a job abandoned by its caller ran later");
}

#[test]
fn running_job_is_awaited_past_timeout() {
    let server = server_with_stored_char();
    let _driver = JobDriver::start(&server.server);

    let result = server.server.on_game_thread(|_, _| {
        thread::sleep(Duration::from_millis(2500));
        9u8
    });

    assert_eq!(result, Some(9));
}

#[test]
fn on_game_thread_runs_inline_on_owner_or_unbound() {
    let server = server_with_stored_char();

    let unbound = server.server.on_game_thread(|_, _| 1u8);
    let _driver = JobDriver::start(&server.server);
    let nested = server.server.on_game_thread(|server, _| server.on_game_thread(|_, _| 7u8));

    assert_eq!(unbound, Some(1));
    assert_eq!(nested, Some(Some(7)));
}

#[test]
fn shutdown_saves_after_last_step() {
    let server = create_test_server(MockedRepository::with_slow_save(150));
    {
        let mut state = server.server.state_mut();
        for offset in 0..3 {
            state
                .insert_character(character_on_map(CHAR_ID + offset, ACCOUNT_ID + offset, "unmapped_test_map"))
                .unwrap_or_else(|_| panic!("character inserted"));
        }
    }
    let receiver = server.server.take_state_jobs_receiver().unwrap();
    let game_thread = {
        let server_ref = server.server.clone();
        let notification_sender = server.test_context.client_notification_sender();
        let persistence_sender = server.test_context.persistence_event_sender();
        thread::spawn(move || Server::game_thread_loop(server_ref, notification_sender, persistence_sender, receiver))
    };
    thread::sleep(Duration::from_millis(100));

    server.server.request_shutdown();
    let outcome = join_within(game_thread, Duration::from_secs(5));

    assert_eq!(outcome, HandlerOutcome::Completed);
    server.test_context.wait_for_persistence_event(&PersistenceEvent::Shutdown);
    assert_eq!(server.repository.saves_completed(), 1, "Shutdown must come after the save");
    let batches = server.repository.saved_char_batches();
    assert_eq!(batches.len(), 1);
    let mut saved = batches[0].clone();
    saved.sort();
    assert_eq!(saved, vec![CHAR_ID as i32, CHAR_ID as i32 + 1, CHAR_ID as i32 + 2]);
    let events = server.test_context.received_persistence_events();
    assert_eq!(events.lock().unwrap().last(), Some(&PersistenceEvent::Shutdown));
}

#[test]
#[cfg_attr(debug_assertions, ignore = "stress run, use --release")]
fn state_jobs_stress_no_race() {
    const THREADS: u32 = 8;
    const MAX_OWNED_PER_WORKER: usize = 25;
    const MAX_INSERTS: u32 = 200;
    const RUN: Duration = Duration::from_secs(3);
    let server = create_test_server(MockedRepository::default());
    let receiver = server.server.take_state_jobs_receiver().unwrap();
    let game_thread = {
        let server_ref = server.server.clone();
        let notification_sender = server.test_context.client_notification_sender();
        let persistence_sender = server.test_context.persistence_event_sender();
        thread::spawn(move || Server::game_thread_loop(server_ref, notification_sender, persistence_sender, receiver))
    };
    thread::sleep(Duration::from_millis(50));
    let deadline = Instant::now() + RUN;

    let inserted_ids: Arc<Mutex<HashSet<u32>>> = Arc::default();
    let logged_out_ids: Arc<Mutex<HashSet<u32>>> = Arc::default();
    let insert_attempts = Arc::new(AtomicU32::new(0));
    let unanswered_jobs = Arc::new(AtomicU32::new(0));

    let workers: Vec<JoinHandle<()>> = (0..THREADS)
        .map(|worker| {
            let server_ref = server.server.clone();
            let inserted_ids = inserted_ids.clone();
            let logged_out_ids = logged_out_ids.clone();
            let insert_attempts = insert_attempts.clone();
            let unanswered_jobs = unanswered_jobs.clone();
            thread::spawn(move || {
                use rand::{Rng, SeedableRng};
                let mut rng = rand::rngs::StdRng::seed_from_u64(worker as u64 + 1);
                let mut owned: Vec<u32> = Vec::new();
                let mut next_id = 300_000 + worker * 10_000;
                while Instant::now() < deadline {
                    let can_insert = owned.len() < MAX_OWNED_PER_WORKER && insert_attempts.load(Ordering::Relaxed) < MAX_INSERTS;
                    let action = if can_insert { rng.gen_range(0..4) } else { rng.gen_range(1..4) };
                    match action {
                        0 => {
                            let char_id = next_id;
                            next_id += 1;
                            insert_attempts.fetch_add(1, Ordering::Relaxed);
                            let inserted = server_ref.on_game_thread(move |_, state| {
                                state
                                    .insert_character(character_on_map(char_id, 5_000_000 + char_id, REAL_MAP))
                                    .unwrap_or_else(|_| panic!("character inserted"));
                            });
                            if inserted.is_some() {
                                inserted_ids.lock().unwrap().insert(char_id);
                                owned.push(char_id);
                            } else {
                                unanswered_jobs.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                        1 if !owned.is_empty() => {
                            let char_id = owned.swap_remove(rng.gen_range(0..owned.len()));
                            let session = session_of(5_000_000 + char_id, char_id);
                            if crate::server::request_handler::char::schedule_character_logout(server_ref.as_ref(), &session) {
                                logged_out_ids.lock().unwrap().insert(char_id);
                            }
                        }
                        2 if !owned.is_empty() => {
                            let char_id = owned[rng.gen_range(0..owned.len())];
                            let session = session_of(5_000_000 + char_id, char_id);
                            handle_warp(server_ref.as_ref(), session, vec![REAL_MAP, "150", "150"]);
                        }
                        _ => {
                            let probe = owned.first().copied().unwrap_or(CHAR_ID);
                            if server_ref
                                .on_game_thread(move |_, state| state.get_character(probe).map(|c| c.char_id))
                                .is_none()
                            {
                                unanswered_jobs.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    }
                }
            })
        })
        .collect();
    workers.into_iter().for_each(|worker| worker.join().expect("worker panicked"));

    let live_ids = |server: &Server| server.on_game_thread(|_, state| state.characters().keys().copied().collect::<HashSet<u32>>());
    let settle_deadline = Instant::now() + Duration::from_secs(30);
    let mut stable_reads = 0;
    let mut previous: Option<HashSet<u32>> = None;
    while stable_reads < 5 && Instant::now() < settle_deadline {
        thread::sleep(Duration::from_millis(100));
        let current = live_ids(&server.server);
        stable_reads = if current.is_some() && current == previous {
            stable_reads + 1
        } else {
            0
        };
        previous = current;
    }
    let live = previous.expect("game thread never answered after the workers stopped");
    let inserted = inserted_ids.lock().unwrap().clone();
    let logged_out = logged_out_ids.lock().unwrap().clone();
    let expected: HashSet<u32> = inserted.difference(&logged_out).copied().collect();
    server.server.request_shutdown();
    let outcome = join_within(game_thread, Duration::from_secs(10));

    assert_eq!(outcome, HandlerOutcome::Completed);
    assert_eq!(server.server.game_thread_panics(), 0);
    assert_eq!(unanswered_jobs.load(Ordering::Relaxed), 0, "state jobs went unanswered");
    assert!(!logged_out.is_empty(), "no logout was exercised");
    let phantom: Vec<_> = live.difference(&expected).collect();
    let lost: Vec<_> = expected.difference(&live).collect();
    assert!(phantom.is_empty() && lost.is_empty(), "phantom: {phantom:?}, lost: {lost:?}");
}

#[test]
fn move_request_reads_character_on_game_thread() {
    let server = server_with_stored_char();
    let map_connection = server.connection();
    let session = session_of(ACCOUNT_ID, CHAR_ID);
    let _driver = JobDriver::start(&server.server);
    server
        .server
        .on_game_thread(|_, state| {
            state
                .insert_character(character_on_map(CHAR_ID, ACCOUNT_ID, "unmapped_test_map"))
                .unwrap_or_else(|_| panic!("character inserted"))
        })
        .unwrap();

    let handler = {
        let server_ref = server.server.clone();
        let test_server = server.test_context.client_notification_sender();
        thread::spawn(move || {
            let mut packet = PacketCzRequestMove::new();
            packet.set_dest([0, 0, 0]);
            let request = crate::server::model::request::Request::new(
                GlobalConfigService::instance().config(),
                None,
                map_connection,
                &packet,
                test_server,
            );
            let mut request = request;
            request.set_session(session);
            handle_char_move(server_ref.as_ref(), request);
        })
    };

    assert_eq!(join_within(handler, HANDLER_TIME_LIMIT), HandlerOutcome::Completed);
}

#[test]
fn state_job_runs_while_every_step_is_late() {
    let server = create_test_server(MockedRepository::with_slow_save(60));
    {
        let mut state = server.server.state_mut();
        for offset in 0..100 {
            state
                .insert_character(character_on_map(CHAR_ID + offset, ACCOUNT_ID + offset, "unmapped_test_map"))
                .unwrap_or_else(|_| panic!("character inserted"));
            server
                .tasks_queue
                .add_to_index(GameEvent::CharacterLeaveGame((CHAR_ID + offset, 0)), offset as usize);
        }
    }
    let receiver = server.server.take_state_jobs_receiver().unwrap();
    let game_thread = {
        let server_ref = server.server.clone();
        let notification_sender = server.test_context.client_notification_sender();
        let persistence_sender = server.test_context.persistence_event_sender();
        thread::spawn(move || Server::game_thread_loop(server_ref, notification_sender, persistence_sender, receiver))
    };
    thread::sleep(Duration::from_millis(200));

    let started = Instant::now();
    let result = server.server.on_game_thread(|_, _| 7u8);
    let waited = started.elapsed();

    server.server.request_shutdown();
    assert_eq!(join_within(game_thread, Duration::from_secs(10)), HandlerOutcome::Completed);
    assert_eq!(result, Some(7));
    assert!(waited < Duration::from_secs(1), "waited {waited:?}");
}

mod db_jobs {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI32, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use models::item::DroppedItem;
    use movement::position::Position;
    use packets::packets::{PacketZcEquipmentItemList, PacketZcItemPickupAck};

    use super::*;
    use crate::server::model::events::game_event::{CharacterAddItems, CharacterPickUpItem, CharacterRemoveItem, CharacterRemoveItems};
    use crate::server::model::events::map_event::MapEvent;
    use crate::server::model::map_item::ToMapItem;
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::tests::common::character_helper::add_items_in_inventory;
    use crate::tests::common::item_helper::create_inventory_item;
    use crate::tests::common::map_instance_helper::create_named_map_instance;
    use crate::tests::common::mocked_repository::FIRST_MOCKED_INVENTORY_ROW_ID;

    const DB_MAP: &str = "db_job_map";
    const SPOT_X: u16 = 50;
    const SPOT_Y: u16 = 50;
    const GROUND_ITEM_ID: u32 = 1000;
    const STEP_BUDGET: Duration = Duration::from_millis(50);
    const SETTLE_LIMIT: Duration = Duration::from_secs(2);

    struct Fixture {
        server: TestServer,
        map_events: Arc<TasksQueue<MapEvent>>,
        map_instance: Arc<crate::server::model::map_instance::MapInstance>,
    }

    fn slow_inventory(delay_millis: u64) -> MockedRepository {
        MockedRepository {
            inventory_delay_millis: delay_millis,
            ..Default::default()
        }
    }

    fn fixture(repository: MockedRepository) -> Fixture {
        let server = create_test_server(repository);
        let map_events = Arc::new(TasksQueue::new());
        let map_instance = Arc::new(create_named_map_instance(
            DB_MAP,
            server.test_context.client_notification_sender(),
            map_events.clone(),
        ));
        server
            .server
            .state_mut()
            .map_instances_mut()
            .insert(DB_MAP.to_string(), vec![map_instance.clone()]);
        Fixture {
            server,
            map_events,
            map_instance,
        }
    }

    fn player(char_id: u32) -> Character {
        let mut character = character_on_map(char_id, ACCOUNT_ID + char_id - CHAR_ID, DB_MAP);
        character.x = SPOT_X;
        character.y = SPOT_Y;
        character
    }

    impl Fixture {
        fn join(&self, character: Character) {
            self.server
                .server
                .state_mut()
                .insert_character(character)
                .unwrap_or_else(|_| panic!("character inserted"));
        }

        fn put_item_on_ground(&self, char_ids: &[u32]) {
            let item = DroppedItem {
                map_item_id: GROUND_ITEM_ID,
                item_id: GlobalConfigService::instance().get_item_id_from_name("Red_Potion") as i32,
                location: Position {
                    x: SPOT_X,
                    y: SPOT_Y,
                    dir: 0,
                },
                sub_location: Position { x: 3, y: 3, dir: 0 },
                owner_id: None,
                dropped_at: 0,
                amount: 2,
                is_identified: true,
            };
            for char_id in char_ids {
                self.server
                    .server
                    .state_mut()
                    .characters_mut()
                    .get_mut(char_id)
                    .unwrap()
                    .map_view
                    .insert(item.to_map_item());
            }
            self.map_instance.state_mut().insert_dropped_item(item);
            self.map_instance.publish_view();
        }

        fn queue(&self, event: GameEvent) {
            self.server.tasks_queue.add_to_first_index(event);
        }

        fn step(&self) -> Duration {
            let started = Instant::now();
            run_one_game_step(&self.server);
            started.elapsed()
        }

        fn settle(&self, done: impl FnMut(&Fixture) -> bool) {
            assert!(self.try_settle(done), "db job outcome was not applied in time");
        }

        fn try_settle(&self, mut done: impl FnMut(&Fixture) -> bool) -> bool {
            let deadline = Instant::now() + SETTLE_LIMIT;
            while !done(self) {
                if Instant::now() >= deadline {
                    return false;
                }
                self.step();
                thread::sleep(Duration::from_millis(5));
            }
            true
        }

        fn inventory_count(&self, char_id: u32) -> usize {
            self.on_character(char_id, |character| character.inventory.iter().flatten().count())
        }

        fn item_amount(&self, char_id: u32, index: usize) -> Option<i16> {
            self.on_character(char_id, |character| {
                character.get_item_from_inventory(index).map(|item| item.amount)
            })
        }

        fn on_character<R>(&self, char_id: u32, read: impl FnOnce(&Character) -> R) -> R {
            read(self.server.server.state().get_character(char_id).expect("character in game"))
        }

        fn is_locked(&self) -> bool {
            self.server.server.state().contains_locked_map_item(GROUND_ITEM_ID)
        }

        fn drain_map_events(&self) -> Vec<MapEvent> {
            std::iter::from_fn(|| self.map_events.pop())
                .flatten()
                .filter(|event| !matches!(event, MapEvent::UpdateMobsFov(_)))
                .collect()
        }

        fn add_calls(&self) -> usize {
            self.server.repository.inventory_add_calls.load(Ordering::SeqCst)
        }
    }

    fn new_item(name: &str, amount: i16) -> crate::repository::model::item_model::InventoryItemModel {
        let mut item = create_inventory_item(name, amount);
        item.id = 0;
        item.unique_id = 0;
        item
    }

    fn add_event(char_id: u32, name: &str, buy_cost: Option<i32>) -> GameEvent {
        GameEvent::CharacterAddItems(CharacterAddItems {
            char_id,
            should_perform_check: false,
            buy_cost,
            items: vec![new_item(name, 1)],
        })
    }

    fn drop_event(char_id: u32, index: usize, amount: i16) -> GameEvent {
        GameEvent::CharacterDropItem(CharacterRemoveItem {
            char_id,
            index,
            amount,
            price: 0,
        })
    }

    fn sell_event(char_id: u32, index: usize, amount: i16, price: i32) -> GameEvent {
        GameEvent::CharacterSellItems(CharacterRemoveItems {
            char_id,
            sell: true,
            items: vec![CharacterRemoveItem {
                char_id,
                index,
                amount,
                price,
            }],
            notify_client: true,
        })
    }

    fn pickup_event(char_id: u32) -> GameEvent {
        GameEvent::CharacterPickUpItem(CharacterPickUpItem {
            char_id,
            map_item_id: GROUND_ITEM_ID,
        })
    }

    #[test]
    fn add_items_does_not_block_game_step() {
        let fixture = fixture(slow_inventory(300));
        fixture.join(player(CHAR_ID));
        fixture.queue(add_event(CHAR_ID, "Knife", None));

        let elapsed = fixture.step();

        assert!(elapsed < STEP_BUDGET, "game step blocked for {elapsed:?}");
        assert_eq!(fixture.inventory_count(CHAR_ID), 0);
        fixture.settle(|fixture| fixture.inventory_count(CHAR_ID) == 1);
        let row_id = fixture.on_character(CHAR_ID, |character| character.inventory.iter().flatten().next().unwrap().id);
        assert_eq!(row_id, FIRST_MOCKED_INVENTORY_ROW_ID);
    }

    #[test]
    fn drop_item_does_not_block_game_step() {
        let fixture = fixture(slow_inventory(300));
        let mut character = player(CHAR_ID);
        let index = add_items_in_inventory(&mut character, "Jellopy", 10);
        fixture.join(character);
        fixture.queue(drop_event(CHAR_ID, index, 4));

        let elapsed = fixture.step();

        assert!(elapsed < STEP_BUDGET, "game step blocked for {elapsed:?}");
        assert_eq!(fixture.item_amount(CHAR_ID, index), Some(10));
        assert!(fixture.drain_map_events().is_empty());
        fixture.server.server.state_mut().characters_mut().get_mut(&CHAR_ID).unwrap().x = SPOT_X + 20;
        let mut map_events = vec![];
        fixture.settle(|fixture| {
            map_events.extend(fixture.drain_map_events());
            !map_events.is_empty()
        });
        assert_eq!(fixture.item_amount(CHAR_ID, index), Some(6));
        let dropped = map_events
            .iter()
            .find_map(|event| match event {
                MapEvent::CharDropItems(drop) => Some(drop),
                _ => None,
            })
            .expect("CharDropItems sent");
        assert_eq!((dropped.char_x, dropped.char_y), (SPOT_X, SPOT_Y));
        assert_eq!(dropped.owner_id, CHAR_ID);
    }

    #[test]
    fn ungated_event_runs_while_db_job_pending() {
        let fixture = fixture(slow_inventory(300));
        fixture.join(player(CHAR_ID));
        fixture.queue(add_event(CHAR_ID, "Knife", None));
        fixture.queue(GameEvent::CharacterSit(CHAR_ID));

        let elapsed = fixture.step();

        assert!(elapsed < STEP_BUDGET, "game step blocked for {elapsed:?}");
        assert!(fixture.on_character(CHAR_ID, |character| character.is_sitting()));
        assert_eq!(fixture.inventory_count(CHAR_ID), 0);
    }

    #[test]
    fn failed_pickup_unlocks_map_item() {
        let fixture = fixture(MockedRepository {
            fail_inventory_add: true,
            inventory_delay_millis: 200,
            ..Default::default()
        });
        fixture.join(player(CHAR_ID));
        fixture.put_item_on_ground(&[CHAR_ID]);
        fixture.queue(pickup_event(CHAR_ID));

        fixture.step();

        assert!(fixture.is_locked(), "ground item must be locked while the db job runs");
        fixture.settle(|fixture| !fixture.is_locked());
        assert_eq!(fixture.inventory_count(CHAR_ID), 0);
        assert!(
            !fixture
                .drain_map_events()
                .iter()
                .any(|event| matches!(event, MapEvent::RemoveDroppedItemFromMap(_)))
        );
        fixture.queue(pickup_event(CHAR_ID));
        fixture.step();
        fixture.settle(|fixture| fixture.add_calls() == 2 && !fixture.is_locked());
        assert_eq!(fixture.add_calls(), 2);
    }

    #[test]
    fn buy_then_sell_keeps_zeny_in_sync() {
        let fixture = fixture(MockedRepository {
            inventory_delay_millis: 150,
            stored_zeny: AtomicI32::new(1000),
            ..Default::default()
        });
        let mut character = player(CHAR_ID);
        character.status.zeny = 1000;
        let index = add_items_in_inventory(&mut character, "Jellopy", 10);
        fixture.join(character);
        fixture.queue(add_event(CHAR_ID, "Red_Potion", Some(100)));
        fixture.queue(sell_event(CHAR_ID, index, 10, 5));

        fixture.step();

        assert_eq!(fixture.on_character(CHAR_ID, |character| character.get_zeny()), 1000);
        fixture.settle(|fixture| fixture.item_amount(CHAR_ID, index).is_none());
        let stored = fixture.server.repository.stored_zeny.load(Ordering::SeqCst);
        assert_eq!(stored, 950);
        assert_eq!(fixture.on_character(CHAR_ID, |character| character.get_zeny()), stored as u32);
    }

    #[test]
    fn panicking_db_job_releases_gate() {
        let fixture = fixture(MockedRepository {
            panic_inventory_add: true,
            inventory_delay_millis: 100,
            ..Default::default()
        });
        let mut character = player(CHAR_ID);
        let index = add_items_in_inventory(&mut character, "Jellopy", 10);
        fixture.join(character);
        fixture.queue(add_event(CHAR_ID, "Knife", None));
        fixture.queue(drop_event(CHAR_ID, index, 3));

        fixture.step();

        let mut map_events = vec![];
        fixture.settle(|fixture| {
            map_events.extend(fixture.drain_map_events());
            map_events.iter().any(|event| matches!(event, MapEvent::CharDropItems(_)))
        });
        assert_eq!(fixture.server.server.game_thread_panics(), 0);
        assert_eq!(fixture.item_amount(CHAR_ID, index), Some(7));
        assert_eq!(fixture.inventory_count(CHAR_ID), 1);
        let deadline = Instant::now() + SETTLE_LIMIT;
        while fixture
            .server
            .test_context
            .get_sent_packet(vec![PacketZcItemPickupAck::PACKET_ID])
            .is_empty()
        {
            assert!(Instant::now() < deadline, "client never got the pickup failure");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn leave_waits_for_pending_db_job() {
        let fixture = fixture(slow_inventory(300));
        fixture.join(player(CHAR_ID));
        fixture.queue(add_event(CHAR_ID, "Knife", None));
        fixture.queue(GameEvent::CharacterLeaveGame((CHAR_ID, 0)));

        fixture.step();

        assert!(fixture.server.server.state().get_character(CHAR_ID).is_some());
        assert!(fixture.server.repository.saved_char_batches().is_empty());
        fixture.settle(|fixture| fixture.server.server.state().get_character(CHAR_ID).is_none());
        assert_eq!(fixture.server.repository.saved_char_batches(), vec![vec![CHAR_ID as i32]]);
    }

    #[test]
    fn drop_without_map_instance_is_ignored() {
        let fixture = fixture(MockedRepository::default());
        let mut character = player(CHAR_ID);
        character.set_current_map("no_such_map".to_string(), 0);
        let index = add_items_in_inventory(&mut character, "Jellopy", 10);
        fixture.join(character);
        fixture.queue(drop_event(CHAR_ID, index, 3));

        fixture.step();

        assert_eq!(fixture.server.server.game_thread_panics(), 0);
        assert_eq!(fixture.item_amount(CHAR_ID, index), Some(10));
        assert!(fixture.drain_map_events().is_empty());
    }

    #[test]
    fn two_pickups_same_tick_add_item_once() {
        let fixture = fixture(slow_inventory(200));
        fixture.join(player(CHAR_ID));
        fixture.join(player(OTHER_CHAR_ID));
        fixture.put_item_on_ground(&[CHAR_ID, OTHER_CHAR_ID]);
        fixture.queue(pickup_event(CHAR_ID));
        fixture.queue(pickup_event(OTHER_CHAR_ID));

        fixture.step();

        assert!(fixture.is_locked(), "ground item must be locked while the db job runs");
        assert_eq!(
            fixture.inventory_count(CHAR_ID),
            0,
            "item must not be granted before the db job is applied"
        );
        fixture.settle(|fixture| fixture.inventory_count(CHAR_ID) == 1);
        fixture.step();
        assert_eq!(fixture.add_calls(), 1);
        assert_eq!(fixture.inventory_count(OTHER_CHAR_ID), 0);
        assert!(fixture.is_locked());
    }

    #[test]
    fn sell_then_drop_same_item_runs_in_order() {
        let fixture = fixture(slow_inventory(200));
        let mut character = player(CHAR_ID);
        let index = add_items_in_inventory(&mut character, "Jellopy", 10);
        fixture.join(character);
        fixture.queue(sell_event(CHAR_ID, index, 10, 5));
        fixture.queue(drop_event(CHAR_ID, index, 10));

        fixture.step();

        assert_eq!(
            fixture.item_amount(CHAR_ID, index),
            Some(10),
            "sell must not be applied before its db job ends"
        );
        fixture.settle(|fixture| fixture.item_amount(CHAR_ID, index).is_none());
        assert_eq!(fixture.server.repository.stored_zeny.load(Ordering::SeqCst), 50);
        assert_eq!(fixture.on_character(CHAR_ID, |character| character.get_zeny()), 50);
        assert!(
            !fixture
                .drain_map_events()
                .iter()
                .any(|event| matches!(event, MapEvent::CharDropItems(_))),
            "the deferred drop must be rejected once the stack is sold"
        );
    }

    #[test]
    fn select_char_refused_while_character_in_game() {
        use packets::packets::PacketHcRefuseEnter;

        let server = server_with_stored_char();
        let mut existing = character_on_map(CHAR_ID, ACCOUNT_ID, "unmapped_test_map");
        existing.status.zeny = 777;
        existing.x = 33;
        server
            .server
            .state_mut()
            .insert_character(existing)
            .unwrap_or_else(|_| panic!("character inserted"));
        let char_connection = server.connection();
        server.add_session(char_connection_session(&char_connection));
        let _driver = JobDriver::start(&server.server);

        let outcome = join_within(server.dispatch(&char_connection, ch_select_char), HANDLER_TIME_LIMIT);

        assert_eq!(outcome, HandlerOutcome::Completed);
        let (zeny, x) = server.on_state(|state| {
            let character = state.get_character(CHAR_ID).unwrap();
            (character.get_zeny(), character.x)
        });
        assert_eq!((zeny, x), (777, 33));
        let refused = server
            .drain_responses()
            .iter()
            .any(|data| data.len() >= 2 && u16::from_le_bytes([data[0], data[1]]) == PacketHcRefuseEnter::PACKET_ID);
        assert!(refused, "HC_REFUSE_ENTER expected");
    }

    const SECOND_MAP: &str = "db_job_map_two";
    const LEAVE_SAVE_MILLIS: u64 = 300;

    struct GameThreadMark;

    impl GameThreadMark {
        fn on() -> Self {
            crate::repository::mark_game_thread(true);
            Self
        }
    }

    impl Drop for GameThreadMark {
        fn drop(&mut self) {
            crate::repository::mark_game_thread(false);
        }
    }

    fn stored_inventory(items: Vec<crate::repository::model::item_model::InventoryItemModel>) -> MockedRepository {
        MockedRepository {
            stored_inventory: items,
            ..Default::default()
        }
    }

    fn leave_event(char_id: u32) -> GameEvent {
        GameEvent::CharacterLeaveGame((char_id, 0))
    }

    fn change_map_event(char_id: u32, map_name: &str) -> GameEvent {
        GameEvent::CharacterChangeMap(crate::server::model::events::game_event::CharacterChangeMap {
            char_id,
            new_map_name: map_name.to_string(),
            new_instance_id: 0,
            new_position: Some(Position {
                x: SPOT_X,
                y: SPOT_Y,
                dir: 0,
            }),
        })
    }

    impl Fixture {
        fn add_map(&self, name: &str) {
            let instance = Arc::new(create_named_map_instance(
                name,
                self.server.test_context.client_notification_sender(),
                self.map_events.clone(),
            ));
            self.server
                .server
                .state_mut()
                .map_instances_mut()
                .insert(name.to_string(), vec![instance]);
        }

        fn gate_holds(&self, char_id: u32) -> bool {
            self.server.server.state().db_gate_holds(char_id)
        }

        fn has_character(&self, char_id: u32) -> bool {
            self.server.server.state().get_character(char_id).is_some()
        }

        fn on_leaving_character<R>(&self, char_id: u32, read: impl FnOnce(&Character) -> R) -> R {
            let state = self.server.server.state();
            read(
                state
                    .leaving_characters()
                    .find(|character| character.char_id == char_id)
                    .expect("character is leaving"),
            )
        }

        fn character_present(&self, char_id: u32) -> bool {
            self.server.server.state().character_present(char_id)
        }

        fn run(&self, event: GameEvent) {
            self.queue(event);
            self.step();
            self.settle(|fixture| !fixture.gate_holds(CHAR_ID));
            self.step();
        }

        fn inventory_lists(&self, char_id: u32) -> Vec<Vec<u8>> {
            let list_id = PacketZcEquipmentItemList::PACKET_ID.to_le_bytes();
            self.server
                .test_context
                .received_notification()
                .lock()
                .unwrap()
                .iter()
                .filter_map(|notification| match notification {
                    Notification::Char(char_notification)
                        if char_notification.char_id() == char_id && char_notification.serialized_packet().starts_with(&list_id) =>
                    {
                        Some(char_notification.serialized_packet().clone())
                    }
                    _ => None,
                })
                .collect()
        }

        fn inventory_index_of(&self, char_id: u32, name: &str) -> usize {
            let item_id = GlobalConfigService::instance().get_item_by_name(name).id;
            self.on_character(char_id, |character| {
                character
                    .inventory
                    .iter()
                    .position(|slot| slot.as_ref().is_some_and(|item| item.item_id == item_id))
                    .expect("item in inventory")
            })
        }
    }

    #[test]
    fn play_session_makes_no_db_call_on_game_thread() {
        crate::tests::common::before_all();
        let _mark = GameThreadMark::on();
        let fixture = fixture(MockedRepository {
            stored_zeny: AtomicI32::new(1000),
            stored_inventory: vec![new_item("Jellopy", 10)],
            ..Default::default()
        });
        fixture.add_map(SECOND_MAP);
        let mut character = player(CHAR_ID);
        character.status.zeny = 1000;
        fixture.join(character);

        fixture.queue(GameEvent::CharacterJoinGame(CHAR_ID));
        fixture.run(GameEvent::CharacterInitInventory(CHAR_ID));
        fixture.run(change_map_event(CHAR_ID, SECOND_MAP));
        fixture.run(change_map_event(CHAR_ID, DB_MAP));
        fixture.put_item_on_ground(&[CHAR_ID]);
        fixture.run(pickup_event(CHAR_ID));
        let index = fixture.inventory_index_of(CHAR_ID, "Jellopy");
        fixture.run(drop_event(CHAR_ID, index, 4));
        fixture.run(add_event(CHAR_ID, "Knife", Some(100)));
        fixture.run(sell_event(CHAR_ID, index, 5, 5));
        fixture.run(leave_event(CHAR_ID));

        assert!(!fixture.has_character(CHAR_ID));
        assert!(fixture.add_calls() >= 2, "pickup and buy must have reached the repository");
        let calls = fixture.server.repository.game_thread_calls();
        assert!(calls.is_empty(), "db calls on the game thread: {calls:?}");
    }

    #[test]
    fn leave_save_does_not_block_game_step() {
        let fixture = fixture(MockedRepository::with_slow_save(LEAVE_SAVE_MILLIS));
        fixture.join(player(CHAR_ID));
        fixture.queue(leave_event(CHAR_ID));

        let elapsed = fixture.step();

        assert!(elapsed < STEP_BUDGET, "game step blocked for {elapsed:?}");
        assert!(fixture.character_present(CHAR_ID));
        assert!(!fixture.on_leaving_character(CHAR_ID, |character| character.loaded_from_client_side));
        fixture.settle(|fixture| !fixture.character_present(CHAR_ID));
        assert_eq!(fixture.server.repository.saved_char_batches(), vec![vec![CHAR_ID as i32]]);
    }

    #[test]
    fn events_after_leave_are_dropped() {
        let fixture = fixture(MockedRepository::with_slow_save(LEAVE_SAVE_MILLIS));
        let mut character = player(CHAR_ID);
        let index = add_items_in_inventory(&mut character, "Jellopy", 10);
        fixture.join(character);
        fixture.queue(leave_event(CHAR_ID));
        fixture.step();
        assert!(fixture.character_present(CHAR_ID), "the character stays until the save is done");
        fixture.queue(drop_event(CHAR_ID, index, 4));
        fixture.step();

        fixture.settle(|fixture| !fixture.character_present(CHAR_ID));

        fixture.step();
        assert!(!fixture.gate_holds(CHAR_ID));
        assert!(fixture.server.server.state_mut().next_deferred(CHAR_ID).is_none());
        assert!(fixture.drain_map_events().is_empty(), "the dropped event must not run");
        assert_eq!(fixture.server.server.game_thread_panics(), 0);
    }

    #[test]
    fn failed_leave_save_still_removes_character() {
        let fixture = fixture(MockedRepository {
            fail_characters_update: true,
            ..Default::default()
        });
        fixture.join(player(CHAR_ID));
        fixture.queue(leave_event(CHAR_ID));

        fixture.step();
        assert!(fixture.character_present(CHAR_ID), "the character stays until the save is done");
        fixture.settle(|fixture| !fixture.character_present(CHAR_ID));

        assert!(!fixture.gate_holds(CHAR_ID));
        assert!(fixture.server.server.state_mut().next_deferred(CHAR_ID).is_none());
    }

    #[test]
    fn change_map_resends_inventory_from_memory() {
        crate::tests::common::before_all();
        use models::enums::EnumWithMaskValueU64;

        let mut knife = new_item("Knife", 1);
        knife.equip = models::enums::item::EquipmentLocation::HandRight.as_flag() as i32;
        let fixture = fixture(stored_inventory(vec![knife, new_item("Jellopy", 10)]));
        fixture.add_map(SECOND_MAP);
        fixture.join(player(CHAR_ID));
        fixture.run(GameEvent::CharacterInitInventory(CHAR_ID));
        fixture.settle(|fixture| !fixture.inventory_lists(CHAR_ID).is_empty());
        let loaded_from_db = fixture.inventory_lists(CHAR_ID).remove(0);
        assert_eq!(fixture.server.repository.character_inventory_fetch_calls(), 1);

        fixture.run(change_map_event(CHAR_ID, SECOND_MAP));
        fixture.settle(|fixture| fixture.inventory_lists(CHAR_ID).len() == 2);

        assert_eq!(fixture.server.repository.character_inventory_fetch_calls(), 1);
        assert_eq!(fixture.inventory_lists(CHAR_ID)[1], loaded_from_db);
        assert_eq!(
            fixture.on_character(CHAR_ID, |character| character.status.equipped_weapons().len()),
            1
        );
    }

    #[test]
    fn init_inventory_runs_as_db_job() {
        crate::tests::common::before_all();
        let fixture = fixture(MockedRepository {
            inventory_delay_millis: 300,
            stored_inventory: vec![new_item("Knife", 1)],
            ..Default::default()
        });
        fixture.join(player(CHAR_ID));
        fixture.queue(GameEvent::CharacterInitInventory(CHAR_ID));

        let elapsed = fixture.step();

        assert!(elapsed < STEP_BUDGET, "game step blocked for {elapsed:?}");
        assert_eq!(fixture.inventory_count(CHAR_ID), 0);
        fixture.settle(|fixture| fixture.inventory_count(CHAR_ID) == 1 && !fixture.inventory_lists(CHAR_ID).is_empty());

        let failing = self::fixture(MockedRepository {
            fail_inventory_fetch: true,
            ..Default::default()
        });
        let mut character = player(CHAR_ID);
        add_items_in_inventory(&mut character, "Jellopy", 3);
        failing.join(character);
        failing.queue(GameEvent::CharacterInitInventory(CHAR_ID));
        failing.step();
        failing.settle(|fixture| !fixture.inventory_lists(CHAR_ID).is_empty());
        assert_eq!(failing.inventory_count(CHAR_ID), 1);
    }

    #[test]
    fn temporary_bonuses_load_as_db_job() {
        use models::enums::bonus::BonusType;
        use models::status_bonus::{TemporaryStatusBonus, TemporaryStatusBonuses};

        let fixture = fixture(MockedRepository {
            inventory_delay_millis: 300,
            stored_temporary_bonuses: TemporaryStatusBonuses::new(vec![TemporaryStatusBonus::with_passive_skill(
                BonusType::Agi(10),
                0,
                29,
            )]),
            ..Default::default()
        });
        fixture.join(player(CHAR_ID));
        fixture.queue(GameEvent::CharacterJoinGame(CHAR_ID));

        let elapsed = fixture.step();

        assert!(elapsed < STEP_BUDGET, "game step blocked for {elapsed:?}");
        let bonus_count = |fixture: &Fixture| fixture.on_character(CHAR_ID, |character| character.status.temporary_bonuses.iter().count());
        assert_eq!(bonus_count(&fixture), 0);
        fixture.settle(|fixture| bonus_count(fixture) == 1);
    }

    #[test]
    fn relog_waits_for_leave_save() {
        use packets::packets::PacketHcRefuseEnter;

        let fixture = fixture(MockedRepository {
            stored_char_id: CHAR_ID as i32,
            stored_char_last_map: "unmapped_test_map".to_string(),
            slow_save_millis: LEAVE_SAVE_MILLIS,
            ..Default::default()
        });
        fixture.join(player(CHAR_ID));
        let char_connection = fixture.server.connection();
        fixture.server.add_session(char_connection_session(&char_connection));
        let refused = |fixture: &Fixture| {
            fixture
                .server
                .drain_responses()
                .iter()
                .any(|data| data.len() >= 2 && u16::from_le_bytes([data[0], data[1]]) == PacketHcRefuseEnter::PACKET_ID)
        };
        fixture.queue(leave_event(CHAR_ID));
        fixture.step();

        let during_save = join_within(fixture.server.dispatch(&char_connection, ch_select_char), HANDLER_TIME_LIMIT);

        assert_eq!(during_save, HandlerOutcome::Completed);
        assert!(refused(&fixture), "HC_REFUSE_ENTER expected while the leave save is running");
        assert!(fixture.character_present(CHAR_ID));
        fixture.settle(|fixture| !fixture.character_present(CHAR_ID));
        let after_save = join_within(fixture.server.dispatch(&char_connection, ch_select_char), HANDLER_TIME_LIMIT);
        assert_eq!(after_save, HandlerOutcome::Completed);
        assert!(!refused(&fixture), "select must succeed once the save is done");
        assert!(fixture.has_character(CHAR_ID));
        assert_eq!(fixture.server.repository.saves_completed_at_char_fetch().last(), Some(&1));
    }

    #[test]
    fn change_map_during_leave_save_does_not_reinsert() {
        let fixture = fixture(MockedRepository::with_slow_save(LEAVE_SAVE_MILLIS));
        fixture.join(player(CHAR_ID));
        fixture.queue(leave_event(CHAR_ID));
        fixture.step();
        fixture.drain_map_events();

        fixture.queue(change_map_event(CHAR_ID, DB_MAP));
        fixture.step();

        let map_events = fixture.drain_map_events();
        assert!(
            !map_events.iter().any(|event| matches!(event, MapEvent::InsertCharToMap(_))),
            "leaving character was inserted into a map: {map_events:?}"
        );
        assert!(!fixture.has_character(CHAR_ID));
        assert!(fixture.character_present(CHAR_ID));
        fixture.settle(|fixture| !fixture.character_present(CHAR_ID));
    }

    #[test]
    fn events_during_leave_save_do_not_touch_character() {
        let fixture = fixture(MockedRepository::with_slow_save(LEAVE_SAVE_MILLIS));
        fixture.join(player(CHAR_ID));
        let exp_before = fixture.on_character(CHAR_ID, |character| character.status.base_exp);
        fixture.queue(leave_event(CHAR_ID));
        fixture.step();
        let persistence_events = fixture.server.test_context.received_persistence_events();
        let events_before = persistence_events.lock().unwrap().len();

        fixture.queue(GameEvent::CharacterKillMonster(CharacterKillMonster {
            char_id: CHAR_ID,
            mob_id: 1002,
            mob_x: SPOT_X,
            mob_y: SPOT_Y,
            map_instance_key: fixture.map_instance.key().clone(),
            mob_base_exp: 100,
            mob_job_exp: 100,
        }));
        fixture.queue(GameEvent::CharacterHotkeyAdd(
            CHAR_ID,
            crate::server::model::hotkey::Hotkey {
                index: 1,
                is_skill: 0,
                itemskill_id: 501,
                skill_lvl: 0,
            },
        ));
        fixture.step();

        assert_eq!(
            persistence_events.lock().unwrap().len(),
            events_before,
            "events after the snapshot reached persistence"
        );
        let (parked_exp, parked_hotkeys) = {
            let state = fixture.server.server.state();
            let parked = state.leaving_characters().next().expect("leaving character is parked");
            (parked.status.base_exp, parked.hotkeys.len())
        };
        assert_eq!((parked_exp, parked_hotkeys), (exp_before, 0));
        fixture.settle(|fixture| !fixture.character_present(CHAR_ID));
        assert_eq!(fixture.server.repository.saved_char_batches(), vec![vec![CHAR_ID as i32]]);
    }

    #[test]
    fn deferred_replay_is_bounded() {
        crate::tests::common::before_all();
        let fixture = fixture(MockedRepository {
            inventory_delay_millis: 300,
            ..Default::default()
        });
        crate::server::script::PlayerScriptHandler::init(GlobalConfigService::instance(), fixture.server.server.clone());
        fixture
            .server
            .add_session(Session::create_empty(ACCOUNT_ID, 0, 0, 0).recreate_with_character(CHAR_ID));
        let mut character = player(CHAR_ID);
        let index = add_items_in_inventory(&mut character, "Red_Potion", 1000);
        fixture.join(character);
        fixture.queue(drop_event(CHAR_ID, index, 1));
        for _ in 0..750 {
            fixture.queue(GameEvent::CharacterUseItem(
                crate::server::model::events::game_event::CharacterUseItem {
                    char_id: CHAR_ID,
                    target_char_id: CHAR_ID,
                    index,
                },
            ));
        }

        fixture.step();
        fixture.settle(|fixture| !fixture.gate_holds(CHAR_ID));
        fixture.step();

        assert_eq!(fixture.item_amount(CHAR_ID, index), Some(967));
        assert_eq!(fixture.server.server.game_thread_panics(), 0);
    }

    fn skill_caster(char_id: u32, skill: SkillEnum, zeny: u32) -> Character {
        let mut character = player(char_id);
        character.status.hp = 100;
        character.status.sp = 1000;
        character.status.zeny = zeny;
        character
            .status
            .known_skills
            .push(models::status::KnownSkill { value: skill, level: 1 });
        character
    }

    fn use_skill_event(char_id: u32, skill: SkillEnum) -> GameEvent {
        GameEvent::CharacterUseSkill(crate::server::model::events::game_event::CharacterUseSkill {
            char_id,
            target_id: char_id,
            skill_id: skill.id(),
            skill_level: 1,
            requested_at: 0,
        })
    }

    impl Fixture {
        fn remove_calls(&self) -> usize {
            self.server.repository.inventory_remove_calls.load(Ordering::SeqCst)
        }

        fn has_skill_bonus(&self, char_id: u32) -> bool {
            self.on_character(char_id, |character| !character.status.temporary_bonuses.is_empty())
        }

        fn zeny_of(&self, char_id: u32) -> u32 {
            self.on_character(char_id, |character| character.get_zeny())
        }

        fn skill_failures(&self, char_id: u32) -> Vec<u8> {
            thread::sleep(Duration::from_millis(60));
            let notifications = self.server.test_context.received_notification();
            let guard = notifications.lock().unwrap();
            guard
                .iter()
                .filter(|notification| matches!(notification, Notification::Char(n) if n.char_id() == char_id))
                .flat_map(crate::tests::action_harness::split_packets)
                .filter_map(|packet| {
                    packet
                        .as_any()
                        .downcast_ref::<packets::packets::PacketZcAckToUseSkill>()
                        .map(|failure| failure.cause)
                })
                .collect()
        }

        fn zeny_packets(&self, char_id: u32) -> usize {
            thread::sleep(Duration::from_millis(60));
            let notifications = self.server.test_context.received_notification();
            let guard = notifications.lock().unwrap();
            guard
                .iter()
                .filter(|notification| matches!(notification, Notification::Char(n) if n.char_id() == char_id))
                .flat_map(crate::tests::action_harness::split_packets)
                .filter(|packet| packet.as_any().downcast_ref::<packets::packets::PacketZcLongParChange>().is_some())
                .count()
        }
    }

    #[test]
    fn edp_takes_one_poison_bottle() {
        let fixture = fixture(slow_inventory(50));
        let mut character = skill_caster(CHAR_ID, SkillEnum::AscEdp, 0);
        let index = add_items_in_inventory(&mut character, "Poison_Bottle", 2);
        fixture.join(character);
        fixture.queue(use_skill_event(CHAR_ID, SkillEnum::AscEdp));

        fixture.step();
        fixture.try_settle(|fixture| fixture.remove_calls() == 1 && !fixture.gate_holds(CHAR_ID));
        assert_eq!(fixture.remove_calls(), 1);
        fixture.step();

        assert_eq!(fixture.item_amount(CHAR_ID, index), Some(1));
        assert!(fixture.has_skill_bonus(CHAR_ID));
    }

    #[test]
    fn overthrust_max_takes_zeny_in_db_and_memory() {
        let fixture = fixture(MockedRepository {
            inventory_delay_millis: 50,
            stored_zeny: AtomicI32::new(5000),
            ..Default::default()
        });
        fixture.join(skill_caster(CHAR_ID, SkillEnum::WsOverthrustmax, 5000));
        fixture.queue(use_skill_event(CHAR_ID, SkillEnum::WsOverthrustmax));

        fixture.step();
        fixture.try_settle(|fixture| fixture.remove_calls() == 1 && !fixture.gate_holds(CHAR_ID));
        assert_eq!(fixture.remove_calls(), 1);
        fixture.step();

        let stored = fixture.server.repository.stored_zeny.load(Ordering::SeqCst);
        assert_eq!(stored, 2000);
        assert_eq!(fixture.zeny_of(CHAR_ID), stored as u32);
        assert!(fixture.has_skill_bonus(CHAR_ID));
    }

    #[test]
    fn drop_in_flight_then_edp_does_not_dupe() {
        let fixture = fixture(slow_inventory(200));
        let mut character = skill_caster(CHAR_ID, SkillEnum::AscEdp, 0);
        let index = add_items_in_inventory(&mut character, "Poison_Bottle", 1);
        fixture.join(character);
        fixture.queue(drop_event(CHAR_ID, index, 1));
        fixture.queue(use_skill_event(CHAR_ID, SkillEnum::AscEdp));

        fixture.step();
        let mut map_events = vec![];
        fixture.settle(|fixture| {
            map_events.extend(fixture.drain_map_events());
            !map_events.is_empty() && !fixture.gate_holds(CHAR_ID)
        });
        fixture.step();
        fixture.step();
        map_events.extend(fixture.drain_map_events());

        let drops = map_events
            .iter()
            .filter(|event| matches!(event, MapEvent::CharDropItems(_)))
            .count();
        assert_eq!(drops, 1);
        assert_eq!(fixture.item_amount(CHAR_ID, index), None);
        assert!(!fixture.has_skill_bonus(CHAR_ID));
        assert_eq!(
            fixture.skill_failures(CHAR_ID),
            vec![models::enums::EnumWithNumberValue::value(&models::enums::skill::UseSkillFailure::NeedItem) as u8]
        );
        assert_eq!(fixture.remove_calls(), 1);
    }

    #[test]
    fn edp_then_drop_same_tick_does_not_dupe() {
        let fixture = fixture(slow_inventory(100));
        let mut character = skill_caster(CHAR_ID, SkillEnum::AscEdp, 0);
        let index = add_items_in_inventory(&mut character, "Poison_Bottle", 1);
        fixture.join(character);
        fixture.queue(use_skill_event(CHAR_ID, SkillEnum::AscEdp));
        fixture.queue(drop_event(CHAR_ID, index, 1));

        fixture.step();
        let mut map_events = vec![];
        fixture.settle(|fixture| {
            map_events.extend(fixture.drain_map_events());
            fixture.remove_calls() >= 1 && !fixture.gate_holds(CHAR_ID)
        });
        fixture.step();
        fixture.step();
        map_events.extend(fixture.drain_map_events());

        assert_eq!(fixture.item_amount(CHAR_ID, index), None);
        assert!(map_events.iter().all(|event| !matches!(event, MapEvent::CharDropItems(_))));
        assert_eq!(fixture.remove_calls(), 1);
        assert!(fixture.has_skill_bonus(CHAR_ID));
    }

    #[test]
    fn skill_cost_refused_by_db_changes_nothing() {
        let fixture = fixture(MockedRepository {
            inventory_delay_millis: 50,
            stored_zeny: AtomicI32::new(1000),
            ..Default::default()
        });
        fixture.join(skill_caster(CHAR_ID, SkillEnum::WsOverthrustmax, 5000));
        fixture.queue(use_skill_event(CHAR_ID, SkillEnum::WsOverthrustmax));

        fixture.step();
        fixture.try_settle(|fixture| fixture.remove_calls() == 1 && !fixture.gate_holds(CHAR_ID));
        assert_eq!(fixture.remove_calls(), 1);
        fixture.step();

        assert_eq!(fixture.zeny_of(CHAR_ID), 5000);
        assert_eq!(fixture.zeny_packets(CHAR_ID), 0);
        assert_eq!(fixture.server.repository.stored_zeny.load(Ordering::SeqCst), 1000);
    }
}
