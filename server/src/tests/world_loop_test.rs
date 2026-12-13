use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use async_trait::async_trait;
use models::status::{Status, StatusSnapshot};
use models::status_bonus::TemporaryStatusBonuses;
use movement::position::Position;
use movement::{Movable, Movement};
use packets::packets::PacketZcNotifyPlayerMove;
use packets::packets_parser::parse;
use sqlx::Error;
use tokio::runtime::Runtime;

use crate::repository::{
    CharacterRepository, HotKeyRepository, InventoryRepository, ItemRepository, LoginRepository, MentorshipRepository, MobRepository,
    Repository, ScriptVariableRepository,
};
use crate::server::Server;
use crate::server::game_loop::{WorldClock, group_snapshots_by_map_instance};
use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::{CharacterMovement, GameEvent, LoopBarrier};
use crate::server::model::events::persistence_event::PersistenceEvent;
use crate::server::model::hotkey::Hotkey;
use crate::server::model::map_item::{MapItemSnapshot, ToMapItemSnapshot};
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::persistence::run_persistence_loop;
use crate::server::script::skill::ScriptSkillService;
use crate::server::service::battle_service::{BattleResultMode, BattleService};
use crate::server::service::character::character_service::CharacterService;
use crate::server::service::character::inventory_service::InventoryService;
use crate::server::service::character::skill_tree_service::SkillTreeService;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::item_service::ItemService;
use crate::server::service::script_service::ScriptService;
use crate::server::service::server_service::ServerService;
use crate::server::service::skill_service::SkillService;
use crate::server::service::status_service::StatusService;
use crate::server::state::character::Character;
use crate::tests::common;
use crate::tests::common::character_helper::create_character;
use crate::tests::common::{ServerBuilder, acking_persistence_sender, test_script_vm};

const CHAR_ID: u32 = 150000;

/// `MockedRepository` panics on the saves done when a character leaves or the
/// server shuts down.
#[derive(Default)]
pub(crate) struct SavingRepository {
    calls: AtomicUsize,
    pub(crate) characters_update_delay_ms: AtomicU64,
    pub(crate) saved_in_completion_order: Mutex<Vec<i32>>,
}

impl Repository for SavingRepository {}
impl MentorshipRepository for SavingRepository {}
impl InventoryRepository for SavingRepository {}
impl ItemRepository for SavingRepository {}
impl LoginRepository for SavingRepository {}
impl MobRepository for SavingRepository {}
impl ScriptVariableRepository for SavingRepository {}

