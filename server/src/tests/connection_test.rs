use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use configuration::configuration::{DatabaseConfig, ServerConfig};

use crate::server::connection::{CloseAction, ConnectionLimiter, close_events, on_connection_closed, run_critical};
use crate::server::model::events::game_event::{CharacterRemoveFromMap, GameEvent};
use crate::server::model::session::Session;
use crate::tests::common::server_helper::create_empty_server_state;

const ACCOUNT_ID: u32 = 2000000;
const CHAR_ID: u32 = 150000;

fn ip(last: u8) -> IpAddr {
    IpAddr::from([10, 0, 0, last])
}

mod limiter {
    use super::*;

    #[test]
    fn limiter_caps_per_ip() {
        let limiter = ConnectionLimiter::new(100, 2);
        let _a = limiter.try_acquire(ip(1)).unwrap();
        let _b = limiter.try_acquire(ip(1)).unwrap();
        assert!(limiter.try_acquire(ip(1)).is_none());
        assert!(limiter.try_acquire(ip(2)).is_some());
    }

    #[test]
    fn limiter_caps_total() {
        let limiter = ConnectionLimiter::new(3, 100);
        let _guards: Vec<_> = (1..=3).map(|i| limiter.try_acquire(ip(i)).unwrap()).collect();
        assert!(limiter.try_acquire(ip(4)).is_none());
    }

    #[test]
    fn limiter_guard_drop_releases_slot() {
        let limiter = ConnectionLimiter::new(1, 1);
        let guard = limiter.try_acquire(ip(1)).unwrap();
        assert!(limiter.try_acquire(ip(1)).is_none());
        drop(guard);
        assert_eq!(limiter.active(), 0);
        assert!(limiter.try_acquire(ip(1)).is_some());
    }

    #[test]
    fn limiter_guard_released_on_panic() {
        let limiter = ConnectionLimiter::new(1, 1);
        let worker_limiter = limiter.clone();
        let result = thread::spawn(move || {
            let _guard = worker_limiter.try_acquire(ip(1)).unwrap();
            panic!("connection thread died");
        })
        .join();
        assert!(result.is_err());
        assert_eq!(limiter.active(), 0);
        assert!(limiter.try_acquire(ip(1)).is_some());
    }

    #[test]
    fn limiter_concurrent_acquire_release_stress() {
        const MAX_TOTAL: usize = 4;
        let limiter = ConnectionLimiter::new(MAX_TOTAL, 3);
        let peak_violation = Arc::new(AtomicUsize::new(0));
        let workers: Vec<_> = (0..8u8)
            .map(|worker| {
                let limiter = limiter.clone();
                let peak_violation = peak_violation.clone();
                thread::spawn(move || {
                    for _ in 0..10_000 {
                        if let Some(guard) = limiter.try_acquire(ip(worker % 3)) {
                            if limiter.active() > MAX_TOTAL {
                                peak_violation.fetch_add(1, Ordering::Relaxed);
                            }
                            drop(guard);
                        }
                    }
                })
            })
            .collect();
        for worker in workers {
            worker.join().unwrap();
        }
        assert_eq!(peak_violation.load(Ordering::Relaxed), 0);
        assert_eq!(limiter.active(), 0);
    }
}

mod close {
    use super::*;

    fn session(char_connection: Option<u64>, map_connection: Option<u64>, char_id: Option<u32>) -> Session {
        let mut session = Session::create_empty(ACCOUNT_ID, 1, 1, 0, 20120307);
        session.char_connection_id = char_connection;
        session.map_connection_id = map_connection;
        session.char_id = char_id;
        session
    }

    #[test]
    fn close_current_map_connection_leaves_game() {
        let session = session(Some(1), Some(2), Some(CHAR_ID));
        assert_eq!(
            on_connection_closed(2, Some(&session)),
            CloseAction::LeaveGame {
                account_id: ACCOUNT_ID,
                char_id: CHAR_ID
            }
        );
    }

    #[test]
    fn close_char_connection_before_map_removes_session() {
        let session = session(Some(1), None, None);
        assert_eq!(on_connection_closed(1, Some(&session)), CloseAction::RemoveSession(ACCOUNT_ID));
    }

    #[test]
    fn close_queues_disconnect_events_in_order() {
        let action = CloseAction::LeaveGame {
            account_id: ACCOUNT_ID,
            char_id: CHAR_ID,
        };
        let events = close_events(&action, |_| Some(("tanthu".to_string(), 0)));
        assert_eq!(
            events,
            vec![
                (
                    GameEvent::CharacterRemoveFromMap(CharacterRemoveFromMap {
                        char_id: CHAR_ID,
                        map_name: "tanthu".to_string(),
                        instance_id: 0,
                    }),
                    1
                ),
                (GameEvent::CharacterLeaveGame((CHAR_ID, 0)), 2),
            ]
        );
        assert!(close_events(&CloseAction::RemoveSession(ACCOUNT_ID), |_| Some(("tanthu".to_string(), 0))).is_empty());
        assert!(close_events(&CloseAction::Nothing, |_| Some(("tanthu".to_string(), 0))).is_empty());
    }
    #[test]
    fn close_stale_map_connection_keeps_new_session() {
        let relogged_in = session(Some(10), Some(11), Some(CHAR_ID));
        assert_eq!(on_connection_closed(2, Some(&relogged_in)), CloseAction::Nothing);
    }

