use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::{Duration, Instant};

use packets::packets::{Packet, PacketCzEnter, PacketZcAid};

use crate::server::model::request::Request;
use crate::server::model::response::Response;
use crate::server::outbound::{Outbound, SendOutcome};
use crate::server::service::global_config_service::GlobalConfigService;
use crate::tests::common;
use crate::util::packet::{FrameLen, frame_len};

const IO_TIMEOUT: Duration = Duration::from_secs(10);

fn socket_pair() -> (Arc<RwLock<TcpStream>>, TcpStream) {
    common::before_all();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server_side, _) = listener.accept().unwrap();
    client.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
    (Arc::new(RwLock::new(server_side)), client)
}

fn read_exactly(client: &mut TcpStream, len: usize) -> Vec<u8> {
    let mut buffer = vec![0u8; len];
    client.read_exact(&mut buffer).unwrap();
    buffer
}

fn read_until_eof(client: &mut TcpStream) -> Vec<u8> {
    let mut buffer = Vec::new();
    client.read_to_end(&mut buffer).unwrap();
    buffer
}

fn packetver() -> u32 {
    common::before_all();
    GlobalConfigService::instance().packetver()
}

fn request_with<'packet>(
    connection_id: u64,
    packet: &'packet dyn Packet,
    responses: SyncSender<Response>,
    socket: Arc<RwLock<TcpStream>>,
) -> Request<'static, 'packet> {
    let (notifications, _unused) = sync_channel(1);
    Request::new(
        GlobalConfigService::instance().config(),
        None,
        connection_id,
        packetver(),
        socket,
        packet,
        responses,
        notifications,
    )
}

mod outbound {
    use super::*;

    #[test]
    fn s5_outbound_delivers_in_order() {
        let (stream, mut client) = socket_pair();
        let outbound = Outbound::new(16);
        outbound.register(1, stream).unwrap();

        let packets = [vec![1u8; 10], vec![2u8; 5], vec![3u8; 7]];
        for packet in &packets {
            assert_eq!(outbound.send(1, packet.clone()), SendOutcome::Queued);
        }

        assert_eq!(read_exactly(&mut client, 22), packets.concat());
    }

    #[test]
    fn s5_outbound_unknown_connection() {
        let outbound = Outbound::new(16);

        assert_eq!(outbound.send(99, vec![1, 2, 3]), SendOutcome::Unknown);
    }

    #[test]
    fn s5_outbound_batches_preserve_bytes() {
        let (stream, mut client) = socket_pair();
        let outbound = Outbound::new(64);
        outbound.register(1, stream).unwrap();

        let packets: Vec<Vec<u8>> = (0..50u8).map(|index| vec![index; 1 + index as usize]).collect();
        for packet in &packets {
            assert_eq!(outbound.send(1, packet.clone()), SendOutcome::Queued);
        }

        let expected = packets.concat();
        assert_eq!(read_exactly(&mut client, expected.len()), expected);
    }

    #[test]
    fn s5_outbound_peer_closed() {
        let (stream, client) = socket_pair();
        let outbound = Outbound::new(16);
        outbound.register(1, stream).unwrap();
        drop(client);

        let deadline = Instant::now() + IO_TIMEOUT;
        let mut saw_unknown = false;
        while Instant::now() < deadline && !saw_unknown {
            match outbound.send(1, vec![0u8; 1024]) {
                SendOutcome::Queued => thread::sleep(Duration::from_millis(5)),
                SendOutcome::Unknown => saw_unknown = true,
                SendOutcome::Overflow => panic!("a closed peer must not fill the queue"),
            }
        }

        assert!(saw_unknown, "sends to a closed peer must end up dropped as Unknown");
        assert!(!outbound.contains(1));
    }
}

mod response {
    use super::*;
    use crate::server::connection::{ConnectionLimiter, FrameOutcome, handle_frame, serve_connection};
    use crate::tests::world_loop_test::saving_server;

