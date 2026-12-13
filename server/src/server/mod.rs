use std::cell::RefCell;
use std::io::Write;
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock, mpsc};
use std::thread;
use std::thread::{Scope, ThreadId};
use std::time::{Duration, Instant};

use configuration::configuration::Config;
use model::events::client_notification::{AreaNotification, AreaNotificationRangeType, Notification};
use model::events::game_event::{GameEvent, StateQuery};
use model::events::persistence_event::{PersistenceEvent, PersistenceFlush};
use rathena_script_lang_interpreter::lang::vm::Vm;
use script::skill::ScriptSkillService;
use tokio::runtime::Runtime;

use crate::repository::Repository;
use crate::server::connection::{
    ConnectionLimiter, configure_socket, exit_on_critical_panic, is_resource_exhaustion, next_connection_id,
    pause_after_resource_exhaustion, run_critical, serve_connection, write_to_client,
};
use crate::server::game_loop::GAME_TICK_RATE;
use crate::server::model::map_item::MapItems;
use crate::server::model::response::Response;
use crate::server::model::session::{SessionRecord, SessionsIter};
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::outbound::Outbound;
use crate::server::request_handler::char::{current_map_of, disconnect_events};
use crate::server::script::ScriptGlobalVariableStore;
use crate::server::service::battle_service::{BattleResultMode, BattleService};
use crate::server::service::character::character_service::CharacterService;
use crate::server::service::character::inventory_service::InventoryService;
use crate::server::service::character::skill_tree_service::SkillTreeService;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::item_service::ItemService;
use crate::server::service::login_throttle::LoginThrottle;
use crate::server::service::script_service::ScriptService;
use crate::server::service::server_service::ServerService;
use crate::server::service::skill_service::SkillService;
use crate::server::service::status_service::StatusService;
use crate::server::state::character::Character;
use crate::server::state::character_directory::CharacterDirectory;
use crate::server::state::server::ServerState;
use crate::util::cell::{MyRefMut, MyUnsafeCell};
use crate::util::packet::{NotificationBuffers, PacketDirection, debug_packets_from_vec};
use crate::util::tick::{delayed_tick, get_tick};

pub mod boot;
pub(crate) mod connection;
pub(crate) mod game_loop;
pub mod map_instance_loop;
pub mod model;
pub(crate) mod outbound;
pub mod persistence;
pub mod request_handler;
pub mod script;
pub mod service;
pub mod state;

thread_local!(pub static PACKETVER: RefCell<u32> = const { RefCell::new(0) });
// Todo make this configurable
pub const PLAYER_FOV: u16 = 20;
pub const MOB_FOV: u16 = 14;
const RESPONSE_CHANNEL_CAPACITY: usize = 4096;
pub(crate) const HANDOFF_SWEEP_INTERVAL: Duration = Duration::from_secs(1);
const SHUTDOWN_FLUSH_TIMEOUT: Duration = Duration::from_secs(30);
pub const STATE_QUERY_TIMEOUT: Duration = Duration::from_secs(2);

/// Set once the world loop has exited and will not process events again.
#[derive(Default)]
pub(crate) struct LoopStopped {
    stopped: Mutex<bool>,
    changed: std::sync::Condvar,
}

impl LoopStopped {
    fn mark(&self) {
        *self.stopped.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.changed.notify_all();
    }

    fn wait(&self, timeout: Duration) -> bool {
        let stopped = self.stopped.lock().unwrap_or_else(PoisonError::into_inner);
        let (stopped, _) = self
            .changed
            .wait_timeout_while(stopped, timeout, |stopped| !*stopped)
            .unwrap_or_else(PoisonError::into_inner);
        *stopped
    }

