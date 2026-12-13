use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle, ThreadId};
use std::time::{Duration, Instant};

use packets::packets::{Packet, PacketCzContactNpc, PacketCzPlayerChat, PacketCzReqName, PacketCzRequestMove, PacketCzRestart};

use crate::server::model::events::client_notification::{AreaNotification, AreaNotificationRangeType};
use crate::server::model::events::game_event::{GameEvent, LoopBarrier, NewCharacter};
use crate::server::model::events::persistence_event::PersistenceEvent;
use crate::server::model::movement::Movable;
use crate::server::model::request::Request;
use crate::server::model::session::Session;
use crate::server::request_handler::action::npc::handle_contact_npc;
use crate::server::request_handler::char::{enter_server_after_pending_leave, handle_restart};
use crate::server::request_handler::chat::handle_chat;
use crate::server::request_handler::map::handle_map_item_name;
use crate::server::request_handler::movement::handle_char_move;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::state::character::Character;
use crate::server::state::character_directory::CharacterDirectory;
use crate::server::{PLAYER_FOV, Server};
use crate::tests::common::character_helper::create_character;
use crate::tests::world_loop_test::{SavingServer, saving_server, saving_server_with};
use crate::util::packet::NotificationBuffers;

const MAP: &str = "prontera";

fn char_at(char_id: u32, map: &str, instance: u8, x: u16, y: u16) -> Character {
    let mut character = create_character();
    character.char_id = char_id;
    character.account_id = char_id + 1_000_000;
    character.name = format!("char{char_id}");
    character.set_current_map(map.to_string(), instance);
    character.x = x;
    character.y = y;
    character
}

fn sorted(mut ids: Vec<u32>) -> Vec<u32> {
    ids.sort_unstable();
    ids
}

fn session_of(char_id: u32) -> Arc<Session> {
    Arc::new(Session {
        char_server_socket: None,
        map_server_socket: None,
        char_connection_id: None,
        map_connection_id: None,
        account_id: char_id + 1_000_000,
        auth_code: 0,
        user_level: 0,
        group_id: 0,
        char_id: Some(char_id),
        packetver: GlobalConfigService::instance().packetver(),
        is_simulated: false,
        start_map_index: None,
        handoff_started_at: None,
        script_handler_channel_sender: Mutex::new(None),
    })
}

fn loopback_socket() -> Arc<RwLock<TcpStream>> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    std::mem::forget(listener.accept().unwrap());
    Arc::new(RwLock::new(client))
}

fn with_request<R>(server: &Server, packet: &dyn Packet, char_id: u32, handler: impl FnOnce(Request) -> R) -> R {
    let (response_sender, _responses) = sync_channel(16);
    let (notification_sender, _notifications) = sync_channel(16);
    let mut request = Request::new(
        server.configuration,
        None,
        1,
        GlobalConfigService::instance().packetver(),
        loopback_socket(),
        packet,
        response_sender,
        notification_sender,
    );
    request.set_session(session_of(char_id));
    handler(request)
}

fn with_request_reply(server: &Server, packet: &dyn Packet, char_id: u32, handler: impl FnOnce(Request)) -> Vec<Vec<u8>> {
    let (response_sender, responses) = sync_channel(16);
    let (notification_sender, _notifications) = sync_channel(16);
    let mut request = Request::new(
        server.configuration,
        None,
        1,
        GlobalConfigService::instance().packetver(),
        loopback_socket(),
        packet,
        response_sender,
        notification_sender,
    );
    request.set_session(session_of(char_id));
    handler(request);
    responses.try_iter().map(|response| response.serialized_packet().clone()).collect()
}

struct RunningLoop {
    server: Arc<Server>,
    handle: Option<JoinHandle<()>>,
    thread_id: ThreadId,
}

impl RunningLoop {
    fn start(context: &SavingServer) -> Self {
        Self::start_with(context, context.persistence_sender.clone())
    }

    fn start_with(context: &SavingServer, persistence: SyncSender<PersistenceEvent>) -> Self {
        let server = context.server.clone();
        let (loop_server, notifications) = (context.server.clone(), context.notification_sender.clone());
        let handle = thread::Builder::new()
            .name("test_world_loop".to_string())
            .spawn(move || Server::world_loop(loop_server, notifications, persistence))
            .unwrap();
        let started = Instant::now();
        while !server.state_owner_claimed() {
            assert!(started.elapsed() < Duration::from_secs(5), "world loop never claimed the state");
            thread::sleep(Duration::from_millis(1));
        }
        let thread_id = handle.thread().id();
        Self {
            server,
            handle: Some(handle),
            thread_id,
        }
    }