    fn zc_aid(packetver: u32) -> PacketZcAid {
        let mut packet = PacketZcAid::new(packetver);
        packet.set_aid(2000000);
        packet.fill_raw();
        packet
    }

    #[test]
    fn s5_response_send_on_closed_channel_no_panic() {
        let (responses, receiver) = sync_channel(4);
        drop(receiver);
        let (socket, _client) = socket_pair();
        let dummy = zc_aid(packetver());
        let request = request_with(1, &dummy, responses, socket);

        let mut packet = zc_aid(packetver());
        socket_send!(request, packet);
        socket_send_raw!(request, vec![1, 2, 3]);
    }

    #[test]
    fn s5_response_close_after_send_order() {
        let (responses, receiver) = sync_channel(4);
        let (socket, _client) = socket_pair();
        let dummy = zc_aid(packetver());
        let request = request_with(42, &dummy, responses, socket);
        let mut packet = zc_aid(packetver());
        let expected = packet.raw().clone();

        socket_send!(request, packet);
        request.close_after_send();

        let first = receiver.try_recv().unwrap();
        let second = receiver.try_recv().unwrap();
        assert!(!first.is_close());
        assert_eq!(first.serialized_packet(), &expected);
        assert_eq!(first.connection_id(), 42);
        assert!(second.is_close());
        assert_eq!(second.connection_id(), 42);
        assert!(request.close_flag().load(std::sync::atomic::Ordering::SeqCst));
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn s5_response_close_stops_reading() {
        let context = saving_server();
        let server = context.server.clone();
        let mut enter = PacketCzEnter::new(packetver());
        enter.fill_raw();
        let padded = enter.raw().clone();
        let FrameLen::Complete(frame_size) = frame_len(&padded, packetver(), 65536) else {
            panic!("CzEnter must be a complete frame");
        };
        let frame = padded[..frame_size].to_vec();

        let (writer, _writer_client) = socket_pair();
        let (responses, receiver) = sync_channel(16);
        let (notifications, _unused) = sync_channel(16);
        let outcome = handle_frame(&server, &frame, 7, &writer, &responses, &notifications);
        assert_eq!(outcome, FrameOutcome::CloseRequested);
        let close = receiver.try_recv().unwrap();
        assert!(close.is_close());
        assert_eq!(close.connection_id(), 7);
        assert!(receiver.try_recv().is_err());

        let (reader_side, mut client) = socket_pair();
        let reader = reader_side.read().unwrap().try_clone().unwrap();
        let (responses, receiver) = sync_channel(16);
        let guard = ConnectionLimiter::new(4, 4).try_acquire([127, 0, 0, 1].into()).unwrap();
        client.write_all(&[frame.clone(), frame].concat()).unwrap();
        client.shutdown(Shutdown::Write).unwrap();
        let serving = thread::spawn({
            let server = server.clone();
            move || serve_connection(server, reader, writer, 8, responses, notifications, guard)
        });
        serving.join().unwrap();

        let closes = receiver.try_iter().filter(Response::is_close).count();
        assert_eq!(closes, 1, "the frame after the close request must not be handled");
    }

    fn serve_with_pending_response(client_bytes: &[u8], pending: &[u8]) -> (Vec<u8>, usize, bool) {
        let context = saving_server();
        let server = context.server.clone();
        let (writer, mut output_client) = socket_pair();
        server.outbound().register(9, writer.clone()).unwrap();
        let (reader_side, mut input_client) = socket_pair();
        let reader = reader_side.read().unwrap().try_clone().unwrap();
        let (responses, receiver) = sync_channel(16);
        let (notifications, _unused) = sync_channel(16);
        responses.send(Response::new(9, pending.to_vec())).unwrap();
        let guard = ConnectionLimiter::new(4, 4).try_acquire([127, 0, 0, 1].into()).unwrap();
        input_client.write_all(client_bytes).unwrap();
        input_client.shutdown(Shutdown::Write).unwrap();

        serve_connection(server.clone(), reader, writer, 9, responses, notifications, guard);

        let queued: Vec<Response> = receiver.try_iter().collect();
        let closes = queued.iter().filter(|response| response.is_close()).count();
        for response in queued {
            server.outbound().dispatch(response);
        }
        let received = read_until_eof(&mut output_client);
        (received, closes, server.outbound().contains(9))
    }

    #[test]
    fn s5_response_close_after_eof_keeps_pending() {
        let pending = vec![7u8; 300];

        let (received, closes, still_registered) = serve_with_pending_response(&[], &pending);

        assert!(
            received == pending,
            "the response queued before EOF must reach the client, got {} of {} bytes",
            received.len(),
            pending.len()
        );
        assert_eq!(closes, 1);
        assert!(!still_registered);
    }

    #[test]
    fn s5_response_close_requested_keeps_pending() {
        let mut enter = PacketCzEnter::new(packetver());
        enter.fill_raw();
        let padded = enter.raw().clone();
        let FrameLen::Complete(frame_size) = frame_len(&padded, packetver(), 65536) else {
            panic!("CzEnter must be a complete frame");
        };
        let pending = vec![7u8; 300];

        let (received, closes, still_registered) = serve_with_pending_response(&padded[..frame_size], &pending);

        assert!(
            received.starts_with(&pending),
            "the response queued before the close request must reach the client, got {} of {} bytes",
            received.len(),
            pending.len()
        );
        assert_eq!(closes, 1);
        assert!(!still_registered);
    }
}

mod notify {
    use super::*;
    use crate::server::MapTarget;
    use crate::server::model::session::Session;
    use crate::tests::common::character_helper::create_character;
    use crate::tests::server_service_test::before_each;
    use crate::util::packet::NotificationBuffers;