    fn is_stopped(&self) -> bool {
        *self.stopped.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn shared_owner_state(map_items: MapItems, owner: &Arc<OnceLock<ThreadId>>) -> ServerState {
    let mut state = ServerState::new(map_items);
    state.share_owner(owner.clone());
    state
}

pub struct Server {
    pub configuration: &'static Config,
    pub repository: Arc<dyn Repository>,
    state: MyUnsafeCell<ServerState>,
    /// The only thread allowed to mutate `state`, once claimed.
    state_owner: Arc<OnceLock<ThreadId>>,
    tasks_queue: Arc<TasksQueue<GameEvent>>,
    movement_tasks_queue: Arc<TasksQueue<GameEvent>>,
    server_service: ServerService,
    shutdown: AtomicBool,
    runtime: Arc<Runtime>,
    persistence_event_sender: SyncSender<PersistenceEvent>,
    recording_sessions: Mutex<Vec<SessionRecord>>,
    login_throttle: Mutex<LoginThrottle>,
    character_directory: RwLock<Arc<CharacterDirectory>>,
    loop_stopped: LoopStopped,
    outbound: Outbound,
    next_handoff_sweep: Mutex<Instant>,
}

#[derive(Debug)]
pub enum MapTarget {
    Connection(u64),
    Simulated(Arc<RwLock<TcpStream>>),
}

unsafe impl Sync for Server {}

unsafe impl Send for Server {}

impl Server {
    pub(crate) fn with_login_throttle<R>(&self, f: impl FnOnce(&mut LoginThrottle) -> R) -> R {
        f(&mut self.login_throttle.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
    }

    pub fn state(&self) -> &ServerState {
        self.state.borrow().as_ref()
    }

    pub fn state_mut(&self) -> MyRefMut<'_, ServerState> {
        debug_assert!(
            self.state_owner.get().is_none_or(|owner| *owner == thread::current().id()),
            "ServerState mutated off its owner thread"
        );
        self.state.borrow_mut()
    }

    pub fn script_variable_store(&self, char_id: u32) -> Option<Arc<Mutex<ScriptGlobalVariableStore>>> {
        self.with_character(char_id, |character| character.script_variable_store.clone())
    }

    pub fn with_character<R: Send + 'static>(&self, char_id: u32, read: impl FnOnce(&Character) -> R + Send + 'static) -> Option<R> {
        self.query_state(STATE_QUERY_TIMEOUT, move |state| state.get_character(char_id).map(read))
            .flatten()
    }

    /// Never call it while holding a lock the world loop may take, nor from the
    /// notification, response, persistence or map instance threads.
    pub fn query_state<R: Send + 'static>(&self, timeout: Duration, query: impl FnOnce(&ServerState) -> R + Send + 'static) -> Option<R> {
        if self.state_owner.get().is_none_or(|owner| *owner == thread::current().id()) {
            return Some(query(self.state()));
        }
        if self.loop_stopped.is_stopped() {
            return None;
        }
        let (result_sender, result) = sync_channel(1);
        self.add_to_next_tick(GameEvent::StateQuery(StateQuery::new(move |state| {
            let _ = result_sender.try_send(query(state));
        })));
        // The loop may have stopped between the check and the enqueue.
        if self.loop_stopped.is_stopped() {
            self.drop_pending_events();
        }
        result.recv_timeout(timeout).ok()
    }

    pub fn character_directory(&self) -> Arc<CharacterDirectory> {
        self.character_directory.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub(crate) fn publish_character_directory(&self) {
        debug_assert!(
            self.state_owner.get().is_none_or(|owner| *owner == thread::current().id()),
            "character directory published off the state owner thread"
        );
        let directory = Arc::new(CharacterDirectory::build(self.state().characters().values()));
        *self.character_directory.write().unwrap_or_else(PoisonError::into_inner) = directory;
    }

    pub(crate) fn publish_empty_character_directory(&self) {
        *self.character_directory.write().unwrap_or_else(PoisonError::into_inner) = Arc::default();
    }

    pub(crate) fn mark_loop_stopped(&self) {
        self.loop_stopped.mark();
    }

    /// Dropping a queued `StateQuery` releases its waiter with `None`.
    pub(crate) fn drop_pending_events(&self) {
        while self.tasks_queue.pop().is_some() {}
        while self.movement_tasks_queue.pop().is_some() {}
    }

    pub(crate) fn buffer_area_notification(
        directory: &CharacterDirectory,
        area: &AreaNotification,
        buffers: &mut NotificationBuffers,
        flush: &mut impl FnMut(u32, Vec<u8>),
    ) {
        let recipients = match area.range_type {
            AreaNotificationRangeType::Map => directory.players_on_map(&area.map_name, area.map_instance_id),
            AreaNotificationRangeType::Fov { x, y, exclude_id } => {
                directory.players_in_fov(&area.map_name, area.map_instance_id, x, y, PLAYER_FOV, exclude_id)
            }
        };
        for char_id in recipients {
            if GlobalConfigService::instance().config().server.trace_packet {
                debug_packets_from_vec(
                    None,
                    PacketDirection::Backward,
                    GlobalConfigService::instance().packetver(),
                    area.serialized_packet(),
                    &Some(String::from("Enqueu in buffer")),
                );
            }
            buffers.push(char_id, area.serialized_packet().as_slice(), flush);
        }
    }

    pub fn outbound(&self) -> &Outbound {
        &self.outbound
    }

    pub fn map_target_for_char(&self, char_id: u32) -> Option<MapTarget> {
        let account_id = self.character_directory().get(char_id)?.account_id;
        let session = self
            .state()
            .sessions()
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&account_id)
            .cloned()?;
        if let Some(connection_id) = session.map_connection_id {
            return Some(MapTarget::Connection(connection_id));
        }
        if session.is_simulated {
            return session.map_server_socket.clone().map(MapTarget::Simulated);
        }
        None
    }

