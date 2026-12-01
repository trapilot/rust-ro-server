use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread;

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
    CharacterRepository, HotKeyRepository, InventoryRepository, ItemRepository, LoginRepository, MobRepository, Repository,
    ScriptVariableRepository,
};
use crate::server::Server;
use crate::server::game_loop::WorldClock;
use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::{CharacterMovement, GameEvent, LoopBarrier};
use crate::server::model::events::persistence_event::PersistenceEvent;
use crate::server::model::hotkey::Hotkey;
use crate::server::model::tasks_queue::TasksQueue;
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
use crate::tests::common;
use crate::tests::common::character_helper::create_character;
use crate::tests::common::{ServerBuilder, test_script_vm};

const CHAR_ID: u32 = 150000;

/// `MockedRepository` panics on the saves done when a character leaves or the
/// server shuts down.
struct SavingRepository;

impl Repository for SavingRepository {}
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
        _char_ids: Vec<i32>,
        _x: Vec<i16>,
        _y: Vec<i16>,
        _maps: Vec<String>,
    ) -> Result<(), Error> {
        Ok(())
    }

    async fn character_save_temporary_bonus(
        &self,
        _char_id: u32,
        _account_id: u32,
        _temporary_bonuses: &TemporaryStatusBonuses,
    ) -> Result<(), Error> {
        Ok(())
    }
}

#[async_trait]
impl HotKeyRepository for SavingRepository {
    async fn save_hotkeys(&self, _char_id: u32, _hotkeys: &Vec<Hotkey>) -> Result<(), Error> {
        Ok(())
    }
}

/// A server shareable between threads, whose character saves succeed.
pub(crate) struct SavingServer {
    pub(crate) server: Arc<Server>,
    pub(crate) tasks_queue: Arc<TasksQueue<GameEvent>>,
    _notifications: Receiver<Notification>,
    _persistence_events: Receiver<PersistenceEvent>,
}

pub(crate) fn saving_server() -> SavingServer {
    common::before_all();
    let (notification_sender, notifications) = sync_channel::<Notification>(1024);
    let (persistence_sender, persistence_events) = sync_channel::<PersistenceEvent>(1024);
    let tasks_queue = Arc::new(TasksQueue::new());
    let repository = Arc::new(SavingRepository);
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
        .build();
    server.repository = repository;
    SavingServer {
        server: Arc::new(server),
        tasks_queue,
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
