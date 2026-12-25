use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use packets::packets::Packet;
use tokio::runtime::Runtime;

use crate::server::Server;
use crate::server::model::connection::Connection;
use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::GameEvent;
use crate::server::model::events::persistence_event::PersistenceEvent;
use crate::server::model::map_item::MapItems;
use crate::server::model::request::Request;
use crate::server::model::session::Session;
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
use crate::server::state::server::ServerState;
use crate::tests::common;
use crate::tests::common::mocked_repository::MockedRepository;
use crate::tests::common::sync_helper::CountDownLatch;
use crate::tests::common::{ServerBuilder, TestContext, create_mpsc, test_script_vm};

pub fn create_empty_server_state() -> ServerState {
    ServerState::new(MapItems::new(0))
}

pub struct TestServer {
    pub server: Arc<Server>,
    pub repository: Arc<MockedRepository>,
    pub tasks_queue: Arc<TasksQueue<GameEvent>>,
    pub test_context: TestContext,
    outbound_receivers: Mutex<Vec<Receiver<Vec<u8>>>>,
    next_connection_id: AtomicU64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum HandlerOutcome {
    Completed,
    Panicked,
    TimedOut,
}

pub fn socket_pair() -> (Arc<Connection>, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server_side, _) = listener.accept().unwrap();
    let connection = Connection::spawn(server_side, 0, &configuration::configuration::NetLimits::default()).unwrap();
    (connection, client)
}

pub fn peer_sees_closed_connection(peer: &mut TcpStream) -> bool {
    use std::io::Read;
    peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
    matches!(peer.read(&mut [0u8; 8]), Ok(0))
}

pub fn join_within(handle: JoinHandle<()>, limit: Duration) -> HandlerOutcome {
    let deadline = Instant::now() + limit;
    while !handle.is_finished() {
        if Instant::now() >= deadline {
            return HandlerOutcome::TimedOut;
        }
        thread::sleep(Duration::from_millis(10));
    }
    match handle.join() {
        Ok(()) => HandlerOutcome::Completed,
        Err(_) => HandlerOutcome::Panicked,
    }
}

impl TestServer {
    pub fn dispatch(&self, connection: &Arc<Connection>, make_packet: impl FnOnce() -> Box<dyn Packet> + Send + 'static) -> JoinHandle<()> {
        let server = self.server.clone();
        let connection = connection.clone();
        let notification_sender = self.test_context.client_notification_sender();
        thread::spawn(move || {
            let packet = make_packet();
            let request = Request::new(
                GlobalConfigService::instance().config(),
                None,
                connection,
                packet.as_ref(),
                notification_sender,
            );
            crate::server::request_handler::handle(server, request);
        })
    }

    pub fn request_with_session<'a>(
        &'a self,
        connection: &Arc<Connection>,
        packet: &'a dyn Packet,
        session: Arc<Session>,
    ) -> Request<'a, 'a> {
        let mut request = Request::new(
            GlobalConfigService::instance().config(),
            None,
            connection.clone(),
            packet,
            self.test_context.client_notification_sender(),
        );
        request.set_session(session);
        request
    }

    pub fn connection(&self) -> Arc<Connection> {
        let id = self.next_connection_id.fetch_add(1, Ordering::Relaxed);
        let (connection, receiver) = Connection::detached(id, SocketAddr::new(Ipv4Addr::LOCALHOST.into(), 30000 + id as u16), 256);
        self.outbound_receivers.lock().unwrap().push(receiver);
        connection
    }

    pub fn add_session(&self, session: Session) {
        self.server.add_session(Arc::new(session));
    }

    pub fn add_pending_simulated(&self, client_addr: SocketAddr, account_id: u32) {
        self.server
            .sessions()
            .write()
            .unwrap()
            .add_pending_simulated(client_addr, account_id);
    }

    pub fn session(&self, account_id: u32) -> Option<Arc<Session>> {
        self.server
            .sessions()
            .try_read()
            .expect("sessions lock must be free")
            .get(account_id)
    }

    pub fn drain_responses(&self) -> Vec<Vec<u8>> {
        self.outbound_receivers
            .lock()
            .unwrap()
            .iter()
            .flat_map(|receiver| receiver.try_iter())
            .filter(|data| !data.is_empty())
            .collect()
    }

    pub fn on_state<R: Send + 'static>(&self, read: impl FnOnce(&ServerState) -> R + Send + 'static) -> R {
        self.server
            .on_game_thread(move |_, state| read(state))
            .expect("game thread answers")
    }

    pub fn queued_events(&self) -> Vec<Vec<GameEvent>> {
        std::iter::from_fn(|| self.tasks_queue.pop()).collect()
    }
}

