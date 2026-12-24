use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use packets::packets::Packet;
use tokio::runtime::Runtime;

use crate::server::Server;
use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::GameEvent;
use crate::server::model::events::persistence_event::PersistenceEvent;
use crate::server::model::map_item::MapItems;
use crate::server::model::request::Request;
use crate::server::model::response::Response;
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
    response_sender: SyncSender<Response>,
    response_receiver: Receiver<Response>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum HandlerOutcome {
    Completed,
    Panicked,
    TimedOut,
}

pub fn socket_pair() -> (Arc<RwLock<TcpStream>>, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server_side, _) = listener.accept().unwrap();
    (Arc::new(RwLock::new(server_side)), client)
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
    pub fn dispatch(
        &self,
        socket: &Arc<RwLock<TcpStream>>,
        make_packet: impl FnOnce() -> Box<dyn Packet> + Send + 'static,
    ) -> JoinHandle<()> {
        let server = self.server.clone();
        let socket = socket.clone();
        let response_sender = self.response_sender.clone();
        let notification_sender = self.test_context.client_notification_sender();
        thread::spawn(move || {
            let packet = make_packet();
            let packetver = GlobalConfigService::instance().packetver();
            let request = Request::new(
                GlobalConfigService::instance().config(),
                None,
                packetver,
                socket,
                packet.as_ref(),
                response_sender,
                notification_sender,
            );
            crate::server::request_handler::handle(server, request);
        })
    }

    pub fn request_with_session<'a>(
        &'a self,
        socket: &Arc<RwLock<TcpStream>>,
        packet: &'a dyn Packet,
        session: Arc<Session>,
    ) -> Request<'a, 'a> {
        let mut request = Request::new(
            GlobalConfigService::instance().config(),
            None,
            GlobalConfigService::instance().packetver(),
            socket.clone(),
            packet,
            self.response_sender.clone(),
            self.test_context.client_notification_sender(),
        );
        request.set_session(session);
        request
    }

    pub fn add_session(&self, session: Session) {
        self.server
            .state()
            .sessions()
            .write()
            .unwrap()
            .insert(session.account_id, Arc::new(session));
    }

    pub fn session(&self, account_id: u32) -> Option<Arc<Session>> {
        self.server
            .state()
            .sessions()
            .try_read()
            .expect("sessions lock must be free")
            .get(&account_id)
            .cloned()
    }

    pub fn drain_responses(&self) -> Vec<Vec<u8>> {
        self.response_receiver
            .try_iter()
            .map(|response| response.serialized_packet().clone())
            .collect()
    }

    pub fn queued_events(&self) -> Vec<Vec<GameEvent>> {
        std::iter::from_fn(|| self.tasks_queue.pop()).collect()
    }
}

pub fn create_test_server(repository: MockedRepository) -> TestServer {
    common::before_all();
    create_test_server_with_config(repository, GlobalConfigService::instance().config())
}

pub fn create_test_server_with_config(repository: MockedRepository, configuration: &'static configuration::configuration::Config) -> TestServer {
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
    let (response_sender, response_receiver) = sync_channel(64);
    TestServer {
        server: Arc::new(server),
        repository,
        tasks_queue,
        test_context,
        response_sender,
        response_receiver,
    }
}