    pub fn sweep_expired_handoffs(&self, now: Instant) {
        let timeout = Duration::from_secs(self.configuration.server.handoff_timeout_secs);
        if timeout.is_zero() {
            return;
        }
        {
            let mut next_sweep = self.next_handoff_sweep.lock().unwrap_or_else(PoisonError::into_inner);
            if now < *next_sweep {
                return;
            }
            *next_sweep = now + HANDOFF_SWEEP_INTERVAL;
        }
        for session in self.state().take_expired_handoffs(now, timeout) {
            warn!(
                "Session {} did not finish its handoff within {timeout:?}, removing it",
                session.account_id
            );
            session.disconnect();
            if let Some(char_id) = session.char_id {
                for (event, tick) in disconnect_events(Some(char_id), |id| current_map_of(self, id)) {
                    self.add_to_tick(event, tick);
                }
            }
        }
    }

    pub(crate) fn deliver_notification(&self, char_id: u32, data: Vec<u8>) {
        match self.map_target_for_char(char_id) {
            Some(MapTarget::Connection(connection_id)) => {
                self.outbound.send(connection_id, data);
            }
            Some(MapTarget::Simulated(socket)) => {
                write_to_client(&socket, &data);
            }
            None => {}
        }
    }

    pub async fn shutdown_with_timeout(&self, timeout: Duration) {
        self.mark_shutting_down();
        if self.loop_stopped.wait(timeout) {
            if !self.flush_persistence(timeout) {
                error!("Queued character saves were not written before shutdown");
            }
        } else {
            error!("The world loop did not stop within {timeout:?}, characters are not saved");
        }
        self.disconnect_all_sessions();
    }

    fn disconnect_all_sessions(&self) {
        self.state()
            .sessions()
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .for_each(|(_, session)| session.disconnect());
    }

    pub(crate) fn state_owner_claimed(&self) -> bool {
        self.state_owner.get().is_some()
    }

    pub(crate) fn claim_state_owner(&self) {
        let current = thread::current().id();
        let owner = *self.state_owner.get_or_init(|| current);
        assert!(owner == current, "ServerState owner already claimed");
    }

    pub(crate) fn pop_task(&self) -> Option<Vec<GameEvent>> {
        self.tasks_queue.pop()
    }

    pub(crate) fn pop_movement_task(&self) -> Option<Vec<GameEvent>> {
        self.movement_tasks_queue.pop()
    }