    fn stop(&mut self) {
        self.server.mark_shutting_down();
        if let Some(handle) = self.handle.take() {
            handle.join().expect("the world loop panicked");
        }
    }
}

impl Drop for RunningLoop {
    fn drop(&mut self) {
        self.server.mark_shutting_down();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Persisted {
    Save(Vec<u32>),
    Flush,
    Shutdown,
}

fn recording_persistence() -> (SyncSender<PersistenceEvent>, Arc<Mutex<Vec<Persisted>>>) {
    let (sender, receiver) = sync_channel::<PersistenceEvent>(1024);
    let log = Arc::new(Mutex::new(Vec::new()));
    let recorded = log.clone();
    thread::spawn(move || {
        while let Ok(event) = receiver.recv() {
            match event {
                PersistenceEvent::SaveCharacters(snapshots) => recorded.lock().unwrap().push(Persisted::Save(sorted(
                    snapshots.iter().map(|snapshot| snapshot.char_id).collect(),
                ))),
                PersistenceEvent::Flush(flush) => {
                    recorded.lock().unwrap().push(Persisted::Flush);
                    flush.acknowledge();
                }
                PersistenceEvent::Shutdown => recorded.lock().unwrap().push(Persisted::Shutdown),
                _ => {}
            }
        }
    });
    (sender, log)
}

fn loaded_char(char_id: u32) -> Character {
    let mut character = char_at(char_id, MAP, 0, 1, 1);
    character.loaded_from_client_side = true;
    character
}

mod directory {
    use super::*;

    #[test]
    fn s4_dir_fov_filters_map_instance() {
        let characters = [
            char_at(1, MAP, 0, 100, 100),
            char_at(2, MAP, 0, 105, 100),
            char_at(3, MAP, 1, 105, 100),
        ];
        let directory = CharacterDirectory::build(characters.iter());

        let found = directory.players_in_fov(MAP, 0, 100, 100, PLAYER_FOV, None);

        assert_eq!(sorted(found), vec![1, 2]);
    }

    #[test]
    fn s4_dir_fov_radius_boundary_across_cells() {
        let characters = [
            char_at(1, MAP, 0, 119 + PLAYER_FOV, 100),
            char_at(2, MAP, 0, 119 + PLAYER_FOV + 1, 100),
        ];
        let directory = CharacterDirectory::build(characters.iter());

        let found = directory.players_in_fov(MAP, 0, 119, 100, PLAYER_FOV, None);

        assert_eq!(found, vec![1]);
    }

    #[test]
    fn s4_dir_fov_excludes_source() {
        let characters = [char_at(1, MAP, 0, 100, 100), char_at(2, MAP, 0, 101, 100)];
        let directory = CharacterDirectory::build(characters.iter());

        let found = directory.players_in_fov(MAP, 0, 100, 100, PLAYER_FOV, Some(1));

        assert_eq!(found, vec![2]);
    }

    #[test]
    fn s4_dir_players_on_map() {
        let characters = [
            char_at(1, MAP, 0, 10, 10),
            char_at(2, MAP, 0, 200, 200),
            char_at(3, "geffen", 0, 10, 10),
        ];
        let directory = CharacterDirectory::build(characters.iter());

        assert_eq!(sorted(directory.players_on_map(MAP, 0)), vec![1, 2]);
        assert_eq!(directory.players_on_map(MAP, 1), Vec::<u32>::new());
    }

    #[test]
    fn s4_dir_unknown_char_is_none() {
        let directory = CharacterDirectory::default();

        assert_eq!(directory.get(404), None);
        assert!(directory.players_in_fov(MAP, 0, 1, 1, PLAYER_FOV, None).is_empty());
        assert!(directory.players_on_map(MAP, 0).is_empty());
    }

    #[test]
    fn s4_dir_published_after_iteration() {
        let context = saving_server();
        context.server.state_mut().insert_character(char_at(7, MAP, 0, 100, 100));
        context.server.state_mut().characters_mut().get_mut(&7).unwrap().x = 130;
        let (notification_sender, _notifications) = sync_channel(16);
        let (persistence_sender, _persistence_events) = sync_channel(16);

        Server::world_loop_iteration(
            &context.server,
            0,
            &mut crate::server::game_loop::WorldClock::default(),
            &notification_sender,
            &persistence_sender,
        );

        let view = context.server.character_directory().get(7).cloned().expect("published");
        assert_eq!((view.x, view.y, view.map_name.as_str()), (130, 100, MAP));
    }
}

mod notify {
    use super::*;

    fn area(range_type: AreaNotificationRangeType) -> AreaNotification {
        AreaNotification::new(MAP.to_string(), 0, range_type, vec![0x7F, 0x00, 1, 2])
    }

    fn buffered_sessions(buffers: &NotificationBuffers) -> Vec<u32> {
        sorted(buffers.char_ids())
    }

    #[test]
    fn s4_notify_fov_fanout_uses_directory() {
        let characters = [
            char_at(1, MAP, 0, 100, 100),
            char_at(2, MAP, 0, 110, 100),
            char_at(3, MAP, 0, 100 + PLAYER_FOV + 5, 100),
        ];
        let directory = CharacterDirectory::build(characters.iter());
        let mut buffers = NotificationBuffers::default();

        Server::buffer_area_notification(
            &directory,
            &area(AreaNotificationRangeType::Fov {
                x: 100,
                y: 100,
                exclude_id: None,
            }),
            &mut buffers,
            &mut |_, _| {},
        );

        assert_eq!(buffered_sessions(&buffers), vec![1, 2]);
    }

    #[test]
    fn s4_notify_map_fanout() {
        let characters = [
            char_at(1, MAP, 0, 10, 10),
            char_at(2, MAP, 0, 250, 250),
            char_at(3, MAP, 1, 10, 10),
            char_at(4, "geffen", 0, 10, 10),
        ];
        let directory = CharacterDirectory::build(characters.iter());
        let mut buffers = NotificationBuffers::default();

        Server::buffer_area_notification(&directory, &area(AreaNotificationRangeType::Map), &mut buffers, &mut |_, _| {});

        assert_eq!(buffered_sessions(&buffers), vec![1, 2]);
    }
}

mod query {
    use super::*;
    use crate::server::STATE_QUERY_TIMEOUT;

    #[test]
    fn s4_query_inline_when_unclaimed() {
        let context = saving_server();
        context.server.state_mut().insert_character(char_at(5, MAP, 0, 1, 1));

        let found = context.server.query_state(STATE_QUERY_TIMEOUT, |state| state.characters().len());

        assert_eq!(found, Some(1));
    }

    #[test]
    fn s4_query_inline_on_owner() {
        let context = saving_server();
        context.server.claim_state_owner();

        let found = context.server.query_state(Duration::from_millis(200), |_| 42);

        assert_eq!(found, Some(42));
    }
}

mod invariants {
    use super::*;
    use crate::server::STATE_QUERY_TIMEOUT;

    #[test]
    fn s4_query_runs_on_owner_thread() {
        let context = saving_server();
        let running = RunningLoop::start(&context);

        let queried = context.server.query_state(STATE_QUERY_TIMEOUT, |_| thread::current().id());

        assert_eq!(queried, Some(running.thread_id));
    }
}

mod ordering {
    use super::*;
    use crate::server::STATE_QUERY_TIMEOUT;
    use crate::server::model::events::game_event::GameEvent;

    #[test]
    fn s4_query_sees_prior_events() {
        let context = saving_server();
        context.server.state_mut().insert_character(char_at(9, MAP, 0, 1, 1));
        let running = RunningLoop::start(&context);

        context.server.add_to_next_tick(GameEvent::CharacterUpdateSpeed(9, 77));
        let speed = context.server.query_state(STATE_QUERY_TIMEOUT, |state| {
            state.get_character(9).map(|character| character.status.speed())
        });

        assert_eq!(speed, Some(Some(77)));
        drop(running);
    }
}

mod liveness {
    use std::sync::mpsc::{channel, sync_channel};

    use super::*;
    use crate::server::STATE_QUERY_TIMEOUT;

    const PROMPT: Duration = Duration::from_millis(100);

    #[test]
    fn s4_query_returns_none_after_loop_stop() {
        let context = saving_server();
        let mut running = RunningLoop::start(&context);
        running.stop();

        let started = Instant::now();
        let result = context.server.query_state(STATE_QUERY_TIMEOUT, |_| 1);

        assert_eq!(result, None);
        assert!(started.elapsed() < PROMPT, "took {:?}", started.elapsed());
    }

    #[test]
    fn s4_query_pending_dropped_on_loop_stop() {
        let context = saving_server();
        let mut running = RunningLoop::start(&context);
        let (entered_sender, entered) = sync_channel(1);
        let (release_sender, release) = channel::<()>();
        let blocker = {
            let server = context.server.clone();
            thread::spawn(move || {
                server.query_state(STATE_QUERY_TIMEOUT, move |_| {
                    entered_sender.send(()).unwrap();
                    let _ = release.recv_timeout(Duration::from_secs(5));
                })
            })
        };
        entered
            .recv_timeout(Duration::from_secs(5))
            .expect("the loop never ran the blocking query");
        let (result_sender, result) = sync_channel(1);
        let waiter = {
            let server = context.server.clone();
            thread::spawn(move || {
                let started = Instant::now();
                let found = server.query_state(Duration::from_secs(5), |_| 1);
                result_sender.send((found, started.elapsed())).unwrap();
            })
        };
        thread::sleep(Duration::from_millis(100));

        context.server.mark_shutting_down();
        release_sender.send(()).unwrap();
        let (found, _) = result
            .recv_timeout(Duration::from_secs(1))
            .expect("the pending query was never released");
        running.stop();

        assert_eq!(found, None);
        blocker.join().unwrap();
        waiter.join().unwrap();
    }
}

mod handler {
    use super::*;

    #[test]
    fn s4_handler_chat_unknown_char_noop() {
        let context = saving_server();
        let mut packet = PacketCzPlayerChat::new(GlobalConfigService::instance().packetver());
        packet.msg = "ghost : @inspect".to_string();

        with_request(&context.server, &packet, 404, |request| handle_chat(&context.server, request));
    }

    #[test]
    fn s4_handler_recording_unknown_char_noop() {
        let context = saving_server();

        context.server.start_recording_session(404);
        context.server.stop_recording_session(404);

        assert!(!context.server.is_recording_session(404));
    }
}

fn new_character(char_id: u32) -> NewCharacter {
    NewCharacter {
        name: format!("char{char_id}"),
        char_id,
        account_id: char_id + 1_000_000,
        status: create_character().status,
        x: 10,
        y: 10,
        dir: 0,
        map_name: MAP.to_string(),
        sex: 1,
        hotkeys: vec![],
        inventory: vec![],
        temporary_bonuses: Default::default(),
    }
}

mod ghost {
    use super::*;
    use crate::server::STATE_QUERY_TIMEOUT;

    #[test]
    fn s4_ghost_prepare_enter_saves_old_char_first() {
        let (sender, log) = recording_persistence();
        let context = saving_server_with(sender.clone());
        context.server.state_mut().insert_character(loaded_char(10));
        let _running = RunningLoop::start_with(&context, sender);
        let seen_by_load = Arc::new(Mutex::new(None));

        let entered = {
            let (log, seen_by_load) = (log.clone(), seen_by_load.clone());
            enter_server_after_pending_leave(&context.server, 1_000_010, Duration::from_secs(5), move || {
                *seen_by_load.lock().unwrap() = Some(log.lock().unwrap().clone());
                new_character(11)
            })
        };

        assert!(entered);
        assert_eq!(
            *seen_by_load.lock().unwrap(),
            Some(vec![Persisted::Save(vec![10]), Persisted::Flush]),
            "the old character was not saved and flushed before the new one was loaded"
        );
        let remaining = context.server.query_state(STATE_QUERY_TIMEOUT, |state| {
            sorted(state.characters().keys().copied().collect())
        });
        assert_eq!(remaining, Some(vec![11]));
    }

    #[test]
    fn s4_ghost_prepare_enter_noop() {
        let (sender, log) = recording_persistence();
        let context = saving_server_with(sender.clone());
        context.server.state_mut().insert_character(loaded_char(10));
        let (barrier, passed) = LoopBarrier::new();
        context.server.add_to_next_tick(GameEvent::PrepareEnter {
            account_id: 4_000_000,
            barrier,
        });

        crate::server::Server::game_loop_iteration(&context.server, 0);

        assert!(
            passed.recv_timeout(Duration::from_millis(500)).is_ok(),
            "the barrier was never released"
        );
        assert!(context.server.state().get_character(10).is_some());
        thread::sleep(Duration::from_millis(50));
        drop(sender);
        assert!(log.lock().unwrap().is_empty());
    }
}

mod locks {
    use super::*;
    use crate::server::STATE_QUERY_TIMEOUT;

    #[test]
    fn s4_handler_restart_no_lock_held_during_query() {
        let context = saving_server();
        context.server.state_mut().insert_character(char_at(7, MAP, 0, 1, 1));
        context.server.state().add_session(1_000_007, session_of(7));
        let _running = RunningLoop::start(&context);
        let (entered_sender, entered) = sync_channel(1);
        let (release_sender, release) = channel::<()>();
        let blocker = {
            let server = context.server.clone();
            thread::spawn(move || {
                server.query_state(STATE_QUERY_TIMEOUT, move |_| {
                    entered_sender.send(()).unwrap();
                    let _ = release.recv_timeout(Duration::from_secs(5));
                })
            })
        };
        entered
            .recv_timeout(Duration::from_secs(5))
            .expect("the loop never ran the blocking query");

        let (done_sender, done) = sync_channel(1);
        let restart = {
            let server = context.server.clone();
            thread::spawn(move || {
                let packet = PacketCzRestart::new(GlobalConfigService::instance().packetver());
                with_request(&server, &packet, 7, |request| handle_restart(&server, request));
                done_sender.send(()).unwrap();
            })
        };
        thread::sleep(Duration::from_millis(100));

        assert!(done.try_recv().is_err(), "restart finished without querying the loop");
        assert!(
            context.server.state().sessions().try_write().is_ok(),
            "restart holds the sessions lock while waiting for the loop"
        );
        release_sender.send(()).unwrap();
        done.recv_timeout(Duration::from_secs(3)).expect("restart never completed");
        restart.join().unwrap();
        blocker.join().unwrap();
    }
}

mod guard {
    use super::*;

    #[test]
    fn s4_guard_off_loop_character_read_panics() {
        let context = saving_server();
        context.server.state_mut().insert_character(char_at(1, MAP, 0, 1, 1));
        let _running = RunningLoop::start(&context);

        let server = context.server.clone();
        let result = thread::spawn(move || {
            server.state().get_character(1).map(|character| character.char_id);
        })
        .join();

        let payload = result.expect_err("the off-loop read did not panic");
        let message = payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|message| message.to_string()))
            .expect("panic payload should be a message");
        assert!(message.contains("off its owner thread"), "{message}");
    }
}