    #[test]
    fn close_char_connection_during_map_handoff_keeps_session() {
        let session = session(Some(1), None, Some(CHAR_ID));
        assert_eq!(on_connection_closed(1, Some(&session)), CloseAction::Nothing);
    }

    #[test]
    fn close_char_connection_after_map_keeps_session() {
        let session = session(Some(1), Some(2), Some(CHAR_ID));
        assert_eq!(on_connection_closed(1, Some(&session)), CloseAction::Nothing);
    }

    #[test]
    fn close_after_explicit_disconnect_is_noop() {
        assert_eq!(on_connection_closed(2, None), CloseAction::Nothing);
    }
}

mod index {
    use super::*;

    fn session() -> Arc<Session> {
        Arc::new(Session::create_empty(ACCOUNT_ID, 1, 1, 0, 20120307))
    }

    #[test]
    fn index_lookup_after_bind() {
        let state = create_empty_server_state();
        state.bind_connection(7, ACCOUNT_ID);
        assert_eq!(state.session_id_for_connection(7), Some(ACCOUNT_ID));
        assert_eq!(state.session_id_for_connection(8), None);
        state.unbind_connection(7);
        assert_eq!(state.session_id_for_connection(7), None);
    }

    #[test]
    fn index_cleared_on_remove_session() {
        let state = create_empty_server_state();
        state.add_session(ACCOUNT_ID, session());
        state.bind_connection(1, ACCOUNT_ID);
        state.bind_connection(2, ACCOUNT_ID);
        state.bind_connection(3, ACCOUNT_ID + 1);
        state.remove_session(ACCOUNT_ID);
        assert_eq!(state.session_id_for_connection(1), None);
        assert_eq!(state.session_id_for_connection(2), None);
        assert_eq!(state.session_id_for_connection(3), Some(ACCOUNT_ID + 1));
    }
    #[test]
    fn index_stale_connection_unresolved_after_rebind() {
        let state = create_empty_server_state();
        state.bind_connection(1, ACCOUNT_ID);
        state.rebind_account(2, ACCOUNT_ID);
        assert_eq!(state.session_id_for_connection(1), None);
        assert_eq!(state.session_id_for_connection(2), Some(ACCOUNT_ID));
    }
}

mod critical {
    use super::*;

    #[test]
    fn run_critical_reports_panic_with_name() {
        let reported = Mutex::new(Vec::new());
        run_critical(
            "world_loop_thread",
            &|name| reported.lock().unwrap().push(name.to_string()),
            || panic!("boom"),
        );
        assert_eq!(*reported.lock().unwrap(), vec!["world_loop_thread".to_string()]);
    }

    #[test]
    fn run_critical_silent_on_normal_exit() {
        let reported = Mutex::new(Vec::new());
        let ran = Mutex::new(false);
        run_critical(
            "persistence_thread",
            &|name| reported.lock().unwrap().push(name.to_string()),
            || *ran.lock().unwrap() = true,
        );
        assert!(*ran.lock().unwrap());
        assert!(reported.lock().unwrap().is_empty());
    }
}

mod config {
    use super::*;

    #[test]
    fn config_network_limits_default() {
        let server: ServerConfig = serde_json::from_str(
            r#"{"log_level":"info","trace_packet":false,"log_level_module_override":[],"accounts":[],"port":6901,
                "enable_visual_debugger":false,"packetver":20120307}"#,
        )
        .unwrap();
        assert_eq!(server.max_connections, 2000);
        assert_eq!(server.max_connections_per_ip, 16);
        assert_eq!(server.idle_timeout_secs, 120);
        assert_eq!(server.write_timeout_ms, 500);
        assert_eq!(server.max_recv_buffer, 65536);
        assert_eq!(server.outbound_queue_capacity, 1024);
        assert_eq!(server.handoff_timeout_secs, 60);
    }

    #[test]
    fn config_db_pool_defaults() {
        let database: DatabaseConfig =
            serde_json::from_str(r#"{"db":"d","host":"localhost","port":5432,"username":"u","password":"p"}"#).unwrap();
        assert_eq!(database.max_connections, 20);
        assert_eq!(database.min_connections, 5);
        assert_eq!(database.acquire_timeout_ms, 5000);
    }
}