pub fn create_test_server(repository: MockedRepository) -> TestServer {
    common::before_all();
    create_test_server_with_config(repository, GlobalConfigService::instance().config())
}

pub fn create_test_server_with_config(
    repository: MockedRepository,
    configuration: &'static configuration::configuration::Config,
) -> TestServer {
    common::before_all();
    let repository = Arc::new(repository);
    let (client_notification_sender, client_notification_receiver) = create_mpsc::<Notification>();
    let (persistence_event_sender, persistence_event_receiver) = create_mpsc::<PersistenceEvent>();
    let tasks_queue = Arc::new(TasksQueue::new());
    let movement_task_queue = Arc::new(TasksQueue::new());
    StatusService::init(GlobalConfigService::instance(), test_script_vm());
    let battle_service = || {
        BattleService::new(
            client_notification_sender.clone(),
            StatusService::instance(),
            GlobalConfigService::instance(),
            BattleResultMode::Normal,
        )
    };
    let skill_tree_service = || SkillTreeService::new(client_notification_sender.clone(), GlobalConfigService::instance());
    let server_service = ServerService::new(
        client_notification_sender.clone(),
        GlobalConfigService::instance(),
        tasks_queue.clone(),
        movement_task_queue,
        test_script_vm(),
        InventoryService::new(
            client_notification_sender.clone(),
            persistence_event_sender.clone(),
            repository.clone(),
            GlobalConfigService::instance(),
            tasks_queue.clone(),
        ),
        battle_service(),
        SkillService::new(
            client_notification_sender.clone(),
            persistence_event_sender.clone(),
            battle_service(),
            StatusService::instance(),
            GlobalConfigService::instance(),
        )
        .force_no_delay(),
        StatusService::instance(),
        ScriptService::new(
            client_notification_sender.clone(),
            GlobalConfigService::instance(),
            repository.clone(),
            tasks_queue.clone(),
            test_script_vm(),
        ),
        CharacterService::new(
            client_notification_sender.clone(),
            persistence_event_sender.clone(),
            repository.clone(),
            GlobalConfigService::instance(),
            skill_tree_service(),
            StatusService::instance(),
            tasks_queue.clone(),
        ),
        skill_tree_service(),
        ItemService::new(
            client_notification_sender.clone(),
            persistence_event_sender.clone(),
            repository.clone(),
            test_script_vm(),
            GlobalConfigService::instance(),
        ),
        ScriptSkillService::new(
            client_notification_sender.clone(),
            persistence_event_sender.clone(),
            repository.clone(),
            GlobalConfigService::instance(),
        ),
    );
    let runtime = Arc::new(Runtime::new().unwrap());
    let server = ServerBuilder::new(configuration, server_service, runtime)
        .tasks_queue(tasks_queue.clone())
        .shared_repository(repository.clone())
        .build();
    let test_context = TestContext::new(
        client_notification_sender,
        client_notification_receiver,
        persistence_event_sender,
        persistence_event_receiver,
        CountDownLatch::new(0),
    );
    TestServer {
        server: Arc::new(server),
        repository,
        tasks_queue,
        test_context,
        outbound_receivers: Mutex::new(Vec::new()),
        next_connection_id: AtomicU64::new(1),
    }
}

pub fn fov_grid_for(
    server_state: &ServerState,
    view: &crate::server::state::map_instance_view::MapInstanceView,
    instance: Option<&crate::server::model::map_instance::MapInstance>,
) -> crate::server::state::map_instance_view::FovGrid {
    let fov = GlobalConfigService::instance().config().game.player_fov;
    let mut grid = crate::server::state::map_instance_view::FovGrid::default();
    grid.rebuild(
        100,
        100,
        fov.max(1),
        crate::server::state::server::fov_items(server_state.characters(), instance, view),
        0,
    );
    grid
}

pub struct JobDriver {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl JobDriver {
    pub fn start(server: &Arc<Server>) -> Self {
        let receiver = server.take_state_jobs_receiver().expect("jobs receiver already taken");
        let stop = Arc::new(AtomicBool::new(false));
        let (ready_sender, ready_receiver) = mpsc::channel();
        let handle = {
            let server = server.clone();
            let stop = stop.clone();
            thread::spawn(move || {
                server.bind_game_thread();
                ready_sender.send(()).unwrap();
                while !stop.load(Ordering::Relaxed) {
                    if let Ok(job) = receiver.recv_timeout(Duration::from_millis(2)) {
                        server.run_state_job(job);
                    }
                }
            })
        };
        ready_receiver.recv().unwrap();
        Self {
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for JobDriver {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