mod shutdown {
    use super::*;

    #[test]
    fn s4_shutdown_loop_saves_before_flush() {
        let (sender, log) = recording_persistence();
        let context = saving_server_with(sender.clone());
        for char_id in [1, 2, 3] {
            context.server.state_mut().insert_character(loaded_char(char_id));
        }
        let _running = RunningLoop::start_with(&context, sender);

        context.server.runtime().block_on(context.server.shutdown());

        assert_eq!(*log.lock().unwrap(), vec![Persisted::Save(vec![1, 2, 3]), Persisted::Flush]);
    }

    #[test]
    fn s4_shutdown_reads_no_state_off_loop() {
        let (sender, log) = recording_persistence();
        let context = saving_server_with(sender.clone());
        for char_id in [1, 2, 3] {
            context.server.state_mut().insert_character(loaded_char(char_id));
        }
        let _running = RunningLoop::start_with(&context, sender);

        let server = context.server.clone();
        let result = thread::spawn(move || {
            server.runtime().block_on(server.shutdown_with_timeout(Duration::from_secs(5)));
        })
        .join();

        assert!(result.is_ok(), "shutdown read state off the loop thread");
        assert!(!context.server.is_alive());
        let saves: Vec<_> = log
            .lock()
            .unwrap()
            .iter()
            .filter(|seen| matches!(seen, Persisted::Save(_)))
            .cloned()
            .collect();
        assert_eq!(saves, vec![Persisted::Save(vec![1, 2, 3])]);
    }

