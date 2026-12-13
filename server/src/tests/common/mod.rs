#![allow(dead_code)]

pub mod character_helper;
pub mod map_instance_helper;
pub mod mob_helper;
#[macro_use]
pub mod assert_helper;
pub mod fixtures;
#[cfg(feature = "integration_tests")]
pub mod integration_test;
pub mod item_helper;
pub mod mocked_repository;
pub mod server_helper;
pub mod sync_helper;

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};
use std::{fs, thread};

use configuration::configuration::{Config, MentorshipConfig, MoveModeConfig};
use packets::packets::Packet;
use rathena_script_lang_interpreter::lang::vm::{DebugFlag, Vm};
use tokio::runtime::Runtime;

use crate::repository::model::item_model::{ItemModel, ItemModels};
use crate::repository::model::mob_model::{MobModel, MobModels};
use crate::server::Server;
use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::GameEvent;
use crate::server::model::events::persistence_event::PersistenceEvent;
use crate::server::model::map::Map;
use crate::server::model::map_item::MapItems;
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::service::item_service::ItemService;
use crate::server::service::server_service::ServerService;
use crate::setup_logger;
use crate::tests::common::mocked_repository::MockedRepository;
use crate::tests::common::sync_helper::{CountDownLatch, IncrementLatch};

static mut CONFIGS: Option<Config> = None;
static INIT: Once = Once::new();

// Same parsing as the sent-packet asserts: a notification can chain several
// packets, and an empty payload makes the plain parser panic.
fn sent_packet_ids(notifications: &[Notification], packetver: u32) -> Vec<String> {
    notifications
        .iter()
        .flat_map(|notification| {
            let bytes = match notification {
                Notification::Char(n) => n.serialized_packet(),
                Notification::Area(n) => n.serialized_packet(),
            };
            assert_helper::parse_packet(bytes, packetver)
        })
        .map(|packet| packet.id(packetver).to_string())
        .collect()
}

pub struct TestContext {
    client_notification_sender: SyncSender<Notification>,
    persistence_event_sender: SyncSender<PersistenceEvent>,
    received_notification: Arc<Mutex<Vec<Notification>>>,
    received_persistence_events: Arc<Mutex<Vec<PersistenceEvent>>>,
    countdown_latch: CountDownLatch,
    increment_latch: IncrementLatch,
}

impl TestContext {
    pub fn new(
        client_notification_sender: SyncSender<Notification>,
        client_notification_receiver: Receiver<Notification>,
        persistence_event_sender: SyncSender<PersistenceEvent>,
        persistence_event_receiver: Receiver<PersistenceEvent>,
        countdown_latch: CountDownLatch,
    ) -> Self {
        let received_notification = Arc::new(Mutex::new(vec![]));
        let received_persistence_events = Arc::new(Mutex::new(vec![]));
        let received_notification_cloned = received_notification.clone();
        let received_persistence_events_cloned = received_persistence_events.clone();
        let count_down_latch_clone = countdown_latch.clone();
        let increment_latch = IncrementLatch::new();
        let increment_latch_clone = increment_latch.clone();
        thread::Builder::new()
            .name("client_notification_thread".to_string())
            .spawn(move || {
                for notification in client_notification_receiver.iter() {
                    // println!("Sent client notification {:?}", notification);
                    received_notification_cloned.lock().unwrap().push(notification);
                    count_down_latch_clone.countdown();
                    increment_latch_clone.increment();
                }
            })
            .unwrap();
        let count_down_latch_clone = countdown_latch.clone();
        let increment_latch_clone = increment_latch.clone();
        thread::Builder::new()
            .name("persistence_event_thread".to_string())
            .spawn(move || {
                for notification in persistence_event_receiver.iter() {
                    // println!("Sent persistence event {:?}", notification);
                    received_persistence_events_cloned.lock().unwrap().push(notification);
                    count_down_latch_clone.countdown();
                    increment_latch_clone.increment();
                }
            })
            .unwrap();
        Self {
            client_notification_sender,
            persistence_event_sender,
            received_notification,
            received_persistence_events,
            countdown_latch,
            increment_latch,
        }
    }

    pub fn client_notification_sender(&self) -> SyncSender<Notification> {
        self.client_notification_sender.clone()
    }

    pub fn persistence_event_sender(&self) -> SyncSender<PersistenceEvent> {
        self.persistence_event_sender.clone()
    }