    #[test]
    fn s5_notify_full_buffer_flushes_in_order() {
        let mut buffers = NotificationBuffers::default();
        let mut flushed: Vec<(u32, Vec<u8>)> = Vec::new();
        let first = vec![1u8; 2000];
        let second = vec![2u8; 100];

        buffers.push(7, &first, &mut |char_id, data| flushed.push((char_id, data)));
        assert!(flushed.is_empty());
        buffers.push(7, &second, &mut |char_id, data| flushed.push((char_id, data)));

        assert_eq!(flushed, vec![(7, first)]);
        assert_eq!(buffers.pending_for(7), Some(second.as_slice()));
    }

    #[test]
    fn s5_notify_buffers_keyed_by_char() {
        let mut buffers = NotificationBuffers::default();
        let mut flushed = 0;

        for char_id in 0..1000u32 {
            buffers.push(char_id, &char_id.to_le_bytes(), &mut |_, _| flushed += 1);
        }
        assert_eq!(flushed, 0);
        assert_eq!(buffers.char_ids().len(), 1000);
        thread::sleep(Duration::from_millis(30));
        let mut due = buffers.take_due();

        due.sort();
        let expected: Vec<(u32, Vec<u8>)> = (0..1000u32).map(|char_id| (char_id, char_id.to_le_bytes().to_vec())).collect();
        assert_eq!(due, expected);

        let started = Instant::now();
        let mut many = NotificationBuffers::default();
        for char_id in 0..30_000u32 {
            many.push(char_id, &[1, 2], &mut |_, _| {});
        }
        assert!(started.elapsed() < Duration::from_secs(2), "pushing must not scan every buffer");
    }

