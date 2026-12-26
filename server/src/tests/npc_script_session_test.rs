#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, RwLock, mpsc as std_mpsc};
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    use packets::packets::{Packet, PacketZcOpenEditDlg, PacketZcSayDialog, PacketZcWaitDialog};
    use rathena_script_lang_interpreter::lang::compiler::{Compiler, DebugFlag};
    use rathena_script_lang_interpreter::lang::vm::Vm;
    use tokio::sync::mpsc as tokio_mpsc;

    use crate::server::model::session::Session;
    use crate::server::request_handler::action::npc::{ContactRejection, check_contact, send_to_script, spawn_script};
    use crate::server::request_handler::char::schedule_leave_game;
    use crate::server::script::PlayerInteractionScriptHandler;
    use crate::server::script::PlayerScriptHandler;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::tests::common::mocked_repository::MockedRepository;
    use crate::tests::common::server_helper::{HandlerOutcome, TestServer, create_test_server, join_within};
    use crate::tests::common::test_script_vm;

    const ACCOUNT_ID: u32 = 2_000_167;
    const CHAR_ID: u32 = 150_167;
    const WAIT: Duration = Duration::from_secs(3);

    fn server_with_session() -> (TestServer, Arc<Session>) {
        let server = create_test_server(MockedRepository::default());
        PlayerScriptHandler::init(GlobalConfigService::instance(), server.server.clone());
        server.add_session(Session::create_empty(ACCOUNT_ID, 0, 0, 0).recreate_with_character(CHAR_ID));
        let session = server.session(ACCOUNT_ID).unwrap();
        (server, session)
    }

    fn run_script(server: &TestServer, source: &'static str, rx: tokio_mpsc::Receiver<Vec<u8>>, timeout: Duration) -> JoinHandle<()> {
        let notifications = server.test_context.client_notification_sender();
        let server = server.server.clone();
        thread::spawn(move || {
            let class = Compiler::compile_script(
                "npc_session_test".to_string(),
                source,
                &file_paths::at_str("..", file_paths::script::NATIVE_FUNCTIONS),
                DebugFlag::None.value(),
            )
            .unwrap()
            .pop()
            .unwrap();
            let handler = PlayerInteractionScriptHandler::new(
                notifications,
                server.clone(),
                RwLock::new(rx),
                Arc::new(tokio::runtime::Runtime::new().unwrap()),
                GlobalConfigService::instance(),
                timeout,
            );
            let _ = Vm::repl(test_script_vm(), &class, Box::new(&handler), vec![1, CHAR_ID, ACCOUNT_ID]);
        })
    }

    fn sent_count(server: &TestServer, packet_id: u16) -> usize {
        server.test_context.get_sent_packet(vec![packet_id]).len()
    }

    fn wait_for_packet(server: &TestServer, packet_id: u16) {
        let deadline = Instant::now() + WAIT;
        while sent_count(server, packet_id) == 0 {
            assert!(Instant::now() < deadline, "packet {packet_id:#x} never sent");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn leave_game_ends_waiting_script() {
        // Given
        let (server, session) = server_with_session();
        let (tx, mut rx) = tokio_mpsc::channel::<Vec<u8>>(1);
        assert!(session.try_begin_script(tx));
        let (done_tx, done_rx) = std_mpsc::channel();
        let waiting = thread::spawn(move || {
            let answer = rx.blocking_recv();
            done_tx.send(answer).unwrap();
        });
        // When
        schedule_leave_game(&server.server, &session, 0);
        // Then
        let answer = done_rx.recv_timeout(Duration::from_millis(500)).expect("script thread still waiting after leaving the game");
        assert_eq!(answer, None);
        waiting.join().unwrap();
    }

    #[test]
    fn script_thread_does_not_hold_session() {
        // Given
        let (_server, session) = server_with_session();
        let before = Arc::strong_count(&session);
        let (started_tx, started_rx) = std_mpsc::channel();
        // When
        assert!(spawn_script(&session, move |mut rx| {
            started_tx.send(()).unwrap();
            let _ = rx.blocking_recv();
        }));
        started_rx.recv_timeout(WAIT).unwrap();
        // Then
        assert_eq!(Arc::strong_count(&session), before);
        session.end_script();
    }

    #[test]
    fn second_contact_while_talking_rejected() {
        // Given
        let (_server, session) = server_with_session();
        let started = Arc::new(AtomicUsize::new(0));
        let (release_tx, release_rx) = std_mpsc::channel::<()>();
        let first_started = started.clone();
        assert!(spawn_script(&session, move |mut rx| {
            first_started.fetch_add(1, Ordering::SeqCst);
            release_rx.recv_timeout(WAIT).unwrap();
            let _ = rx.try_recv();
        }));
        let deadline = Instant::now() + WAIT;
        while started.load(Ordering::SeqCst) == 0 {
            assert!(Instant::now() < deadline, "first script never started");
            thread::sleep(Duration::from_millis(5));
        }
        // When
        let second_started = started.clone();
        let second_accepted = spawn_script(&session, move |_rx| {
            second_started.fetch_add(1, Ordering::SeqCst);
        });
        // Then
        assert!(!second_accepted);
        assert_eq!(started.load(Ordering::SeqCst), 1);
        assert!(send_to_script(&session, vec![1]), "first script must still own the session channel");
        release_tx.send(()).unwrap();
    }
}