    pub fn received_notification(&self) -> Arc<Mutex<Vec<Notification>>> {
        self.received_notification.clone()
    }

    pub fn received_persistence_events(&self) -> Arc<Mutex<Vec<PersistenceEvent>>> {
        self.received_persistence_events.clone()
    }

    pub fn wait_for_persistence_event(&self, expected: &PersistenceEvent, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        loop {
            {
                let events = self.received_persistence_events.lock().unwrap();
                if events.iter().any(|event| event == expected) {
                    return;
                }
                if Instant::now() >= deadline {
                    panic!("Persistence event {expected:?} not received within {timeout:?}; received: {events:?}");
                }
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn wait_for_sent_packet(&self, packet_id: &str, packetver: u32, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        loop {
            {
                let notifications = self.received_notification.lock().unwrap();
                let received_ids = sent_packet_ids(&notifications, packetver);
                if received_ids.iter().any(|id| id == packet_id) {
                    return;
                }
                if Instant::now() >= deadline {
                    panic!("Packet {packet_id} not sent within {timeout:?}; received packet ids: {received_ids:?}");
                }
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn countdown_latch(&self) -> &CountDownLatch {
        &self.countdown_latch
    }

    pub fn increment_latch(&self) -> &IncrementLatch {
        &self.increment_latch
    }

    pub fn reset_increment_latch(&mut self) {
        self.increment_latch.reset();
    }

    pub fn clear_sent_packet(&self) {
        *self.received_notification.lock().unwrap() = vec![];
    }

    pub fn clear_persistence_events(&self) {
        *self.received_persistence_events.lock().unwrap() = vec![];
    }

    pub fn get_sent_packet(&self, packet_ids: Vec<&str>, packetver: u32) -> Vec<Box<dyn Packet>> {
        let notification_guard = self.received_notification.lock().unwrap();
        let mut packets_found = vec![];
        for notification in notification_guard.iter() {
            let packet_sent = notification.packet(packetver);
            if packet_ids.contains(&packet_sent.id(packetver)) {
                packets_found.push(packet_sent);
            }
        }
        packets_found
    }
}

pub fn create_mpsc<T>() -> (SyncSender<T>, Receiver<T>) {
    std::sync::mpsc::sync_channel::<T>(0)
}

pub(crate) const NO_MOUNT_MAP: &str = "jx_no_mount";

/// Mounted drain differs from the plain one so that tests can tell them apart.
pub(crate) fn mentorship_config() -> MentorshipConfig {
    MentorshipConfig {
        mentor_min_level: 50,
        min_level_gap: 10,
        max_disciples: 3,
        invite_range_cells: 9,
        invite_timeout_ms: 30000,
        invite_cooldown_ms: 3000,
        transfer_range_cells: 3,
        transfer_interval_ms: 1000,
        disciple_exp_permyriad: 20,
        mentor_exp_permyriad: 5,
        disciple_daily_ticks: 3,
        mentor_daily_ticks: 5,
        day_utc_offset_minutes: 420,
    }
}

pub(crate) fn move_mode_config() -> MoveModeConfig {
    MoveModeConfig {
        max_stamina: 100,
        drain_per_cell: 1,
        drain_per_cell_mounted: 2,
        regen_per_interval: 5,
        regen_interval_ms: 1000,
        meditate_regen_percent: 300,
        recover_percent: 10,
        walk_speed_percent: -50,
        mount_speed_percent: 30,
        mount_required_item_ids: vec![],
        mount_forbidden_maps: vec![NO_MOUNT_MAP.to_string()],
    }
}

pub fn before_all() {
    INIT.call_once(|| {
        unsafe {
            let mut config: Config = serde_json::from_str(&fs::read_to_string("../config.template.json").unwrap()).unwrap();
            let file_path = "../config/status_point_reward.json";
            Config::set_config_status_point_rewards(&mut config, file_path).unwrap();
            let file_path = "../config/status_point_raising_cost.json";
            Config::set_config_status_point_raising_cost(&mut config, file_path).unwrap();
            let file_path = "../config/exp.json";
            Config::set_exp_requirements(&mut config, file_path).unwrap();
            config.game.status_effect = Config::load_status_effect_config("../config/status_effect.json").unwrap();
            config.game.move_mode = move_mode_config();
            config.game.mentorship = mentorship_config();
            config.game.mob_move_frequency_when_no_player_around = 0.95;
            config.game.mob_spawn_refresh_frequency = 0.2;
            config.game.mob_action_refresh_frequency = 0.2;
            CONFIGS = Some(config);
            // static mut singleton kept as is, refactoring is out of scope for PL-51
            #[allow(static_mut_refs)]
            setup_logger(CONFIGS.as_ref().unwrap());
        }
        let skills_config = Config::load_skills_config("..").unwrap();

        let item_models = serde_json::from_str::<ItemModels>(&fs::read_to_string("../config/items.json").unwrap());
        let mut items: Vec<ItemModel> = item_models.unwrap().into();
        ItemService::convert_script_into_bonuses(&mut items, "../native_functions_list.txt");

        let mob_models = serde_json::from_str::<MobModels>(&fs::read_to_string("../config/mobs.json").unwrap());
        let mobs: Vec<MobModel> = mob_models.unwrap().into();

        let job_configs = Config::load_jobs_config("..").unwrap();
        let job_skills_tree = Config::load_jobs_skill_tree("..").unwrap();
        // static mut singleton kept as is, refactoring is out of scope for PL-51
        #[allow(static_mut_refs)]
        let config = unsafe { CONFIGS.clone().unwrap() };
        crate::GlobalConfigService::init(config, items, mobs, job_configs, job_skills_tree, skills_config, test_maps());
    });
    // unsafe { GlobalConfigService::instance_mut().set_config(CONFIGS.clone().
    // unwrap()); }
}

/// Known map names only: no cells, no instance can be built from them. The
/// integration tests replace them with the real maps.
fn test_maps() -> HashMap<String, Map> {
    let prontera = Map::new(
        100,
        100,
        100 * 100,
        "prontera".to_string(),
        "prontera.gat".to_string(),
        Default::default(),
        Default::default(),
        Default::default(),
    );
    HashMap::from([("prontera".to_string(), prontera)])
}

pub fn mocked_repository() -> Arc<MockedRepository> {
    Arc::new(MockedRepository)
}

pub fn test_script_vm() -> Arc<Vm> {
    Arc::new(Vm::new("../native_functions_list.txt", DebugFlag::None.value()))
}

pub struct ServerBuilder {
    pub configuration: &'static Config,
    pub repository: Arc<MockedRepository>,
    map_items: MapItems,
    tasks_queue: Arc<TasksQueue<GameEvent>>,
    server_service: ServerService,
    runtime: Arc<Runtime>,
    persistence_event_sender: SyncSender<PersistenceEvent>,
}

pub fn acking_persistence_sender() -> SyncSender<PersistenceEvent> {
    let (sender, receiver) = sync_channel::<PersistenceEvent>(1024);
    thread::spawn(move || {
        while let Ok(event) = receiver.recv() {
            if let PersistenceEvent::Flush(flush) = event {
                flush.acknowledge();
            }
        }
    });
    sender
}

impl ServerBuilder {
    pub fn new(configuration: &'static Config, server_service: ServerService, runtime: Arc<Runtime>) -> Self {
        ServerBuilder {
            configuration,
            repository: mocked_repository(),
            map_items: MapItems::default(),
            tasks_queue: Arc::new(Default::default()),
            server_service,
            runtime,
            persistence_event_sender: acking_persistence_sender(),
        }
    }

    pub fn persistence_event_sender(mut self, persistence_event_sender: SyncSender<PersistenceEvent>) -> Self {
        self.persistence_event_sender = persistence_event_sender;
        self
    }

    pub fn map_items(mut self, map_items: MapItems) -> Self {
        self.map_items = map_items;
        self
    }

    pub fn tasks_queue(mut self, tasks_queue: Arc<TasksQueue<GameEvent>>) -> Self {
        self.tasks_queue = tasks_queue;
        self
    }

    pub fn repository(mut self, repository: MockedRepository) -> Self {
        self.repository = Arc::new(repository);
        self
    }

    pub fn build(self) -> Server {
        Server::new_without_service_init(
            self.configuration,
            self.repository,
            self.map_items,
            self.tasks_queue,
            self.server_service,
            self.runtime,
            self.persistence_event_sender,
        )
    }
}

#[macro_export]
macro_rules! status_snapshot {
    ($context:ident, $object:expr) => {
        &$context.status_service.to_snapshot(&$object.status)
    };
}
#[macro_export]
macro_rules! status_snapshot_mob {
    ($context:ident, $object:expr) => {
        &$context.status_service.to_snapshot_mob(&$object.status)
    };
}