    #[test]
    fn s5_notify_map_target() {
        let context = before_each();
        let server = &context.server;
        let character = create_character();
        let (char_id, account_id) = (character.char_id, character.account_id);
        server.state_mut().insert_character(character);
        server.publish_character_directory();
        let (socket, _client) = socket_pair();
        let version = packetver();
        let in_map = |session: Session| server.state().add_session(account_id, Arc::new(session));

        in_map(Session::create_empty(account_id, 1, 0, 0, version).recreate_with_character(char_id));
        assert!(server.map_target_for_char(char_id).is_none(), "no map socket yet");

        in_map(
            Session::create_empty(account_id, 1, 0, 0, version)
                .recreate_with_character(char_id)
                .recreate_with_map_socket(socket.clone(), 7),
        );
        assert!(matches!(server.map_target_for_char(char_id), Some(MapTarget::Connection(7))));

        in_map(Session::create_with_map_socket_and_char_id(
            account_id, char_id, version, socket,
        ));
        assert!(matches!(server.map_target_for_char(char_id), Some(MapTarget::Simulated(_))));

        assert!(server.map_target_for_char(char_id + 1).is_none());
    }
}

mod handoff {
    use super::*;
    use crate::server::Server;
    use crate::server::game_loop::GAME_TICK_RATE;
    use crate::server::model::events::persistence_event::PersistenceEvent;
    use crate::server::model::session::Session;
    use crate::tests::common::server_helper::create_empty_server_state;
    use crate::tests::server_service_test::before_each;
    use crate::tests::world_loop_test::{insert_idle_character, saving_server_observing_persistence};

    const ACCOUNT_ID: u32 = 2000000;
    const TIMEOUT: Duration = Duration::from_secs(60);

    fn login_session() -> Session {
        Session::create_empty(ACCOUNT_ID, 1, 0, 0, packetver())
    }

    fn started_at(session: &Session) -> Instant {
        session.handoff_started_at.expect("the handoff clock must be running")
    }

    #[test]
    fn s5_handoff_login_session_expires() {
        let state = create_empty_server_state();
        let session = Arc::new(login_session());
        state.add_session(ACCOUNT_ID, session.clone());
        state.bind_connection(5, ACCOUNT_ID);

        let expired = state.take_expired_handoffs(started_at(&session) + TIMEOUT, TIMEOUT);

        assert_eq!(
            expired.iter().map(|session| session.account_id).collect::<Vec<_>>(),
            vec![ACCOUNT_ID]
        );
        assert!(state.sessions().read().unwrap().is_empty());
        assert_eq!(state.session_id_for_connection(5), None);
    }

    #[test]
    fn s5_handoff_selected_char_expires_and_leaves() {
        let (context, persistence_events) = saving_server_observing_persistence();
        let server = &context.server;
        insert_idle_character(server, 10);
        let character = server.state().characters().values().next().unwrap();
        let (char_id, account_id) = (character.char_id, character.account_id);
        let session = Session::create_empty(account_id, 1, 0, 0, packetver()).recreate_with_character(char_id);
        let deadline =
            started_at(&session) + Duration::from_secs(server.configuration.server.handoff_timeout_secs) + Duration::from_secs(1);
        server.state().add_session(account_id, Arc::new(session));

        server.sweep_expired_handoffs(deadline);

        assert!(server.state().sessions().read().unwrap().is_empty());
        for round in 0..4u128 {
            Server::game_loop_iteration(server, round * GAME_TICK_RATE);
        }
        assert!(
            server.state().get_character(char_id).is_none(),
            "the character must leave the state"
        );
        assert!(
            persistence_events
                .try_iter()
                .any(|event| matches!(event, PersistenceEvent::SaveCharacters(_))),
            "the character must be saved"
        );
    }

    #[test]
    fn s5_handoff_bound_map_not_expired() {
        let state = create_empty_server_state();
        let (socket, _client) = socket_pair();
        let session = login_session().recreate_with_character(150000).recreate_with_map_socket(socket, 3);
        state.add_session(ACCOUNT_ID, Arc::new(session));

        let expired = state.take_expired_handoffs(Instant::now() + TIMEOUT * 10, TIMEOUT);

        assert!(expired.is_empty());
        assert_eq!(state.sessions().read().unwrap().len(), 1);
    }

