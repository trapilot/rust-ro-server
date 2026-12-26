use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::{Arc, Mutex, OnceLock, RwLock, mpsc};
use std::thread;
use std::thread::{Scope, ThreadId};
use std::time::{Duration, Instant};

use configuration::configuration::{Config, NetLimits};
use model::events::client_notification::{AreaNotificationRangeType, Notification};
use model::events::game_event::GameEvent;
use model::events::persistence_event::PersistenceEvent;
use rathena_script_lang_interpreter::lang::vm::Vm;
use script::skill::ScriptSkillService;
use tokio::runtime::Runtime;

use crate::repository::Repository;
use crate::server::db_job_runner::DbJobRunner;
use crate::server::game_loop::GAME_TICK_RATE;
use crate::server::model::connection::{Connection, ConnectionLimiter, ConnectionPermit, FrameOutcome, FrameRate, drain_frames_reporting};
use crate::server::model::db_job::{DbJob, DbJobOutcome};
use crate::server::model::map_item::MapItems;
use crate::server::model::path::manhattan_distance;
use crate::server::model::request::Request;
use crate::server::model::session::{Session, SessionRecord, Sessions, SocketRole};
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::persistence::PersistenceLifecycle;
use crate::server::script::ScriptGlobalVariableStore;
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
use crate::server::state::server::{CharacterDirectory, ServerState, map_name_without_ext};
use crate::util::cell::{MyRefMut, MyUnsafeCell};
use crate::util::hasher::NoopHasherU32;
use crate::util::packet::{PacketDirection, PacketsBuffer, debug_packets_from_vec, print_packet};
use crate::util::tick::{delayed_tick, get_tick};

pub mod boot;
pub(crate) mod db_job_runner;
pub(crate) mod game_loop;
pub mod map_instance_loop;
pub mod model;
pub mod persistence;
pub mod request_handler;
pub mod script;
pub mod service;
pub mod state;

pub type StateJob = Box<dyn FnOnce(&Server, &mut ServerState) + Send>;

pub(crate) const STATE_JOB_QUEUE_LEN: usize = 1024;
const JOB_PENDING: u8 = 0;
const JOB_RUNNING: u8 = 1;
const JOB_ABANDONED: u8 = 2;
const STATE_JOB_REPLY_TIMEOUT: Duration = Duration::from_secs(2);

pub struct Server {
    pub configuration: &'static Config,
    pub repository: Arc<dyn Repository>,
    state: MyUnsafeCell<ServerState>,
    sessions: Arc<RwLock<Sessions>>,
    directory: RwLock<Arc<CharacterDirectory>>,
    tasks_queue: Arc<TasksQueue<GameEvent>>,
    movement_tasks_queue: Arc<TasksQueue<GameEvent>>,
    server_service: ServerService,
    shutdown: AtomicBool,
    runtime: Arc<Runtime>,
    recording_sessions: Mutex<Vec<Arc<SessionRecord>>>,
    game_thread: OnceLock<ThreadId>,
    state_jobs: SyncSender<StateJob>,
    state_jobs_receiver: Mutex<Option<Receiver<StateJob>>>,
    game_thread_panics: AtomicU64,
    persistence_lifecycle: PersistenceLifecycle,
    db_jobs: DbJobRunner,
}

unsafe impl Sync for Server {}

unsafe impl Send for Server {}

impl Server {
    pub fn state(&self) -> &ServerState {
        // The visual debugger is a development tool that reads live state from its own UI thread.
        #[cfg(not(feature = "visual_debugger"))]
        debug_assert!(self.is_game_thread_or_unbound(), "server state read outside the game thread");
        self.state.borrow().as_ref()
    }

    pub fn state_mut(&self) -> MyRefMut<ServerState> {
        debug_assert!(self.is_game_thread_or_unbound(), "server state mutated outside the game thread");
        self.state.borrow_mut()
    }

    pub fn sessions(&self) -> &Arc<RwLock<Sessions>> {
        &self.sessions
    }

    pub fn add_session(&self, session: Arc<Session>) {
        write_lock!(self.sessions).insert(session);
    }