    pub fn packetver(&self) -> u32 {
        self.configuration.server.packetver
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        configuration: &'static Config,
        repository: Arc<dyn Repository>,
        map_items: MapItems,
        npc_script_vm: Arc<Vm>,
        item_script_vm: Arc<Vm>,
        client_notification_sender: SyncSender<Notification>,
        persistence_event_sender: SyncSender<PersistenceEvent>,
        runtime: Arc<Runtime>,
    ) -> Server {
        let tasks_queue = Arc::new(TasksQueue::new());
        let movement_tasks_queue = Arc::new(TasksQueue::new());
        StatusService::init(GlobalConfigService::instance(), item_script_vm.clone());

        let server_service = ServerService::new(
            client_notification_sender.clone(),
            GlobalConfigService::instance(),
            tasks_queue.clone(),
            movement_tasks_queue.clone(),
            npc_script_vm.clone(),
            InventoryService::new(
                client_notification_sender.clone(),
                persistence_event_sender.clone(),
                repository.clone(),
                GlobalConfigService::instance(),
                tasks_queue.clone(),
            ),
            BattleService::new(
                client_notification_sender.clone(),
                StatusService::instance(),
                GlobalConfigService::instance(),
                BattleResultMode::Normal,
            ),
            SkillService::new(
                client_notification_sender.clone(),
                persistence_event_sender.clone(),
                BattleService::new(
                    client_notification_sender.clone(),
                    StatusService::instance(),
                    GlobalConfigService::instance(),
                    BattleResultMode::Normal,
                ),
                StatusService::instance(),
                GlobalConfigService::instance(),
            ),
            StatusService::instance(),
            ScriptService::new(
                client_notification_sender.clone(),
                GlobalConfigService::instance(),
                repository.clone(),
                tasks_queue.clone(),
                npc_script_vm.clone(),
            ),
            CharacterService::new(
                client_notification_sender.clone(),
                persistence_event_sender.clone(),
                repository.clone(),
                GlobalConfigService::instance(),
                SkillTreeService::new(client_notification_sender.clone(), GlobalConfigService::instance()),
                StatusService::instance(),
                tasks_queue.clone(),
            ),
            SkillTreeService::new(client_notification_sender.clone(), GlobalConfigService::instance()),
            ItemService::new(
                client_notification_sender.clone(),
                persistence_event_sender.clone(),
                repository.clone(),
                item_script_vm,
                GlobalConfigService::instance(),
            ),
            ScriptSkillService::new(
                client_notification_sender.clone(),
                persistence_event_sender.clone(),
                repository.clone(),
                GlobalConfigService::instance(),
            ),
        );
        let state_owner = Arc::new(OnceLock::new());
        Server {
            configuration,
            repository,
            tasks_queue,
            state: MyUnsafeCell::new(shared_owner_state(map_items, &state_owner)),
            movement_tasks_queue,
            server_service,
            state_owner: state_owner.clone(),
            shutdown: AtomicBool::new(false),
            recording_sessions: Mutex::new(vec![]),
            login_throttle: Mutex::new(LoginThrottle::new(
                configuration.login.max_failed_attempts,
                configuration.login.window_secs,
                configuration.login.lockout_secs,
            )),
            runtime,
            persistence_event_sender,
            character_directory: RwLock::new(Arc::default()),
            loop_stopped: LoopStopped::default(),
            outbound: Outbound::new(configuration.server.outbound_queue_capacity),
            next_handoff_sweep: Mutex::new(Instant::now()),
        }
    }

    pub fn new_without_service_init(
        configuration: &'static Config,
        repository: Arc<dyn Repository>,
        map_items: MapItems,
        tasks_queue: Arc<TasksQueue<GameEvent>>,
        server_service: ServerService,
        runtime: Arc<Runtime>,
        persistence_event_sender: SyncSender<PersistenceEvent>,
    ) -> Server {
        let state_owner = Arc::new(OnceLock::new());
        Server {
            configuration,
            repository,
            state: MyUnsafeCell::new(shared_owner_state(map_items, &state_owner)),
            tasks_queue,
            movement_tasks_queue: Arc::new(Default::default()),
            server_service,
            state_owner: state_owner.clone(),
            shutdown: AtomicBool::new(false),
            recording_sessions: Mutex::new(vec![]),
            login_throttle: Mutex::new(LoginThrottle::new(
                configuration.login.max_failed_attempts,
                configuration.login.window_secs,
                configuration.login.lockout_secs,
            )),
            runtime,
            persistence_event_sender,
            character_directory: RwLock::new(Arc::default()),
            loop_stopped: LoopStopped::default(),
            outbound: Outbound::new(configuration.server.outbound_queue_capacity),
            next_handoff_sweep: Mutex::new(Instant::now()),
        }
    }

    pub(crate) fn mark_shutting_down(&self) {
        self.shutdown.store(true, Ordering::Relaxed);
    }

    pub async fn shutdown(&self) {
        self.shutdown_with_timeout(SHUTDOWN_FLUSH_TIMEOUT).await;
    }