#[async_trait]
impl CharacterRepository for SavingRepository {
    async fn characters_update(
        &self,
        _character_statuses: Vec<&Status>,
        _statuses: Vec<StatusSnapshot>,
        char_ids: Vec<i32>,
        _x: Vec<i16>,
        _y: Vec<i16>,
        _maps: Vec<String>,
    ) -> Result<(), Error> {
        thread::sleep(Duration::from_millis(self.characters_update_delay_ms.load(Ordering::SeqCst)));
        self.saved_in_completion_order.lock().unwrap().extend(char_ids);
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    async fn character_save_temporary_bonus(
        &self,
        _char_id: u32,
        _account_id: u32,
        _temporary_bonuses: &TemporaryStatusBonuses,
    ) -> Result<(), Error> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[async_trait]
impl HotKeyRepository for SavingRepository {
    async fn save_hotkeys(&self, _char_id: u32, _hotkeys: &Vec<Hotkey>) -> Result<(), Error> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

/// A server shareable between threads, whose character saves succeed.
pub(crate) struct SavingServer {
    pub(crate) server: Arc<Server>,
    pub(crate) repository: Arc<SavingRepository>,
    pub(crate) tasks_queue: Arc<TasksQueue<GameEvent>>,
    pub(crate) notification_sender: SyncSender<Notification>,
    pub(crate) persistence_sender: SyncSender<PersistenceEvent>,
    _notifications: Receiver<Notification>,
    _persistence_events: Receiver<PersistenceEvent>,
}

pub(crate) fn saving_server() -> SavingServer {
    saving_server_with(acking_persistence_sender())
}

pub(crate) fn saving_server_observing_persistence() -> (SavingServer, Receiver<PersistenceEvent>) {
    let (sender, receiver) = sync_channel(1024);
    (saving_server_with(sender), receiver)
}

pub(crate) fn saving_server_with(server_persistence_sender: SyncSender<PersistenceEvent>) -> SavingServer {
    common::before_all();
    let (notification_sender, notifications) = sync_channel::<Notification>(1024);
    let (persistence_sender, persistence_events) = sync_channel::<PersistenceEvent>(1024);
    let tasks_queue = Arc::new(TasksQueue::new());
    let repository = Arc::new(SavingRepository::default());
    let configuration = GlobalConfigService::instance();
    StatusService::init(configuration, test_script_vm());
    let battle_service = || {
        BattleService::new(
            notification_sender.clone(),
            StatusService::instance(),
            configuration,
            BattleResultMode::Normal,
        )
    };
    let skill_tree_service = || SkillTreeService::new(notification_sender.clone(), configuration);
    let server_service = ServerService::new(
        notification_sender.clone(),
        configuration,
        tasks_queue.clone(),
        Arc::new(TasksQueue::new()),
        test_script_vm(),
        InventoryService::new(
            notification_sender.clone(),
            persistence_sender.clone(),
            repository.clone(),
            configuration,
            tasks_queue.clone(),
        ),
        battle_service(),
        SkillService::new(
            notification_sender.clone(),
            persistence_sender.clone(),
            battle_service(),
            StatusService::instance(),
            configuration,
        ),
        StatusService::instance(),
        ScriptService::new(
            notification_sender.clone(),
            configuration,
            repository.clone(),
            tasks_queue.clone(),
            test_script_vm(),
        ),
        CharacterService::new(
            notification_sender.clone(),
            persistence_sender.clone(),
            repository.clone(),
            configuration,
            skill_tree_service(),
            StatusService::instance(),
            tasks_queue.clone(),
        ),
        skill_tree_service(),
        ItemService::new(
            notification_sender.clone(),
            persistence_sender.clone(),
            repository.clone(),
            test_script_vm(),
            configuration,
        ),
        ScriptSkillService::new(
            notification_sender.clone(),
            persistence_sender.clone(),
            repository.clone(),
            configuration,
        ),
    );
    let mut server = ServerBuilder::new(configuration.config(), server_service, Arc::new(Runtime::new().unwrap()))
        .tasks_queue(tasks_queue.clone())
        .persistence_event_sender(server_persistence_sender)
        .build();
    server.repository = repository.clone();
    SavingServer {
        server: Arc::new(server),
        repository,
        tasks_queue,
        notification_sender,
        persistence_sender,
        _notifications: notifications,
        _persistence_events: persistence_events,
    }
}

/// Not loaded from client side, so a game tick leaves it alone.
pub(crate) fn insert_idle_character(server: &Server, x: u16) {
    let mut character = create_character();
    character.loaded_from_client_side = false;
    character.x = x;
    server.state_mut().insert_character(character);
}

fn movement_senders() -> (
    SyncSender<Notification>,
    Receiver<Notification>,
    SyncSender<PersistenceEvent>,
    Receiver<PersistenceEvent>,
) {
    let (notification_sender, notifications) = sync_channel(16);
    let (persistence_sender, persistence_events) = sync_channel(16);
    (notification_sender, notifications, persistence_sender, persistence_events)
}

fn character_move(char_id: u32) -> GameEvent {
    GameEvent::CharacterMove(CharacterMovement {
        char_id,
        start_at: 0,
        destination: Position { x: 158, y: 179, dir: 0 },
        current_position: Position { x: 156, y: 179, dir: 0 },
        path: vec![Movement::new(158, 179, 0), Movement::new(157, 179, 0)],
        cancel_attack: false,
    })
}

fn panic_message(result: thread::Result<()>) -> String {
    let payload = result.expect_err("the other thread did not panic");
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|message| message.to_string()))
        .expect("panic payload should be a message")
}

#[test]
fn world_clock_runs_game_tick_every_40ms() {
    let mut clock = WorldClock::default();
    let due: Vec<bool> = [0, 20, 40, 60, 80].into_iter().map(|tick| clock.game_tick_due(tick)).collect();
    assert_eq!(due, vec![true, false, true, false, true]);

    let mut late_clock = WorldClock::default();
    assert!(late_clock.game_tick_due(0));
    assert!(late_clock.game_tick_due(100));
    assert!(!late_clock.game_tick_due(120), "a late tick must not be caught up");
    assert!(late_clock.game_tick_due(140));
}

#[test]
fn world_loop_iteration_runs_movement_and_game_step() {
    // Given
    let context = saving_server();
    insert_idle_character(&context.server, 156);
    context.server.add_to_next_movement_tick(character_move(CHAR_ID));
    let (barrier, passed) = LoopBarrier::new();
    context.server.add_to_next_tick(GameEvent::LoopBarrier(barrier));
    let (notification_sender, _notifications, persistence_sender, _persistence_events) = movement_senders();
    // When
    Server::world_loop_iteration(
        &context.server,
        0,
        &mut WorldClock::default(),
        &notification_sender,
        &persistence_sender,
    );
    // Then
    assert!(context.server.state().get_character(CHAR_ID).unwrap().is_moving());
    assert_eq!(passed.try_recv(), Ok(()));
}

#[test]
fn movement_iteration_starts_character_move() {
    // Given
    let context = saving_server();
    insert_idle_character(&context.server, 156);
    context.server.add_to_next_movement_tick(character_move(CHAR_ID));
    let (notification_sender, notifications, persistence_sender, _persistence_events) = movement_senders();
    // When
    Server::character_movement_iteration(&context.server, 0, &notification_sender, &persistence_sender);
    // Then
    assert!(context.server.state().get_character(CHAR_ID).unwrap().is_moving());
    let packetver = context.server.packetver();
    let own_move_sent = notifications.try_iter().any(|notification| match notification {
        Notification::Char(notification) => {
            notification.char_id() == CHAR_ID
                && parse(notification.serialized_packet(), packetver)
                    .as_any()
                    .downcast_ref::<PacketZcNotifyPlayerMove>()
                    .is_some()
        }
        Notification::Area(_) => false,
    });
    assert!(own_move_sent, "PacketZcNotifyPlayerMove should be sent to the mover");
}

#[test]
fn movement_iteration_skips_character_that_left() {
    // Given a move queued by a character that left before it was handled
    let context = saving_server();
    insert_idle_character(&context.server, 156);
    context.server.add_to_next_movement_tick(character_move(CHAR_ID + 1));
    context.server.add_to_next_movement_tick(character_move(CHAR_ID));
    let (notification_sender, _notifications, persistence_sender, _persistence_events) = movement_senders();
    // When
    Server::character_movement_iteration(&context.server, 0, &notification_sender, &persistence_sender);
    // Then
    assert!(context.server.state().get_character(CHAR_ID).unwrap().is_moving());
}

const WALK_START_X: u16 = 156;
const WALK_STEP_MS: u128 = 150;

fn walk_to(char_id: u32, destination_x: u16, cancel_attack: bool) -> GameEvent {
    let path = (WALK_START_X + 1..=destination_x).rev().map(|x| Movement::new(x, 179, 0)).collect();
    GameEvent::CharacterMove(CharacterMovement {
        char_id,
        start_at: 0,
        destination: Position {
            x: destination_x,
            y: 179,
            dir: 0,
        },
        current_position: Position {
            x: WALK_START_X,
            y: 179,
            dir: 0,
        },
        path,
        cancel_attack,
    })
}

fn count_player_moves(context: &SavingServer, notifications: &Receiver<Notification>) -> usize {
    let packetver = context.server.packetver();
    notifications
        .try_iter()
        .filter(|notification| match notification {
            Notification::Char(notification) => parse(notification.serialized_packet(), packetver)
                .as_any()
                .downcast_ref::<PacketZcNotifyPlayerMove>()
                .is_some(),
            Notification::Area(_) => false,
        })
        .count()
}

fn moving_character_toward(
    destination_x: u16,
) -> (
    SavingServer,
    SyncSender<Notification>,
    Receiver<Notification>,
    SyncSender<PersistenceEvent>,
) {
    let context = saving_server();
    insert_idle_character(&context.server, WALK_START_X);
    let (notification_sender, notifications, persistence_sender, _persistence_events) = movement_senders();
    context.server.add_to_next_movement_tick(walk_to(CHAR_ID, destination_x, false));
    Server::character_movement_iteration(&context.server, 0, &notification_sender, &persistence_sender);
    assert_eq!(count_player_moves(&context, &notifications), 1);
    (context, notification_sender, notifications, persistence_sender)
}

#[test]
fn movement_iteration_drops_duplicate_destination_move() {
    // Given
    let (context, notification_sender, notifications, persistence_sender) = moving_character_toward(160);
    // When
    context.server.add_to_next_movement_tick(walk_to(CHAR_ID, 160, false));
    Server::character_movement_iteration(&context.server, WALK_STEP_MS, &notification_sender, &persistence_sender);
    // Then
    assert_eq!(count_player_moves(&context, &notifications), 0);
    let state = context.server.state();
    let character = state.get_character(CHAR_ID).unwrap();
    assert_eq!(character.x, 157);
    let remaining: Vec<(u16, u128)> = character
        .movements()
        .iter()
        .rev()
        .map(|movement| (movement.position().x, movement.move_at()))
        .collect();
    assert_eq!(remaining, vec![(158, 2 * WALK_STEP_MS), (159, 0), (160, 0)]);
}

#[test]
fn duplicate_moves_do_not_stall_walk() {
    // Given
    let context = saving_server();
    insert_idle_character(&context.server, WALK_START_X);
    let (notification_sender, _notifications, persistence_sender, _persistence_events) = movement_senders();
    let destination_x = WALK_START_X + 6;
    context.server.add_to_next_movement_tick(walk_to(CHAR_ID, destination_x, false));
    // When
    let single_walk_and_one_step = 7 * WALK_STEP_MS;
    let mut tick = 0;
    while tick <= single_walk_and_one_step {
        if (40..=200).contains(&tick) {
            context.server.add_to_next_movement_tick(walk_to(CHAR_ID, destination_x, false));
        }
        Server::character_movement_iteration(&context.server, tick, &notification_sender, &persistence_sender);
        tick += 40;
    }
    // Then
    let state = context.server.state();
    let character = state.get_character(CHAR_ID).unwrap();
    assert_eq!(character.x, destination_x);
    assert!(!character.is_moving());
}

#[test]
fn movement_iteration_applies_new_destination_move() {
    // Given
    let (context, notification_sender, notifications, persistence_sender) = moving_character_toward(160);
    // When
    context.server.add_to_next_movement_tick(walk_to(CHAR_ID, 158, false));
    Server::character_movement_iteration(&context.server, WALK_STEP_MS, &notification_sender, &persistence_sender);
    // Then
    assert_eq!(count_player_moves(&context, &notifications), 1);
    let state = context.server.state();
    let character = state.get_character(CHAR_ID).unwrap();
    let remaining: Vec<u16> = character.movements().iter().rev().map(|movement| movement.position().x).collect();
    assert_eq!(remaining, vec![157, 158]);
}

#[test]
fn duplicate_destination_move_still_cancels_attack() {
    // Given
    let (context, notification_sender, notifications, persistence_sender) = moving_character_toward(160);
    context
        .server
        .state_mut()
        .characters_mut()
        .get_mut(&CHAR_ID)
        .unwrap()
        .set_attack(1, true, 0);
    // When
    context.server.add_to_next_movement_tick(walk_to(CHAR_ID, 160, true));
    Server::character_movement_iteration(&context.server, WALK_STEP_MS, &notification_sender, &persistence_sender);
    // Then
    assert_eq!(count_player_moves(&context, &notifications), 0);
    let state = context.server.state();
    let character = state.get_character(CHAR_ID).unwrap();
    assert!(character.attack.is_none());
    assert_eq!(character.x, 157);
    assert_eq!(character.movements().len(), 3);
}

#[test]
fn state_mut_allowed_for_owner_or_unclaimed() {
    let context = saving_server();
    let server = context.server.clone();
    thread::spawn(move || insert_idle_character(&server, 1))
        .join()
        .expect("unclaimed state");

    context.server.claim_state_owner();
    insert_idle_character(&context.server, 2);
    context.server.claim_state_owner();

    assert_eq!(context.server.state().get_character(CHAR_ID).map(|c| c.x), Some(2));
}

#[test]
fn claim_state_owner_twice_from_other_thread_panics() {
    let context = saving_server();
    context.server.claim_state_owner();

    let server = context.server.clone();
    let result = thread::spawn(move || server.claim_state_owner()).join();

    let message = panic_message(result);
    assert!(message.contains("ServerState owner already claimed"), "{message}");
}

#[test]
fn shutdown_flushes_queue_before_sync_save() {
    // Given two disconnect saves still queued and a character still in state
    let (persistence_sender, persistence_events) = sync_channel(1024);
    let context = saving_server_with(persistence_sender);
    context.repository.characters_update_delay_ms.store(100, Ordering::SeqCst);
    let repository = context.repository.clone();
    thread::spawn(move || {
        let runtime = Runtime::new().unwrap();
        run_persistence_loop(&runtime, &persistence_events, repository.as_ref());
    });
    for char_id in [1, 2, 3] {
        insert_loaded_character(&context.server, char_id);
    }
    context.server.disconnect_character(1);
    context.server.disconnect_character(3);
    // When
    context.server.runtime().block_on(context.server.shutdown());
    // Then the queued saves are written before the synchronous one
    assert_eq!(*context.repository.saved_in_completion_order.lock().unwrap(), vec![1, 3, 2]);
}

#[test]
fn shutdown_off_owner_thread_does_not_panic() {
    // Given
    let context = saving_server();
    insert_idle_character(&context.server, 1);
    context.server.claim_state_owner();
    // When
    let server = context.server.clone();
    let result = thread::spawn(move || server.runtime().block_on(server.shutdown())).join();
    // Then
    assert!(result.is_ok());
    assert!(!context.server.is_alive());
}

// The check is a `debug_assert!`, release test runs have nothing to observe.
#[cfg(debug_assertions)]
#[test]
fn state_mut_off_owner_thread_panics() {
    let context = saving_server();
    context.server.claim_state_owner();

    let server = context.server.clone();
    let result = thread::spawn(move || {
        server.state_mut();
    })
    .join();

    let message = panic_message(result);
    assert!(message.contains("ServerState mutated off its owner thread"), "{message}");
}

const MISSING_CHAR_ID: u32 = 999;

fn run_game_tick(server: &Server) {
    Server::game_loop_iteration(server, 0);
}

fn saved_char_ids(persistence_events: &Receiver<PersistenceEvent>) -> Vec<Vec<u32>> {
    persistence_events
        .try_iter()
        .map(|event| match event {
            PersistenceEvent::SaveCharacters(snapshots) => snapshots.into_iter().map(|snapshot| snapshot.char_id).collect(),
            other => panic!("unexpected persistence event {other:?}"),
        })
        .collect()
}

fn insert_loaded_character(server: &Server, char_id: u32) {
    let mut character = create_character();
    character.char_id = char_id;
    character.loaded_from_client_side = true;
    server.state_mut().insert_character(character);
}

fn world_iteration(server: &Server, tick: u128, clock: &mut WorldClock) {
    let (notification_sender, _notifications, persistence_sender, _persistence_events) = movement_senders();
    Server::world_loop_iteration(server, tick, clock, &notification_sender, &persistence_sender);
}

#[test]
fn autosave_sends_one_batch_when_due() {
    // Given the default interval of 300 s
    let (context, persistence_events) = saving_server_observing_persistence();
    insert_loaded_character(&context.server, 1);
    insert_loaded_character(&context.server, 2);
    let mut clock = WorldClock::default();
    // When
    world_iteration(&context.server, 0, &mut clock);
    world_iteration(&context.server, 299_999, &mut clock);
    let before_due = saved_char_ids(&persistence_events);
    world_iteration(&context.server, 300_000, &mut clock);
    let mut at_due = saved_char_ids(&persistence_events);
    world_iteration(&context.server, 300_020, &mut clock);
    // Then
    assert!(before_due.is_empty());
    assert_eq!(at_due.len(), 1);
    at_due[0].sort_unstable();
    assert_eq!(at_due[0], vec![1, 2]);
    assert!(saved_char_ids(&persistence_events).is_empty());
}

#[test]
fn autosave_skipped_when_shutting_down() {
    // Given an autosave due while the server is shutting down
    let (context, persistence_events) = saving_server_observing_persistence();
    insert_loaded_character(&context.server, 1);
    let mut clock = WorldClock::default();
    world_iteration(&context.server, 0, &mut clock);
    context.server.mark_shutting_down();
    // When
    world_iteration(&context.server, 300_000, &mut clock);
    // Then
    assert!(saved_char_ids(&persistence_events).is_empty());
}

#[test]
fn autosave_disabled_with_zero() {
    let mut clock = WorldClock::default();
    let due: Vec<bool> = [0, 300_000, 3_000_000, u64::MAX as u128]
        .into_iter()
        .map(|tick| clock.autosave_due(tick, 0))
        .collect();
    assert_eq!(due, vec![false; 4]);
}

#[test]
fn autosave_skips_unloaded_characters() {
    // Given
    let (context, persistence_events) = saving_server_observing_persistence();
    insert_loaded_character(&context.server, 1);
    let mut unloaded = create_character();
    unloaded.char_id = 2;
    unloaded.loaded_from_client_side = false;
    context.server.state_mut().insert_character(unloaded);
    // When
    context.server.autosave_characters(0);
    // Then
    assert_eq!(saved_char_ids(&persistence_events), vec![vec![1]]);
}

#[test]
fn group_snapshots_matches_filter() {
    // Given characters spread over 3 maps and 2 instances
    let placements = [
        ("prontera", 0),
        ("prontera", 0),
        ("prontera", 1),
        ("geffen", 0),
        ("payon", 0),
        ("geffen", 0),
        ("payon", 1),
    ];
    let characters: Vec<Character> = placements
        .iter()
        .enumerate()
        .map(|(index, (map, instance))| {
            let mut character = create_character();
            character.char_id = 100 + index as u32;
            character.set_current_map(map.to_string(), *instance);
            character.update_position(10 + index as u16, 20);
            character
        })
        .collect();
    // When
    let grouped = group_snapshots_by_map_instance(characters.iter());
    // Then
    assert_eq!(grouped.len(), 5);
    for ((map, instance), snapshots) in grouped.iter() {
        let expected: Vec<MapItemSnapshot> = characters
            .iter()
            .filter(|character| character.current_map_name() == map && character.current_map_instance() == *instance)
            .map(|character| character.to_map_item_snapshot())
            .collect();
        assert_eq!(snapshots, &expected, "{map} {instance}");
    }
}

#[test]
fn world_loop_skips_event_for_missing_char() {
    // Given an event for a character that left, then a valid one in the same batch
    let context = saving_server();
    insert_idle_character(&context.server, 156);
    context
        .server
        .add_to_next_tick(GameEvent::CharacterUpdateSpeed(MISSING_CHAR_ID, 200));
    context.server.add_to_next_tick(GameEvent::CharacterUpdateSpeed(CHAR_ID, 77));
    // When
    run_game_tick(&context.server);
    // Then
    assert_eq!(context.server.state().get_character(CHAR_ID).unwrap().status.speed(), 77);
}

#[test]
fn world_loop_event_after_leave_same_batch() {
    // Given
    let context = saving_server();
    insert_idle_character(&context.server, 156);
    context.server.add_to_next_tick(GameEvent::CharacterLeaveGame((CHAR_ID, 0)));
    context.server.add_to_next_tick(GameEvent::CharacterUpdateSpeed(CHAR_ID, 77));
    // When
    run_game_tick(&context.server);
    // Then
    assert!(context.server.state().get_character(CHAR_ID).is_none());
}

#[test]
fn disconnect_queues_save_instead_of_blocking() {
    // Given
    let (context, persistence_events) = saving_server_observing_persistence();
    insert_idle_character(&context.server, 156);
    // When
    context.server.disconnect_character(CHAR_ID);
    // Then
    assert_eq!(context.repository.calls.load(Ordering::SeqCst), 0);
    let queued: Vec<u32> = saved_char_ids(&persistence_events).into_iter().flatten().collect();
    assert_eq!(queued, vec![CHAR_ID]);
    assert!(context.server.state().get_character(CHAR_ID).is_none());
}