    #[test]
    fn s5_handoff_simulated_or_disabled_ignored() {
        let state = create_empty_server_state();
        let (socket, _client) = socket_pair();
        let simulated = Session::create_with_map_socket_and_char_id(ACCOUNT_ID, 150000, packetver(), socket);
        state.add_session(ACCOUNT_ID, Arc::new(simulated));
        assert!(state.take_expired_handoffs(Instant::now() + TIMEOUT * 10, TIMEOUT).is_empty());
        assert_eq!(state.sessions().read().unwrap().len(), 1);

        let mut context = before_each();
        let mut disabled = context.server.configuration.clone();
        disabled.server.handoff_timeout_secs = 0;
        context.server.configuration = Box::leak(Box::new(disabled));
        context.server.state().add_session(ACCOUNT_ID, Arc::new(login_session()));
        context.server.sweep_expired_handoffs(Instant::now() + TIMEOUT * 10);
        assert_eq!(context.server.state().sessions().read().unwrap().len(), 1);
    }

    #[test]
    fn s5_handoff_deadline_boundary() {
        let state = create_empty_server_state();
        let session = Arc::new(login_session());
        state.add_session(ACCOUNT_ID, session.clone());
        let created = started_at(&session);

        assert!(
            state
                .take_expired_handoffs(created + TIMEOUT - Duration::from_millis(1), TIMEOUT)
                .is_empty()
        );
        assert_eq!(state.sessions().read().unwrap().len(), 1);
        assert_eq!(state.take_expired_handoffs(created + TIMEOUT, TIMEOUT).len(), 1);
        assert!(state.sessions().read().unwrap().is_empty());
    }

    #[test]
    fn s5_handoff_sweep_rate_limited() {
        let context = before_each();
        let server = &context.server;
        let start = Instant::now() + TIMEOUT * 2;
        server
            .state()
            .add_session(1, Arc::new(Session::create_empty(1, 1, 0, 0, packetver())));
        server.sweep_expired_handoffs(start);
        assert!(server.state().sessions().read().unwrap().is_empty());

        server
            .state()
            .add_session(2, Arc::new(Session::create_empty(2, 1, 0, 0, packetver())));
        server.sweep_expired_handoffs(start + Duration::from_millis(500));
        assert_eq!(
            server.state().sessions().read().unwrap().len(),
            1,
            "a second sweep within the interval must not scan"
        );

        server.sweep_expired_handoffs(start + Duration::from_secs(1));
        assert!(server.state().sessions().read().unwrap().is_empty());
    }

    #[test]
    fn s5_handoff_field_per_transition() {
        let (socket, _client) = socket_pair();
        let version = packetver();
        let created = login_session();
        assert!(created.handoff_started_at.is_some(), "create_empty waits for the char socket");

        let with_char_socket = created.recreate_with_char_socket(socket.clone(), 1);
        assert!(with_char_socket.handoff_started_at.is_none());

        let with_character = with_char_socket.recreate_with_character(150000);
        assert!(
            with_character.handoff_started_at.is_some(),
            "a selected character waits for the map socket"
        );

        let with_map_socket = with_character.recreate_with_map_socket(socket.clone(), 2);
        assert!(with_map_socket.handoff_started_at.is_none());

        let without_character = with_map_socket.recreate_without_character();
        assert!(without_character.handoff_started_at.is_none());

        let simulated = Session::create_with_map_socket_and_char_id(ACCOUNT_ID, 150000, version, socket);
        assert!(simulated.handoff_started_at.is_none());

        let waiting = login_session();
        let waiting_since = started_at(&waiting);
        assert_eq!(started_at(&waiting.recreate_with_start_map_index(2)), waiting_since);
        assert_eq!(started_at(&waiting.snapshot()), waiting_since);
        let idle = simulated.recreate_with_start_map_index(2);
        assert!(idle.handoff_started_at.is_none());
        assert!(idle.snapshot().handoff_started_at.is_none());
    }
}

mod writer {
    use super::*;

    const SOURCES: u8 = 4;
    const FRAMES_PER_SOURCE: u16 = 500;

    fn frame(source: u8, seq: u16) -> Vec<u8> {
        let payload_len = 200 + (seq as usize * 7 + source as usize * 13) % 1800;
        let mut frame = vec![source, seq as u8, (seq >> 8) as u8, 0];
        frame[3] = (payload_len % 251) as u8;
        frame.extend(std::iter::repeat_n(source, payload_len));
        frame
    }