    pub fn is_alive(&self) -> bool {
        !self.shutdown.load(Ordering::Relaxed)
    }

    pub fn runtime(&self) -> &Runtime {
        self.runtime.as_ref()
    }

    #[inline]
    pub fn skill_service(&self) -> &SkillService {
        self.server_service.skill_service()
    }

    #[inline]
    pub fn server_service(&self) -> &ServerService {
        &self.server_service
    }

    #[inline]
    pub fn item_service(&self) -> &ItemService {
        self.server_service.item_service()
    }

    #[inline]
    pub fn battle_service(&self) -> &BattleService {
        self.server_service.battle_service()
    }

    #[inline]
    pub fn script_service(&self) -> &ScriptService {
        self.server_service.script_service()
    }

    #[inline]
    pub fn inventory_service(&self) -> &InventoryService {
        self.server_service.inventory_service()
    }

    #[inline]
    pub fn character_service(&self) -> &CharacterService {
        self.server_service.character_service()
    }

    #[inline]
    pub fn skill_tree_service(&self) -> &SkillTreeService {
        self.server_service.skill_tree_service()
    }

    // TODO: This service should be removed and replace by skill implementation
    #[inline]
    pub fn script_skill_service(&self) -> &ScriptSkillService {
        self.server_service.script_skill_service()
    }

    pub fn add_to_next_tick(&self, event: GameEvent) {
        self.tasks_queue.add_to_first_index(event)
    }

    pub fn add_to_tick(&self, event: GameEvent, index: usize) {
        self.tasks_queue.add_to_index(event, index)
    }

    pub fn add_to_delayed_tick(&self, event: GameEvent, delay: u128) {
        self.add_to_tick(event, delayed_tick(delay, GAME_TICK_RATE));
    }

    pub fn add_to_next_movement_tick(&self, event: GameEvent) {
        self.movement_tasks_queue.add_to_first_index(event)
    }

    pub fn start_recording_session(&self, char_id: u32) {
        if self.is_recording_session(char_id) {
            return;
        }
        let packetver = self.packetver();
        let record = self
            .query_state(STATE_QUERY_TIMEOUT, move |state| {
                state
                    .get_character(char_id)
                    .map(|character| SessionRecord::new(character, packetver))
            })
            .flatten();
        if let Some(record) = record {
            self.recording_sessions.lock().unwrap_or_else(PoisonError::into_inner).push(record);
        }
    }

    pub fn stop_recording_session(&self, char_id: u32) {
        let Some(session_id) = self.character_directory().get(char_id).map(|view| view.account_id) else {
            return;
        };
        let mut recordings = self.recording_sessions.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(recording) = recordings.iter().find(|recording| recording.session_id == session_id) {
            recording.finish();
        }
        recordings.retain(|recording| recording.session_id != session_id);
    }

    pub fn is_recording_session(&self, char_id: u32) -> bool {
        let Some(session_id) = self.character_directory().get(char_id).map(|view| view.account_id) else {
            return false;
        };
        self.recording_sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .any(|recording| recording.session_id == session_id)
    }

    pub fn with_recording_session<R>(&self, session_id: u32, read: impl FnOnce(&SessionRecord) -> R) -> Option<R> {
        let recordings = self.recording_sessions.lock().unwrap_or_else(PoisonError::into_inner);
        recordings.iter().find(|recording| recording.session_id == session_id).map(read)
    }

    pub(crate) fn flush_persistence(&self, timeout: Duration) -> bool {
        let (flush, acknowledged) = PersistenceFlush::new();
        self.persistence_event_sender.send(PersistenceEvent::Flush(flush)).is_ok() && acknowledged.recv_timeout(timeout).is_ok()
    }

    pub fn disconnect_character(&self, char_id: u32) {
        if let Some(character) = self.state().get_character(char_id) {
            let snapshot = self.character_service().save_snapshot(character, get_tick());
            self.persistence_event_sender
                .send(PersistenceEvent::SaveCharacters(vec![snapshot]))
                .unwrap_or_else(|_| error!("Failed to queue save of character {char_id}"));
        }
        let mut state = self.state_mut();
        state.discard_inventory_gate(char_id);
        state.characters_mut().remove(&char_id);
    }