    pub fn get_session(&self, session_id: u32) -> Option<Arc<Session>> {
        read_lock!(self.sessions).get(session_id)
    }

    pub fn remove_session(&self, session_id: u32) {
        write_lock!(self.sessions).remove(session_id);
    }

    pub fn directory(&self) -> Arc<CharacterDirectory> {
        self.directory.read().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
    }

    pub fn publish_directory(&self) {
        debug_assert!(self.is_game_thread_or_unbound(), "directory published outside the game thread");
        let directory = self.state().build_directory();
        self.store_directory(directory);
    }

    fn store_directory(&self, directory: CharacterDirectory) {
        *self.directory.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = Arc::new(directory);
    }

    pub fn bind_game_thread(&self) {
        let _ = self.game_thread.set(thread::current().id());
    }

    pub fn is_game_thread_or_unbound(&self) -> bool {
        self.game_thread.get().is_none_or(|id| *id == thread::current().id())
    }

    pub fn game_thread_panics(&self) -> u64 {
        self.game_thread_panics.load(Ordering::Relaxed)
    }

    pub(crate) fn take_state_jobs_receiver(&self) -> Option<Receiver<StateJob>> {
        self.state_jobs_receiver
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }

    pub(crate) fn run_state_job(&self, job: StateJob) {
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let mut state = self.state_mut();
            job(self, state.as_mut());
            if state.take_characters_dirty() {
                self.store_directory(state.build_directory());
            }
        }));
        if outcome.is_err() {
            self.record_game_thread_panic("state job", get_tick());
        }
    }

    pub(crate) fn persistence_lifecycle(&self) -> &PersistenceLifecycle {
        &self.persistence_lifecycle
    }

    pub(crate) fn record_game_thread_panic(&self, origin: &str, tick: u128) {
        self.game_thread_panics.fetch_add(1, Ordering::Relaxed);
        error!("Panic in game thread ({}) at tick {}, continuing", origin, tick);
    }

    // Never call while holding a lock or from the notification and persistence threads: the game thread blocks on their channels.
    pub fn on_game_thread<R: Send + 'static>(&self, f: impl FnOnce(&Server, &mut ServerState) -> R + Send + 'static) -> Option<R> {
        if self.is_game_thread_or_unbound() {
            let mut state = self.state_mut();
            return Some(f(self, state.as_mut()));
        }
        let (reply_sender, reply_receiver) = mpsc::sync_channel(1);
        let claim = Arc::new(AtomicU8::new(JOB_PENDING));
        let job_claim = claim.clone();
        let mut job: StateJob = Box::new(move |server, state| {
            if job_claim
                .compare_exchange(JOB_PENDING, JOB_RUNNING, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                return;
            }
            let _ = reply_sender.send(f(server, state));
        });
        let deadline = Instant::now() + STATE_JOB_REPLY_TIMEOUT;
        loop {
            match self.state_jobs.try_send(job) {
                Ok(()) => break,
                Err(mpsc::TrySendError::Full(returned)) if Instant::now() < deadline => {
                    job = returned;
                    thread::sleep(Duration::from_millis(1));
                }
                Err(_) => {
                    warn!("Game thread job queue unavailable, request dropped");
                    return None;
                }
            }
        }
        match reply_receiver.recv_timeout(deadline.saturating_duration_since(Instant::now()).max(Duration::from_millis(1))) {
            Ok(result) => Some(result),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                match claim.compare_exchange(JOB_PENDING, JOB_ABANDONED, Ordering::AcqRel, Ordering::Acquire) {
                    Ok(_) => {
                        warn!("Game thread did not answer a state job in time, job abandoned");
                        None
                    }
                    Err(_) => reply_receiver.recv().ok(),
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => None,
        }
    }

    pub(crate) fn read_character<R: Send + 'static>(&self, char_id: u32, read: impl FnOnce(&Character) -> R + Send + 'static) -> Option<R> {
        let value = self
            .on_game_thread(move |_, state| state.get_character(char_id).map(read))
            .flatten();
        if value.is_none() {
            warn!("Character {char_id} is not available on the game thread");
        }
        value
    }

    pub(crate) fn with_script_variable_store<R: Send + 'static>(
        &self,
        char_id: u32,
        access: impl FnOnce(&mut ScriptGlobalVariableStore) -> R + Send + 'static,
    ) -> Option<R> {
        self.read_character(char_id, move |character| {
            access(&mut character.script_variable_store.lock().unwrap())
        })
    }

    pub(crate) fn pop_task(&self) -> Option<Vec<GameEvent>> {
        self.tasks_queue.pop()
    }

    pub(crate) fn pop_movement_task(&self) -> Option<Vec<GameEvent>> {
        self.movement_tasks_queue.pop()
    }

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
        let (state_jobs, state_jobs_receiver) = mpsc::sync_channel(STATE_JOB_QUEUE_LEN);
        let state = ServerState::new(map_items);
        let db_jobs = DbJobRunner::new(runtime.clone(), repository.clone(), tasks_queue.clone());
        Server {
            configuration,
            repository,
            tasks_queue,
            sessions: state.sessions().clone(),
            directory: RwLock::new(Arc::default()),
            state: MyUnsafeCell::new(state),
            movement_tasks_queue,
            server_service,
            shutdown: AtomicBool::new(false),
            recording_sessions: Mutex::new(vec![]),
            runtime,
            game_thread: OnceLock::new(),
            state_jobs,
            state_jobs_receiver: Mutex::new(Some(state_jobs_receiver)),
            game_thread_panics: AtomicU64::new(0),
            persistence_lifecycle: Default::default(),
            db_jobs,
        }
    }

    pub fn new_without_service_init(
        configuration: &'static Config,
        repository: Arc<dyn Repository>,
        map_items: MapItems,
        tasks_queue: Arc<TasksQueue<GameEvent>>,
        server_service: ServerService,
        runtime: Arc<Runtime>,
    ) -> Server {
        let (state_jobs, state_jobs_receiver) = mpsc::sync_channel(STATE_JOB_QUEUE_LEN);
        let state = ServerState::new(map_items);
        let db_jobs = DbJobRunner::new(runtime.clone(), repository.clone(), tasks_queue.clone());
        Server {
            configuration,
            repository,
            sessions: state.sessions().clone(),
            directory: RwLock::new(Arc::default()),
            state: MyUnsafeCell::new(state),
            tasks_queue,
            movement_tasks_queue: Arc::new(Default::default()),
            server_service,
            shutdown: AtomicBool::new(false),
            recording_sessions: Mutex::new(vec![]),
            runtime,
            game_thread: OnceLock::new(),
            state_jobs,
            state_jobs_receiver: Mutex::new(Some(state_jobs_receiver)),
            game_thread_panics: AtomicU64::new(0),
            persistence_lifecycle: Default::default(),
            db_jobs,
        }
    }

    pub fn start_db_job(&self, state: &mut ServerState, char_id: u32, job: DbJob) {
        let job_id = state.open_db_gate(char_id);
        self.db_jobs.spawn(char_id, job_id, job);
    }

    pub fn request_shutdown(&self) {
        self.shutdown.store(true, Ordering::Relaxed);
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
        let Some(record) = self.read_character(char_id, SessionRecord::new) else {
            return;
        };
        let mut recordings = self.recording_sessions();
        if !recordings.iter().any(|recording| recording.session_id == record.session_id) {
            recordings.push(Arc::new(record));
        }
    }

    pub fn stop_recording_session(&self, char_id: u32) {
        let Some(session_id) = self.read_character(char_id, |character| character.account_id) else {
            return;
        };
        let stopped: Vec<Arc<SessionRecord>> = {
            let mut recordings = self.recording_sessions();
            let (stopped, kept) = recordings.drain(..).partition(|recording| recording.session_id == session_id);
            *recordings = kept;
            stopped
        };
        stopped.iter().for_each(|recording| recording.finish());
    }

    pub fn is_recording_session(&self, char_id: u32) -> bool {
        let Some(session_id) = self.read_character(char_id, |character| character.account_id) else {
            return false;
        };
        self.get_recording_session(session_id).is_some()
    }

    pub fn get_recording_session(&self, session_id: u32) -> Option<Arc<SessionRecord>> {
        self.recording_sessions()
            .iter()
            .find(|recording| recording.session_id == session_id)
            .cloned()
    }

    fn recording_sessions(&self) -> std::sync::MutexGuard<'_, Vec<Arc<SessionRecord>>> {
        self.recording_sessions.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn disconnect_character(&self, state: &mut ServerState, char_id: u32) {
        if let Some(job) = self.leave_save_job(state, char_id) {
            self.start_db_job(state, char_id, job);
        }
    }

    pub(crate) fn leave_save_job(&self, state: &mut ServerState, char_id: u32) -> Option<DbJob> {
        state.characters_mut().get_mut(&char_id)?.loaded_from_client_side = false;
        let character = state.park_leaving_character(char_id)?;
        Some(DbJob::SaveOnLeave {
            char_id,
            save: self.character_service().build_characters_save(&[character], get_tick()),
            hotkeys: character.hotkeys.clone(),
        })
    }

    pub(crate) fn finish_leave_save(&self, state: &mut ServerState, char_id: u32, job_id: u64, outcome: DbJobOutcome) {
        if let DbJobOutcome::SaveOnLeave { save, hotkeys } = outcome {
            if let Err(error) = save {
                error!("Failed to save state of char {char_id}: {error}");
            }
            if let Err(error) = hotkeys {
                error!("Failed to save hotkeys of char {char_id}: {error}");
            }
        }
        state.take_leaving_character(char_id);
        state.finish_db_job(char_id, job_id);
        while let Some(event) = state.next_deferred(char_id) {
            debug!("Dropping {event:?} deferred for char {char_id} who left the game");
        }
    }

    #[allow(unused_lifetimes)]
    pub fn start<'server>(
        server_ref: Arc<Server>,
        client_notification_sender: SyncSender<Notification>,
        single_client_notification_receiver: Receiver<Notification>,
        persistence_event_receiver: Receiver<PersistenceEvent>,
        persistence_event_sender: SyncSender<PersistenceEvent>,
        enable_client_interfaces: bool,
    ) {
        let port = server_ref.configuration.server.port;

        let client_notification_sender_clone = client_notification_sender.clone();
        thread::scope(|server_thread_scope: &Scope| {
            let listener = TcpListener::bind(format!("0.0.0.0:{port}")).unwrap();
            // listener.set_nonblocking(true);
            let server_shared_ref = server_ref.clone();
            if enable_client_interfaces {
                info!("Server listen on 0.0.0.0:{}", port);
                thread::Builder::new()
                    .name("client_connection_thread".to_string())
                    .spawn_scoped(server_thread_scope, move || {
                        let limits = server_shared_ref.configuration.server.network.clone();
                        let limiter = ConnectionLimiter::new(&limits);
                        let next_connection_id = AtomicU64::new(1);
                        let mut last_limit_warning: Option<Instant> = None;
                        for incoming in listener.incoming() {
                            if !server_shared_ref.is_alive() {
                                break;
                            }
                            let tcp_stream = match incoming {
                                Ok(tcp_stream) => tcp_stream,
                                Err(error) => {
                                    error!("Failed to accept connection: {}", error);
                                    if matches!(error.raw_os_error(), Some(ENFILE | EMFILE)) {
                                        thread::sleep(Duration::from_millis(100));
                                    }
                                    continue;
                                }
                            };
                            let peer_addr = match tcp_stream.peer_addr() {
                                Ok(peer_addr) => peer_addr,
                                Err(error) => {
                                    warn!("Dropping connection without peer address: {}", error);
                                    let _ = tcp_stream.shutdown(Shutdown::Both);
                                    continue;
                                }
                            };
                            let Some(permit) = limiter.try_acquire(peer_addr.ip()) else {
                                if last_limit_warning.is_none_or(|warned_at| warned_at.elapsed() >= Duration::from_secs(5)) {
                                    warn!("Connection limit reached, refusing {}", peer_addr);
                                    last_limit_warning = Some(Instant::now());
                                }
                                let _ = tcp_stream.shutdown(Shutdown::Both);
                                continue;
                            };
                            debug!("Received new connection");
                            let connection_id = next_connection_id.fetch_add(1, Ordering::Relaxed);
                            let trace_packets = server_shared_ref.configuration.server.trace_packet;
                            let reader_stream = match tcp_stream.try_clone() {
                                Ok(reader_stream) => reader_stream,
                                Err(error) => {
                                    warn!("Failed to clone socket of {}: {}", peer_addr, error);
                                    let _ = tcp_stream.shutdown(Shutdown::Both);
                                    continue;
                                }
                            };
                            let connection = match Connection::spawn_traced(tcp_stream, connection_id, &limits, trace_packets) {
                                Ok(connection) => connection,
                                Err(error) => {
                                    warn!("Failed to start writer for {}: {}", peer_addr, error);
                                    let _ = reader_stream.shutdown(Shutdown::Both);
                                    continue;
                                }
                            };
                            let server_shared_ref = server_shared_ref.clone();
                            let client_notification_sender_clone = client_notification_sender_clone.clone();
                            let limits = limits.clone();
                            let closing_connection = connection.clone();
                            let spawned = thread::Builder::new().name(format!("client_{connection_id}_reader")).spawn_scoped(
                                server_thread_scope,
                                move || {
                                    Server::serve_connection(
                                        server_shared_ref,
                                        reader_stream,
                                        connection,
                                        permit,
                                        limits,
                                        client_notification_sender_clone,
                                    );
                                },
                            );
                            if let Err(error) = spawned {
                                error!("Failed to start reader thread for {}: {}", peer_addr, error);
                                closing_connection.close();
                            }
                        }
                        info!("Shutdown client_connection_thread");
                    })
                    .unwrap();
                // Start a thread sending packet to notify client from game update
                let server_ref_clone = server_ref.clone();
                thread::Builder::new()
                    .name("client_notification_thread".to_string())
                    .spawn_scoped(server_thread_scope, move || {
                        Self::notification_thread_loop(server_ref_clone, single_client_notification_receiver);
                        info!("Shutdown client_notification_thread");
                    })
                    .unwrap();
            } else {
                info!("Server does not listen client requests");
            }
            let server_ref_clone = server_ref.clone();
            let game_thread_notification_sender = client_notification_sender.clone();
            let game_thread_persistence_sender = persistence_event_sender.clone();
            let state_jobs = server_ref.take_state_jobs_receiver().expect("state job receiver is already taken");
            let (game_thread_done_sender, game_thread_done) = mpsc::sync_channel::<()>(1);
            thread::Builder::new()
                .name("game_thread".to_string())
                .spawn_scoped(server_thread_scope, move || {
                    Self::game_thread_loop(
                        server_ref_clone,
                        game_thread_notification_sender,
                        game_thread_persistence_sender,
                        state_jobs,
                    );
                    let _ = game_thread_done_sender.try_send(());
                    info!("Shutdown game_thread");
                })
                .unwrap();
            let server_ref_clone = server_ref.clone();
            thread::Builder::new()
                .name("persistence_thread".to_string())
                .spawn_scoped(server_thread_scope, move || {
                    Self::persistence_thread(
                        server_ref_clone.clone(),
                        persistence_event_receiver,
                        server_ref_clone.repository.clone(),
                    );
                    info!("Shutdown persistence_thread");
                })
                .unwrap();
            let server_ref_clone = server_ref.clone();
            thread::Builder::new()
                .name("shutdown_thread".to_string())
                .spawn_scoped(server_thread_scope, move || {
                    server_ref_clone.runtime.block_on(async {
                        tokio::signal::ctrl_c().await.unwrap();
                        server_ref_clone.request_shutdown();
                        let _ = game_thread_done.recv();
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

    pub(crate) fn notification_thread_loop(server_ref: Arc<Server>, single_client_notification_receiver: Receiver<Notification>) {
        let player_fov = server_ref.configuration.game.player_fov;
        let mut router = NotificationRouter::new(server_ref.configuration.server.trace_packet);
        loop {
            if !server_ref.is_alive() {
                thread::sleep(Duration::from_millis(500));
            }
            let directory = server_ref.directory();
            let timed_out = match single_client_notification_receiver.recv_timeout(Duration::from_millis(16)) {
                Ok(notification) => {
                    router.route(&directory, notification, player_fov, get_tick());
                    false
                }
                Err(mpsc::RecvTimeoutError::Timeout) => true,
                Err(_) => false,
            };
            router.flush(&directory, get_tick(), timed_out);
            if !server_ref.is_alive() {
                break;
            }
        }
    }

    pub(crate) fn serve_connection(
        server: Arc<Server>,
        mut stream: TcpStream,
        connection: Arc<Connection>,
        permit: ConnectionPermit,
        limits: NetLimits,
        client_notification_sender: SyncSender<Notification>,
    ) {
        if let Err(error) = stream.set_read_timeout(Some(Duration::from_millis(limits.idle_timeout_ms))) {
            warn!("Could not set read timeout for {}: {}", connection.peer_addr(), error);
        }
        let mut pending: Vec<u8> = Vec::new();
        let mut chunk = [0u8; READ_CHUNK_LEN];
        let mut rate = FrameRate::new(Instant::now());
        let mut warned_unknown_packet = false;
        loop {
            if !server.is_alive() || connection.is_closed() {
                break;
            }
            let bytes_read = match stream.read(&mut chunk) {
                Ok(0) => {
                    debug!("Connection {} closed by {}", connection.id(), connection.peer_addr());
                    break;
                }
                Ok(bytes_read) => bytes_read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                    info!("Closing idle connection {} from {}", connection.id(), connection.peer_addr());
                    break;
                }
                Err(error) => {
                    debug!("Read from {} failed: {}", connection.peer_addr(), error);
                    break;
                }
            };
            pending.extend_from_slice(&chunk[..bytes_read]);
            let drained = drain_frames_reporting(&mut pending, &limits);
            if drained.dropped_unknown_bytes > 0 {
                if warned_unknown_packet {
                    debug!(
                        "Dropped {} bytes of unknown packet from {}",
                        drained.dropped_unknown_bytes,
                        connection.peer_addr()
                    );
                } else {
                    warn!(
                        "Dropped {} bytes of unknown packet from {}",
                        drained.dropped_unknown_bytes,
                        connection.peer_addr()
                    );
                    warned_unknown_packet = true;
                }
            }
            if drained.outcome == FrameOutcome::Close {
                warn!(
                    "Closing connection {} from {}: malformed or oversized packet",
                    connection.id(),
                    connection.peer_addr()
                );
                break;
            }
            if !rate.record(drained.packets.len(), Instant::now(), &limits) {
                warn!(
                    "Closing connection {} from {}: packet rate limit exceeded",
                    connection.id(),
                    connection.peer_addr()
                );
                break;
            }
            for packet in drained.packets {
                if server.configuration.server.trace_packet {
                    print_packet(&None, None, PacketDirection::Forward, &packet);
                }
                let context = Request::new(
                    server.configuration,
                    None,
                    connection.clone(),
                    packet.as_ref(),
                    client_notification_sender.clone(),
                );
                if catch_unwind(AssertUnwindSafe(|| request_handler::handle(server.clone(), context))).is_err() {
                    error!("Handler panicked for {}, closing connection {}", packet.name(), connection.id());
                    connection.close();
                    break;
                }
            }
        }
        connection.close();
        server.on_connection_closed(&connection);
        drop(permit);
    }

    pub fn on_connection_closed(&self, connection: &Connection) {
        let closed = {
            let mut sessions = write_lock!(self.sessions);
            match sessions.find_by_connection(connection) {
                Some((account_id, SocketRole::Map)) => sessions.remove(account_id).map(|session| (session, true)),
                Some((account_id, SocketRole::Char)) => match sessions.get(account_id) {
                    Some(session) if session.char_id.is_none() => sessions.remove(account_id).map(|session| (session, false)),
                    _ => None,
                },
                None => None,
            }
        };
        if let Some((session, was_in_game)) = closed {
            debug!(
                "Connection {} closed, dropping session of account {}",
                connection.id(),
                session.account_id
            );
            if was_in_game {
                request_handler::char::schedule_character_logout(self, &session);
            }
        }
    }

    pub fn ensure_session_exists(&self, connection: &Arc<Connection>) -> Option<(u32, SocketRole)> {
        let found = read_lock!(self.sessions).find_by_connection(connection);
        if found.is_some() {
            return found;
        }
        let bound = write_lock!(self.sessions).bind_pending_simulated(connection);
        if bound.is_none() {
            debug!(
                "Session does not exist for connection {} from {}",
                connection.id(),
                connection.peer_addr()
            );
        }
        bound
    }
}

const READ_CHUNK_LEN: usize = 4096;
const PACKETS_BUFFER_CAPACITY: usize = 2048;
const MIN_FLUSH_INTERVAL_MS: u128 = 2;
const UNPUBLISHED_CHAR_GRACE_MS: u128 = 100;

pub(crate) struct NotificationRouter {
    buffers: HashMap<u32, VecDeque<PacketsBuffer>, NoopHasherU32>,
    last_flush: u128,
    trace_packets: bool,
}

impl NotificationRouter {
    pub(crate) fn new(trace_packets: bool) -> Self {
        Self {
            buffers: Default::default(),
            last_flush: 0,
            trace_packets,
        }
    }

    pub(crate) fn route(&mut self, directory: &CharacterDirectory, notification: Notification, player_fov: u16, now: u128) {
        match notification {
            Notification::Char(char_notification) => {
                self.buffer(char_notification.char_id(), char_notification.serialized_packet(), now);
            }
            Notification::Area(area_notification) => match area_notification.range_type {
                AreaNotificationRangeType::Map => {}
                AreaNotificationRangeType::Fov { x, y, exclude_id } => {
                    if self.trace_packets {
                        debug_packets_from_vec(
                            None,
                            PacketDirection::Backward,
                            area_notification.serialized_packet(),
                            &Some(String::from("Enqueu in buffer")),
                        );
                    }
                    for (char_id, char_x, char_y) in directory.characters_in(&area_notification.map_name, area_notification.map_instance_id)
                    {
                        if manhattan_distance(*char_x, *char_y, x, y) <= player_fov && exclude_id != Some(*char_id) {
                            self.buffer(*char_id, area_notification.serialized_packet(), now);
                        }
                    }
                }
            },
        }
    }

    pub(crate) fn flush(&mut self, directory: &CharacterDirectory, now: u128, force: bool) {
        if !force && now.saturating_sub(self.last_flush) < MIN_FLUSH_INTERVAL_MS {
            return;
        }
        self.last_flush = now;
        self.buffers.retain(|char_id, queue| {
            while let Some(buffer) = queue.front().filter(|buffer| buffer.should_flush(now)) {
                match directory.entry(*char_id) {
                    Some(entry) => {
                        if let Some(connection) = &entry.connection {
                            connection.send(buffer.data().to_vec());
                        }
                    }
                    None if now < buffer.created_at() + UNPUBLISHED_CHAR_GRACE_MS => break,
                    None => debug!("Drop packets for character {char_id} absent from the directory"),
                }
                queue.pop_front();
            }
            !queue.is_empty()
        });
    }

    fn buffer(&mut self, char_id: u32, data: &[u8], now: u128) {
        let queue = self.buffers.entry(char_id).or_default();
        match queue.back_mut() {
            Some(last) if last.can_contain(data.len()) => last.push(data),
            _ => {
                let mut buffer = PacketsBuffer::new(char_id, PACKETS_BUFFER_CAPACITY, now);
                buffer.push(data);
                queue.push_back(buffer);
            }
        }
    }

    pub(crate) fn pending_chars(&self) -> usize {
        self.buffers.len()
    }
}
const ENFILE: i32 = 23;
const EMFILE: i32 = 24;