    #[test]
    fn s4_shutdown_loop_stuck_times_out() {
        let context = saving_server();
        context.server.state_mut().insert_character(char_at(1, MAP, 0, 1, 1));

        context
            .server
            .runtime()
            .block_on(context.server.shutdown_with_timeout(Duration::from_millis(200)));

        assert!(!context.server.is_alive());
    }
}

mod close {
    use super::*;
    use crate::server::connection::handle_connection_closed;

    #[test]
    fn s4_close_after_loop_stop() {
        let context = saving_server();
        context.server.state_mut().insert_character(char_at(7, MAP, 0, 1, 1));
        context.server.mark_loop_stopped();
        context.server.state().add_session(1_000_007, session_with_map_connection(7, 99));
        context.server.state().bind_connection(99, 1_000_007);

        handle_connection_closed(&context.server, 99);

        assert!(context.server.state().sessions().read().unwrap().is_empty());
        assert!(context.tasks_queue.pop().is_none_or(|events| events.is_empty()));
    }

    fn session_with_map_connection(char_id: u32, connection_id: u64) -> Arc<Session> {
        Arc::new(Session {
            map_connection_id: Some(connection_id),
            ..Arc::try_unwrap(session_of(char_id)).ok().expect("unique session")
        })
    }
}

const OPEN_MAP: &str = "empty";