    #[allow(unused_lifetimes)]
    #[allow(clippy::extra_unused_lifetimes)] // removing the lifetime would change this public signature
    pub fn start<'server>(
        server_ref: Arc<Server>,
        client_notification_sender: SyncSender<Notification>,
        single_client_notification_receiver: Receiver<Notification>,
        persistence_event_receiver: Receiver<PersistenceEvent>,
        persistence_event_sender: SyncSender<PersistenceEvent>,
        enable_client_interfaces: bool,
    ) {
        let port = server_ref.configuration.server.port;

        let (response_sender, single_response_receiver) = std::sync::mpsc::sync_channel::<Response>(RESPONSE_CHANNEL_CAPACITY);
        let client_notification_sender_clone = client_notification_sender.clone();
        thread::scope(|server_thread_scope: &Scope| {
            let listener = TcpListener::bind(format!("0.0.0.0:{port}")).unwrap();
            // listener.set_nonblocking(true);
            let server_ref_clone = server_ref.clone();
            let world_loop_notifications = client_notification_sender.clone();
            let persistence_event_sender_clone = persistence_event_sender.clone();
            thread::Builder::new()
                .name("world_loop_thread".to_string())
                .spawn_scoped(server_thread_scope, move || {
                    run_critical("world_loop_thread", &exit_on_critical_panic, || {
                        Self::world_loop(server_ref_clone, world_loop_notifications, persistence_event_sender_clone)
                    });
                    info!("Shutdown world_loop_thread");
                })
                .unwrap();
            while !server_ref.state_owner_claimed() && server_ref.is_alive() {
                thread::sleep(Duration::from_millis(1));
            }
            let server_shared_ref = server_ref.clone();
            if enable_client_interfaces {
                info!("Server listen on 0.0.0.0:{}", port);
                let limiter = ConnectionLimiter::new(
                    server_ref.configuration.server.max_connections,
                    server_ref.configuration.server.max_connections_per_ip,
                );
                thread::Builder::new()
                    .name("client_connection_thread".to_string())
                    .spawn_scoped(server_thread_scope, move || {
                        run_critical("client_connection_thread", &exit_on_critical_panic, || {
                            for tcp_stream in listener.incoming() {
                                if !server_shared_ref.is_alive() {
                                    break;
                                }
                                let tcp_stream = match tcp_stream {
                                    Ok(tcp_stream) => tcp_stream,
                                    Err(error) => {
                                        error!("Unable to accept connection: {error}");
                                        if is_resource_exhaustion(&error) {
                                            pause_after_resource_exhaustion();
                                        }
                                        continue;
                                    }
                                };
                                let Ok(peer) = tcp_stream.peer_addr() else {
                                    continue;
                                };
                                let Some(guard) = limiter.try_acquire(peer.ip()) else {
                                    warn!("Connection limit reached, refusing {peer}");
                                    let _ = tcp_stream.shutdown(Shutdown::Both);
                                    continue;
                                };
                                if let Err(error) = configure_socket(&tcp_stream, &server_shared_ref.configuration.server) {
                                    warn!("Unable to configure socket of {peer}: {error}");
                                    continue;
                                }
                                let writer = match tcp_stream.try_clone() {
                                    Ok(writer) => Arc::new(RwLock::new(writer)),
                                    Err(error) => {
                                        error!("Unable to clone socket of {peer}: {error}");
                                        if is_resource_exhaustion(&error) {
                                            pause_after_resource_exhaustion();
                                        }
                                        continue;
                                    }
                                };
                                let connection_id = next_connection_id();
                                if let Err(error) = server_shared_ref.outbound().register(connection_id, writer.clone()) {
                                    error!("Unable to start the writer of {peer}: {error}");
                                    let _ = tcp_stream.shutdown(Shutdown::Both);
                                    pause_after_resource_exhaustion();
                                    continue;
                                }
                                debug!("Received new connection from {peer}");
                                let connection_server = server_shared_ref.clone();
                                let response_sender_clone = response_sender.clone();
                                let client_notification_sender_clone = client_notification_sender_clone.clone();
                                let spawned = thread::Builder::new().name(format!("client_{peer}_thread")).spawn_scoped(
                                    server_thread_scope,
                                    move || {
                                        serve_connection(
                                            connection_server,
                                            tcp_stream,
                                            writer,
                                            connection_id,
                                            response_sender_clone,
                                            client_notification_sender_clone,
                                            guard,
                                        )
                                    },
                                );
                                if let Err(error) = spawned {
                                    error!("Unable to spawn connection thread for {peer}: {error}");
                                    server_shared_ref.outbound().close(connection_id);
                                    pause_after_resource_exhaustion();
                                }
                            }
                        });
                        info!("Shutdown client_connection_thread");
                    })
                    .unwrap();
                let server_ref_for_responses = server_ref.clone();
                thread::Builder::new()
                    .name("client_response_thread".to_string())
                    .spawn_scoped(server_thread_scope, move || {
                        run_critical("client_response_thread", &exit_on_critical_panic, || {
                            let server_ref = server_ref_for_responses;
                            while let Ok(response) = single_response_receiver.recv() {
                                server_ref.outbound().dispatch(response);
                            }
                        });
                        info!("Shutdown client_response_thread");
                    })
                    .unwrap();
                // Start a thread sending packet to notify client from game update
                let server_ref_clone = server_ref.clone();
                thread::Builder::new()
                    .name("client_notification_thread".to_string())
                    .spawn_scoped(server_thread_scope, move || {
                        run_critical("client_notification_thread", &exit_on_critical_panic, || {
                            let server_ref = server_ref_clone;
                            let mut buffers = NotificationBuffers::default();
                            loop {
                                if !server_ref.is_alive() {
                                    thread::sleep(Duration::from_millis(500));
                                }
                                for (char_id, data) in buffers.take_due() {
                                    server_ref.deliver_notification(char_id, data);
                                }
                                match single_client_notification_receiver.recv_timeout(Duration::from_millis(16)) {
                                    Ok(response) => match response {
                                        Notification::Char(char_notification) => {
                                            buffers.push(
                                                char_notification.char_id(),
                                                char_notification.serialized_packet().as_slice(),
                                                &mut |char_id, data| server_ref.deliver_notification(char_id, data),
                                            );
                                        }
                                        Notification::Area(area_notification) => {
                                            Self::buffer_area_notification(
                                                &server_ref.character_directory(),
                                                &area_notification,
                                                &mut buffers,
                                                &mut |char_id, data| server_ref.deliver_notification(char_id, data),
                                            );
                                        }
                                    },
                                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                                    _ => {}
                                }
                                if !server_ref.is_alive() {
                                    break;
                                }
                            }
                        });
                        info!("Shutdown client_notification_thread");
                    })
                    .unwrap();
            } else {
                info!("Server does not listen client requests");
            }
            let server_ref_clone = server_ref.clone();
            thread::Builder::new()
                .name("persistence_thread".to_string())
                .spawn_scoped(server_thread_scope, move || {
                    run_critical("persistence_thread", &exit_on_critical_panic, || {
                        Self::persistence_thread(
                            server_ref_clone.clone(),
                            persistence_event_receiver,
                            server_ref_clone.repository.clone(),
                        )
                    });
                    info!("Shutdown persistence_thread");
                })
                .unwrap();
            let server_ref_clone = server_ref.clone();
            thread::Builder::new()
                .name("shutdown_thread".to_string())
                .spawn_scoped(server_thread_scope, move || {
                    server_ref_clone.runtime.block_on(async {
                        tokio::signal::ctrl_c().await.unwrap();
                        server_ref_clone.shutdown().await;
                        persistence_event_sender.send(PersistenceEvent::Shutdown).unwrap();
                        info!("Hello ctrl+c");
                        TcpStream::connect(format!("127.0.0.1:{port}"))
                            .map(|mut stream| stream.flush())
                            .ok();
                    });
                    info!("Shutdown shutdown_thread");
                })
                .unwrap();
        });
        info!("Shutdown server");
    }

    pub fn ensure_session_exists(&self, connection_id: u64, tcp_stream: &Arc<RwLock<TcpStream>>) -> Option<u32> {
        if let Some(session_id) = self.state().session_id_for_connection(connection_id) {
            return Some(session_id);
        }
        let session_guard = self.state().sessions().read().ok()?;
        let stream_guard = read_lock!(tcp_stream);
        let session_id = session_guard.find_simulated_by_stream(&stream_guard);
        if session_id.is_none() {
            debug!("Session does not exist! for connection {}", connection_id);
        }
        session_id
    }
}