    #[test]
    fn s5_writer_single_writer_no_interleave() {
        let (stream, mut client) = socket_pair();
        let outbound = Arc::new(Outbound::new(4096));
        outbound.register(1, stream).unwrap();
        let expected_bytes: usize = (0..SOURCES)
            .map(|source| (0..FRAMES_PER_SOURCE).map(|seq| frame(source, seq).len()).sum::<usize>())
            .sum();

        let senders: Vec<_> = (0..SOURCES)
            .map(|source| {
                let outbound = outbound.clone();
                thread::spawn(move || {
                    for seq in 0..FRAMES_PER_SOURCE {
                        assert_eq!(outbound.send(1, frame(source, seq)), SendOutcome::Queued);
                    }
                })
            })
            .collect();

        let received = read_exactly(&mut client, expected_bytes);
        for sender in senders {
            sender.join().unwrap();
        }

        let mut next_seq = [0u16; SOURCES as usize];
        let mut offset = 0;
        while offset < received.len() {
            let source = received[offset];
            assert!(source < SOURCES, "frame header corrupted at offset {offset}");
            let seq = received[offset + 1] as u16 | (received[offset + 2] as u16) << 8;
            assert_eq!(seq, next_seq[source as usize], "source {source} delivered out of order");
            next_seq[source as usize] += 1;
            let expected = frame(source, seq);
            assert_eq!(
                &received[offset..offset + expected.len()],
                expected.as_slice(),
                "frame {source}/{seq} interleaved"
            );
            offset += expected.len();
        }
        assert_eq!(next_seq, [FRAMES_PER_SOURCE; SOURCES as usize]);
    }
}

mod slow_client {
    use super::*;

    const BIG_PACKET: usize = 64 * 1024;

    #[test]
    fn s5_outbound_overflow_closes_slow_client() {
        let (stream, mut client) = socket_pair();
        let outbound = Outbound::new(4);
        outbound.register(1, stream).unwrap();

        let started = Instant::now();
        let mut overflowed = false;
        for _ in 0..2000 {
            let before_send = Instant::now();
            let outcome = outbound.send(1, vec![0xAB; BIG_PACKET]);
            assert!(before_send.elapsed() < Duration::from_millis(50), "send must never block");
            if outcome == SendOutcome::Overflow {
                overflowed = true;
                break;
            }
            assert_eq!(outcome, SendOutcome::Queued);
        }

        assert!(overflowed, "a client that never reads must overflow its queue");
        assert!(started.elapsed() < Duration::from_secs(2));
        assert!(!outbound.contains(1));
        assert_eq!(outbound.send(1, vec![1]), SendOutcome::Unknown);
        let mut sink = Vec::new();
        client.read_to_end(&mut sink).unwrap_or(0);
        assert!(
            sink.len() < 2000 * BIG_PACKET,
            "the connection must be cut, not fully delivered"
        );
    }

    #[test]
    fn s5_outbound_slow_client_does_not_block_others() {
        let (slow_stream, _slow_client) = socket_pair();
        let (fast_stream, mut fast_client) = socket_pair();
        let outbound = Outbound::new(4096);
        outbound.register(1, slow_stream).unwrap();
        outbound.register(2, fast_stream).unwrap();

        for _ in 0..200 {
            outbound.send(1, vec![0xCD; BIG_PACKET]);
        }
        let started = Instant::now();
        assert_eq!(outbound.send(2, vec![7; 100]), SendOutcome::Queued);

        assert_eq!(read_exactly(&mut fast_client, 100), vec![7; 100]);
        assert!(
            started.elapsed() < Duration::from_millis(200),
            "a stuck writer of A must not delay B"
        );
    }
}

mod close_after_send {
    use packets::packets::{PacketChEnter, PacketHcRefuseEnter};

    use super::*;
    use crate::server::request_handler::char::handle_char_enter_with_flush_timeout;
    use crate::tests::server_service_test::before_each;