fn open_map_instance(context: &SavingServer) {
    let instance = crate::tests::common::map_instance_helper::create_empty_map_instance(
        context.notification_sender.clone(),
        Arc::new(crate::server::model::tasks_queue::TasksQueue::new()),
    );
    instance.publish_view();
    context
        .server
        .state_mut()
        .map_instances_mut()
        .insert(OPEN_MAP.to_string(), vec![Arc::new(instance)]);
}

fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let started = Instant::now();
    while !condition() {
        assert!(started.elapsed() < Duration::from_secs(5), "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn running_with_player(char_id: u32) -> (SavingServer, RunningLoop) {
    let context = saving_server();
    open_map_instance(&context);
    let mut character = char_at(char_id, OPEN_MAP, 0, 10, 10);
    character.loaded_from_client_side = true;
    context.server.state_mut().insert_character(character);
    let running = RunningLoop::start(&context);
    let server = context.server.clone();
    wait_until("the character directory", move || {
        server.character_directory().get(char_id).is_some()
    });
    (context, running)
}

mod handlers_on_loop {
    use super::*;
    use crate::server::STATE_QUERY_TIMEOUT;

    #[test]
    fn s4_handler_chat_uses_directory() {
        let (context, _running) = running_with_player(1);
        let mut packet = PacketCzPlayerChat::new(GlobalConfigService::instance().packetver());
        packet.msg = "char1 : @inspect".to_string();

        with_request(&context.server, &packet, 1, |request| handle_chat(&context.server, request));
    }

    #[test]
    fn s4_handler_move_via_query() {
        let (context, _running) = running_with_player(1);
        let mut packet = PacketCzRequestMove::new(GlobalConfigService::instance().packetver());
        packet.dest_raw = [5, 0, 0xA0];

        with_request(&context.server, &packet, 1, |request| {
            handle_char_move(&context.server, request)
        });

        let server = context.server.clone();
        wait_until("the character to start moving", move || {
            server
                .query_state(STATE_QUERY_TIMEOUT, |state| {
                    state.get_character(1).is_some_and(|character| character.is_moving())
                })
                .unwrap_or(false)
        });
    }

    #[test]
    fn s4_handler_contact_npc_via_query() {
        let (context, _running) = running_with_player(1);
        let mut packet = PacketCzContactNpc::new(GlobalConfigService::instance().packetver());
        packet.naid = 404_404;

        with_request(&context.server, &packet, 1, |request| {
            handle_contact_npc(context.server.clone(), request)
        });
    }

    #[test]
    fn s4_handler_name_request_via_query() {
        let (context, _running) = running_with_player(1);
        let mut packet = PacketCzReqName::new(GlobalConfigService::instance().packetver());
        packet.aid = 1_000_001;

        let reply = with_request_reply(&context.server, &packet, 1, |request| {
            handle_map_item_name(&context.server, request)
        });

        assert_eq!(reply.len(), 1, "expected one name reply");
        assert!(!reply[0].is_empty());
    }

    #[test]
    fn s4_handler_script_reads_via_query() {
        let (context, _running) = running_with_player(1);

        let known = context.server.with_character(1, |character| character.name.clone());
        let unknown = context.server.with_character(404, |character| character.name.clone());
        let on_loop = context.server.with_character(1, |_| thread::current().name().map(str::to_string));

        assert_eq!(known, Some("char1".to_string()));
        assert_eq!(unknown, None);
        assert_eq!(on_loop, Some(Some("test_world_loop".to_string())));
    }
}

mod close_on_loop {
    use super::*;
    use crate::server::STATE_QUERY_TIMEOUT;
    use crate::server::connection::handle_connection_closed;

    #[test]
    fn s4_close_leave_events_via_query() {
        let (context, _running) = running_with_player(7);
        let session = Arc::new(Session {
            map_connection_id: Some(99),
            ..Arc::try_unwrap(session_of(7)).ok().expect("unique session")
        });
        context.server.state().add_session(1_000_007, session);
        context.server.state().bind_connection(99, 1_000_007);

        let server = context.server.clone();
        thread::spawn(move || handle_connection_closed(&server, 99)).join().unwrap();

        let server = context.server.clone();
        wait_until("the character to leave", move || {
            server
                .query_state(STATE_QUERY_TIMEOUT, |state| state.get_character(7).is_none())
                .unwrap_or(false)
        });
        assert!(context.server.state().sessions().read().unwrap().is_empty());
    }
}

mod stress {
    use super::*;
    use crate::server::STATE_QUERY_TIMEOUT;

    const STABLE_CHARS: u32 = 20;
    const CHURN_BASE: u32 = 100;
    const DIRECTORY_WAIT: Duration = Duration::from_secs(5);

    fn open_map_character(char_id: u32) -> NewCharacter {
        NewCharacter {
            map_name: OPEN_MAP.to_string(),
            ..new_character(char_id)
        }
    }

    fn present(server: &Server, char_id: u32) -> bool {
        server
            .query_state(STATE_QUERY_TIMEOUT, move |state| state.get_character(char_id).is_some())
            .expect("the loop stopped during the stress run")
    }

    fn wait_directory(server: &Server, what: &str, mut condition: impl FnMut(&CharacterDirectory) -> bool) {
        let started = Instant::now();
        while !condition(&server.character_directory()) {
            assert!(started.elapsed() < DIRECTORY_WAIT, "directory never showed: {what}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn query_and_read_directory(server: Arc<Server>, worker: u32, deadline: Instant) -> u32 {
        let mut rounds = 0u32;
        while Instant::now() < deadline {
            let char_id = 1 + (rounds + worker) % STABLE_CHARS;
            let found = server
                .query_state(STATE_QUERY_TIMEOUT, move |state| {
                    state.get_character(char_id).map(|c| c.char_id)
                })
                .expect("the loop stopped during the stress run");
            assert_eq!(found, Some(char_id));
            let directory = server.character_directory();
            assert!(directory.get(char_id).is_none_or(|view| view.char_id == char_id));
            assert!(directory.players_on_map(OPEN_MAP, 0).len() <= (STABLE_CHARS + 4) as usize);
            assert_eq!(server.with_character(char_id, |c| c.char_id), Some(char_id));
            server.add_to_next_tick(GameEvent::CharacterLoadedFromClientSide(char_id));
            rounds += 1;
        }
        rounds
    }

    fn enter_and_leave(server: Arc<Server>, worker: u32, deadline: Instant) -> u32 {
        let char_id = CHURN_BASE + worker;
        let mut rounds = 0u32;
        while Instant::now() < deadline {
            let entered = enter_server_after_pending_leave(&server, char_id + 1_000_000, Duration::from_secs(5), || {
                open_map_character(char_id)
            });
            assert!(entered, "char {char_id} could not enter on round {rounds}");
            assert!(present(&server, char_id));
            wait_directory(&server, "the entered character", |directory| {
                directory.get(char_id).is_some_and(|view| view.char_id == char_id)
            });
            if rounds % 2 == 0 {
                server.add_to_next_tick(GameEvent::CharacterLeaveGame((char_id, 0)));
                let started = Instant::now();
                while present(&server, char_id) {
                    assert!(started.elapsed() < DIRECTORY_WAIT, "char {char_id} never left the state");
                    thread::sleep(Duration::from_millis(2));
                }
                wait_directory(&server, "the left character to disappear", |directory| {
                    directory.get(char_id).is_none()
                });
            }
            rounds += 1;
        }
        rounds
    }

    fn move_and_notify(server: Arc<Server>, worker: u32, deadline: Instant) -> u32 {
        let mut rounds = 0u32;
        while Instant::now() < deadline {
            let char_id = 1 + (rounds + worker * 7) % STABLE_CHARS;
            let mut packet = PacketCzRequestMove::new(GlobalConfigService::instance().packetver());
            packet.dest_raw = [5, 0, 0xA0];
            with_request(&server, &packet, char_id, |request| handle_char_move(&server, request));

            let directory = server.character_directory();
            let mut buffers = NotificationBuffers::default();
            Server::buffer_area_notification(
                &directory,
                &AreaNotification::new(OPEN_MAP.to_string(), 0, AreaNotificationRangeType::Map, vec![0x7F, 0x00, 1, 2]),
                &mut buffers,
                &mut |_, _| {},
            );
            let on_map: Vec<u32> = buffers.char_ids();
            assert!(
                (1..=STABLE_CHARS).all(|stable| on_map.contains(&stable)),
                "a character that never left is missing from the Map fan-out: {on_map:?}"
            );
            assert!(
                on_map
                    .iter()
                    .all(|id| (1..=STABLE_CHARS).contains(id) || (CHURN_BASE..CHURN_BASE + 2).contains(id))
            );

            let mut fov_buffers = NotificationBuffers::default();
            Server::buffer_area_notification(
                &directory,
                &AreaNotification::new(
                    OPEN_MAP.to_string(),
                    0,
                    AreaNotificationRangeType::Fov {
                        x: 20,
                        y: 10,
                        exclude_id: Some(char_id),
                    },
                    vec![0x7F, 0x00, 1, 2],
                ),
                &mut fov_buffers,
                &mut |_, _| {},
            );
            let fov_ids = fov_buffers.char_ids();
            assert!(fov_ids.iter().all(|id| *id != char_id));
            assert!(fov_ids.iter().all(|id| on_map.contains(id)));
            rounds += 1;
            thread::sleep(Duration::from_millis(20));
        }
        rounds
    }

    #[test]
    fn s4_stress_concurrent_state_access() {
        let context = saving_server();
        open_map_instance(&context);
        for char_id in 1..=STABLE_CHARS {
            let mut character = char_at(char_id, OPEN_MAP, 0, 10 + char_id as u16, 10);
            character.loaded_from_client_side = true;
            context.server.state_mut().insert_character(character);
        }
        let running = RunningLoop::start(&context);
        let deadline = Instant::now() + Duration::from_secs(2);
        let started = Instant::now();

        let mut workers: Vec<JoinHandle<u32>> = Vec::new();
        for worker in 0..4 {
            let server = context.server.clone();
            workers.push(thread::spawn(move || query_and_read_directory(server, worker, deadline)));
        }
        for worker in 0..2 {
            let server = context.server.clone();
            workers.push(thread::spawn(move || enter_and_leave(server, worker, deadline)));
        }
        for worker in 0..2 {
            let server = context.server.clone();
            workers.push(thread::spawn(move || move_and_notify(server, worker, deadline)));
        }
        let rounds: Vec<u32> = workers.into_iter().map(|worker| worker.join().expect("worker panicked")).collect();

        assert!(rounds.iter().all(|&round| round > 0), "a worker made no progress: {rounds:?}");
        drop(running);
        assert!(started.elapsed() < Duration::from_secs(10), "took {:?}", started.elapsed());
    }
}

mod guard_sessions {
    use super::*;

    #[test]
    fn s4_guard_session_access_allowed() {
        let (context, _running) = running_with_player(1);

        let server = context.server.clone();
        thread::spawn(move || {
            server.state().add_session(1_000_001, session_of(1));
            assert!(server.state().sessions().read().unwrap().contains_key(&1_000_001));
            assert_eq!(server.state().get_session(1_000_001).char_id, Some(1));
            server.state().remove_session(1_000_001);
        })
        .join()
        .expect("session access panicked off the loop thread");
    }
}

mod shutdown_instances {
    use super::*;

    #[test]
    fn s4_shutdown_stops_map_instances() {
        let (context, _running) = running_with_player(1);
        let instance = context.server.query_state(Duration::from_secs(2), |state| {
            state.get_map_instance(&OPEN_MAP.to_string(), 0).unwrap()
        });
        let instance = instance.expect("loop did not answer");
        assert!(instance.is_alive());

        context.server.runtime().block_on(context.server.shutdown());

        assert!(!instance.is_alive());
    }
}