    #[test]
    fn s5_outbound_close_flushes_then_eof() {
        let (stream, mut client) = socket_pair();
        let outbound = Outbound::new(64);
        outbound.register(1, stream).unwrap();
        let packets: Vec<Vec<u8>> = (0..20u8).map(|index| vec![index; 3000]).collect();
        for packet in &packets {
            assert_eq!(outbound.send(1, packet.clone()), SendOutcome::Queued);
        }

        outbound.close(1);

        assert!(!outbound.contains(1));
        assert_eq!(read_until_eof(&mut client), packets.concat());
    }

    #[test]
    fn s5_response_reject_delivered_before_close() {
        let context = before_each();
        let server = &context.server;
        let (stream, mut client) = socket_pair();
        server.outbound().register(5, stream.clone()).unwrap();
        let (responses, forwarded) = sync_channel(64);
        let enter = PacketChEnter::new(packetver());
        let request = request_with(5, &enter, responses, stream);
        let mut refuse = PacketHcRefuseEnter::new(packetver());
        refuse.set_error_code(0);
        refuse.fill_raw();

        thread::scope(|scope| {
            let outbound = server.outbound();
            scope.spawn(move || {
                while let Ok(response) = forwarded.recv() {
                    outbound.dispatch(response);
                }
            });
            handle_char_enter_with_flush_timeout(server, request, Duration::from_secs(1));
        });

        assert_eq!(read_until_eof(&mut client), *refuse.raw());
        assert!(!server.outbound().contains(5));
    }
}

mod stress {
    use std::sync::Barrier;

    use super::*;
    use crate::server::model::session::Session;
    use crate::tests::common::server_helper::create_empty_server_state;

    const ROUNDS: u32 = 200;
    const FIRST_ACCOUNT: u32 = 2_000_000;

    #[test]
    fn s5_stress_handoff_vs_enter_game() {
        let state = create_empty_server_state();
        let (socket, _client) = socket_pair();
        let version = packetver();
        let mut expired_rounds = 0;
        let mut entered_rounds = 0;

        for round in 0..ROUNDS {
            let account_id = FIRST_ACCOUNT + round;
            let connection_id = 1000 + round as u64;
            let session = Session::create_empty(account_id, 1, 0, 0, version).recreate_with_character(150_000 + round);
            state.add_session(account_id, Arc::new(session));
            let barrier = Barrier::new(2);

            let (expired, entered) = thread::scope(|scope| {
                let expiring = scope.spawn(|| {
                    barrier.wait();
                    state.take_expired_handoffs(Instant::now(), Duration::ZERO)
                });
                let entering = scope.spawn(|| {
                    barrier.wait();
                    let mut sessions = state.sessions().write().unwrap();
                    let Some(existing) = sessions.get(&account_id) else {
                        return false;
                    };
                    let bound = Arc::new(existing.recreate_with_map_socket(socket.clone(), connection_id));
                    sessions.insert(account_id, bound);
                    state.bind_connection(connection_id, account_id);
                    true
                });
                (expiring.join().unwrap(), entering.join().unwrap())
            });

            let sessions = state.sessions().read().unwrap();
            if entered {
                entered_rounds += 1;
                assert!(
                    expired.is_empty(),
                    "round {round}: a session that entered the game was also expired"
                );
                assert_eq!(
                    sessions.get(&account_id).and_then(|session| session.map_connection_id),
                    Some(connection_id)
                );
                assert_eq!(state.session_id_for_connection(connection_id), Some(account_id));
            } else {
                expired_rounds += 1;
                assert_eq!(expired.len(), 1, "round {round}: nobody owned the session");
                assert!(
                    sessions.get(&account_id).is_none(),
                    "round {round}: expired session still registered"
                );
                assert_eq!(
                    state.session_id_for_connection(connection_id),
                    None,
                    "round {round}: ghost connection binding"
                );
            }
        }
        assert_eq!(expired_rounds + entered_rounds, ROUNDS);
    }

    const CONNECTIONS: u64 = 50;
    const SLOW_CONNECTIONS: u64 = 5;
    const SENDERS: u64 = 8;
    const MIXED_PACKET: usize = 8 * 1024;

    fn mixed_packet(seq: u32) -> Vec<u8> {
        let mut packet = vec![0x5A; MIXED_PACKET];
        packet[..4].copy_from_slice(&seq.to_le_bytes());
        packet
    }

    fn next_pick(state: &mut u64) -> u64 {
        *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        *state >> 33
    }

    #[test]
    fn s5_stress_outbound_mixed_clients() {
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

        let outbound = Arc::new(Outbound::new(256));
        let mut slow_clients = Vec::new();
        let mut readers = Vec::new();
        for id in 0..CONNECTIONS {
            let (stream, mut client) = socket_pair();
            outbound.register(id, stream).unwrap();
            if id < SLOW_CONNECTIONS {
                slow_clients.push(client);
                continue;
            }
            readers.push((
                id,
                thread::spawn(move || {
                    let mut received = 0u32;
                    let mut packet = vec![0u8; MIXED_PACKET];
                    while client.read_exact(&mut packet).is_ok() {
                        let seq = u32::from_le_bytes(packet[..4].try_into().unwrap());
                        assert_eq!(seq, received, "connection {id} lost or reordered a packet");
                        received += 1;
                    }
                    received
                }),
            ));
        }

        let queued: Arc<Vec<Mutex<u32>>> = Arc::new((0..CONNECTIONS).map(|_| Mutex::new(0)).collect());
        let stop = Arc::new(AtomicBool::new(false));
        let slowest_send_micros = Arc::new(AtomicU64::new(0));
        let started = Instant::now();
        let senders: Vec<_> = (0..SENDERS)
            .map(|sender| {
                let (outbound, queued, stop, slowest) = (outbound.clone(), queued.clone(), stop.clone(), slowest_send_micros.clone());
                thread::spawn(move || {
                    let mut rng = sender + 1;
                    while !stop.load(Ordering::Relaxed) {
                        let pick = next_pick(&mut rng);
                        let id = if pick.is_multiple_of(2) {
                            pick / 2 % SLOW_CONNECTIONS
                        } else {
                            pick / 2 % CONNECTIONS
                        };
                        let mut seq = queued[id as usize].lock().unwrap();
                        let before_send = Instant::now();
                        let outcome = outbound.send(id, mixed_packet(*seq));
                        slowest.fetch_max(before_send.elapsed().as_micros() as u64, Ordering::Relaxed);
                        match outcome {
                            SendOutcome::Queued => *seq += 1,
                            SendOutcome::Overflow | SendOutcome::Unknown => {
                                assert!(
                                    id < SLOW_CONNECTIONS,
                                    "connection {id} reads continuously and must never be cut"
                                );
                            }
                        }
                        drop(seq);
                        thread::sleep(Duration::from_millis(1));
                    }
                })
            })
            .collect();

        let deadline = started + Duration::from_secs(8);
        while Instant::now() < deadline
            && (started.elapsed() < Duration::from_secs(2) || (0..SLOW_CONNECTIONS).any(|id| outbound.contains(id)))
        {
            thread::sleep(Duration::from_millis(50));
        }
        stop.store(true, Ordering::Relaxed);
        for sender in senders {
            sender.join().unwrap();
        }

        assert!(
            (0..SLOW_CONNECTIONS).all(|id| !outbound.contains(id)),
            "every client that never reads must have been cut"
        );
        assert!(
            slowest_send_micros.load(Ordering::Relaxed) < 50_000,
            "a send blocked for {} us",
            slowest_send_micros.load(Ordering::Relaxed)
        );
        for (id, reader) in readers {
            outbound.close(id);
            let received = reader.join().unwrap();
            assert_eq!(
                received,
                *queued[id as usize].lock().unwrap(),
                "connection {id} must receive every queued packet"
            );
        }
        assert!(started.elapsed() < Duration::from_secs(10));
        drop(slow_clients);
    }
}
