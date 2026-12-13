use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Shutdown, TcpStream};
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::Duration;

use configuration::configuration::ServerConfig;
use packets::packets_parser::parse;

use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::GameEvent;
use crate::server::model::request::Request;
use crate::server::model::response::Response;
use crate::server::model::session::Session;
use crate::server::request_handler::char::{current_map_of, disconnect_events};
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::{PACKETVER, Server, request_handler};
use crate::util::packet::{PacketDirection, drain_frames, print_packet};

const READ_CHUNK: usize = 4096;
const RESOURCE_EXHAUSTION_PAUSE: Duration = Duration::from_millis(100);
const ENOMEM: i32 = 12;
const ENFILE: i32 = 23;
const EMFILE: i32 = 24;

static NEXT_CONNECTION_ID: AtomicU64 = AtomicU64::new(1);

pub(crate) fn next_connection_id() -> u64 {
    NEXT_CONNECTION_ID.fetch_add(1, Ordering::Relaxed)
}

pub(crate) fn is_resource_exhaustion(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(ENOMEM | ENFILE | EMFILE))
}

pub(crate) fn pause_after_resource_exhaustion() {
    std::thread::sleep(RESOURCE_EXHAUSTION_PAUSE);
}

pub(crate) fn configure_socket(stream: &TcpStream, config: &ServerConfig) -> io::Result<()> {
    stream.set_nodelay(true)?;
    let idle = (config.idle_timeout_secs > 0).then(|| Duration::from_secs(config.idle_timeout_secs));
    stream.set_read_timeout(idle)?;
    let write = (config.write_timeout_ms > 0).then(|| Duration::from_millis(config.write_timeout_ms));
    stream.set_write_timeout(write)
}

pub(crate) fn exit_on_critical_panic(name: &str) {
    error!("critical thread {name} panicked, exiting");
    std::process::exit(1);
}

pub(crate) fn write_to_client(socket: &RwLock<TcpStream>, data: &[u8]) -> bool {
    let mut stream = socket.write().unwrap_or_else(|poisoned| poisoned.into_inner());
    match stream.write_all(data).and_then(|_| stream.flush()) {
        Ok(()) => true,
        Err(error) => {
            if matches!(
                error.kind(),
                io::ErrorKind::BrokenPipe | io::ErrorKind::NotConnected | io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
            ) {
                debug!("Write to closed client socket: {error}");
            } else {
                warn!("Write to client failed, closing its connection: {error}");
            }
            let _ = stream.shutdown(Shutdown::Both);
            false
        }
    }
}

pub(crate) fn serve_connection(
    server: Arc<Server>,
    mut reader: TcpStream,
    writer: Arc<RwLock<TcpStream>>,
    connection_id: u64,
    response_sender: SyncSender<Response>,
    client_notification_sender: SyncSender<Notification>,
    _guard: ConnectionGuard,
) {
    PACKETVER.with(|ver| *ver.borrow_mut() = server.packetver());
    let packetver = server.packetver();
    let max_buffer = server.configuration.server.max_recv_buffer;
    let mut pending: Vec<u8> = Vec::new();
    let mut chunk = [0u8; READ_CHUNK];
    let mut close_queued = false;
    let reason = 'serve: loop {
        if !server.is_alive() {
            break "server shutting down".to_string();
        }
        let bytes_read = match reader.read(&mut chunk) {
            Ok(0) => break "closed by peer".to_string(),
            Ok(bytes_read) => bytes_read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => break format!("read failed: {error}"),
        };
        pending.extend_from_slice(&chunk[..bytes_read]);
        let Ok(frames) = drain_frames(&mut pending, packetver, max_buffer) else {
            break "invalid packet length".to_string();
        };
        if pending.len() > max_buffer {
            break "receive buffer overflow".to_string();
        }
        for frame in frames {
            let handled = handle_frame(
                &server,
                &frame,
                connection_id,
                &writer,
                &response_sender,
                &client_notification_sender,
            );
            match handled {
                FrameOutcome::Continue => {}
                FrameOutcome::Panicked => break 'serve "request handler panicked".to_string(),
                FrameOutcome::CloseRequested => {
                    close_queued = true;
                    break 'serve "closed by server".to_string();
                }
            }
        }
    };
    debug!("Connection {connection_id} closed: {reason}");
    let _ = reader.shutdown(Shutdown::Read);
    if !close_queued && response_sender.send(Response::close(connection_id)).is_err() {
        server.outbound().close(connection_id);
    }
    handle_connection_closed(&server, connection_id);
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum FrameOutcome {
    Continue,
    Panicked,
    CloseRequested,
}

pub(crate) fn handle_frame(
    server: &Arc<Server>,
    frame: &[u8],
    connection_id: u64,
    writer: &Arc<RwLock<TcpStream>>,
    response_sender: &SyncSender<Response>,
    client_notification_sender: &SyncSender<Notification>,
) -> FrameOutcome {
    let packetver = server.packetver();
    let Ok(packet) = panic::catch_unwind(|| parse(frame, packetver)) else {
        error!("Unable to parse packet {:02X?}", frame);
        return FrameOutcome::Continue;
    };
    if GlobalConfigService::instance().config().server.trace_packet {
        print_packet(&None, None, PacketDirection::Forward, &packet);
    }
    let context = Request::new(
        server.configuration,
        None,
        connection_id,
        packetver,
        writer.clone(),
        packet.as_ref(),
        response_sender.clone(),
        client_notification_sender.clone(),
    );
    let close_requested = context.close_flag();
    let handled = panic::catch_unwind(AssertUnwindSafe(|| request_handler::handle(server.clone(), context))).is_ok();
    if !handled {
        error!("Request handler panicked on packet {:02X?}", frame);
        return FrameOutcome::Panicked;
    }
    if close_requested.load(Ordering::SeqCst) {
        return FrameOutcome::CloseRequested;
    }
    FrameOutcome::Continue
}

pub(crate) fn handle_connection_closed(server: &Server, connection_id: u64) {
    let state = server.state();
    let Some(account_id) = state.session_id_for_connection(connection_id) else {
        return;
    };
    let session = state.sessions().read().ok().and_then(|sessions| sessions.get(&account_id).cloned());
    state.unbind_connection(connection_id);
    let action = on_connection_closed(connection_id, session.as_deref());
    match &action {
        CloseAction::LeaveGame { account_id, .. } => {
            for (event, tick) in close_events(&action, |char_id| current_map_of(server, char_id)) {
                server.add_to_tick(event, tick);
            }
            server.state().remove_session(*account_id);
        }
        CloseAction::RemoveSession(account_id) => server.state().remove_session(*account_id),
        CloseAction::Nothing => {}
    }
}

#[derive(Default)]
struct LimiterState {
    total: usize,
    per_ip: HashMap<IpAddr, usize>,
}

struct LimiterInner {
    max_total: usize,
    max_per_ip: usize,
    state: Mutex<LimiterState>,
}

impl LimiterInner {
    fn lock(&self) -> MutexGuard<'_, LimiterState> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[derive(Clone)]
pub struct ConnectionLimiter {
    inner: Arc<LimiterInner>,
}

pub struct ConnectionGuard {
    limiter: ConnectionLimiter,
    ip: IpAddr,
}

impl ConnectionLimiter {
    pub fn new(max_total: usize, max_per_ip: usize) -> Self {
        ConnectionLimiter {
            inner: Arc::new(LimiterInner {
                max_total,
                max_per_ip,
                state: Mutex::new(LimiterState::default()),
            }),
        }
    }

    pub fn try_acquire(&self, ip: IpAddr) -> Option<ConnectionGuard> {
        let mut state = self.inner.lock();
        if state.total >= self.inner.max_total || state.per_ip.get(&ip).copied().unwrap_or(0) >= self.inner.max_per_ip {
            return None;
        }
        state.total += 1;
        *state.per_ip.entry(ip).or_insert(0) += 1;
        Some(ConnectionGuard { limiter: self.clone(), ip })
    }

    pub fn active(&self) -> usize {
        self.inner.lock().total
    }
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        let mut state = self.limiter.inner.lock();
        state.total = state.total.saturating_sub(1);
        if let Some(count) = state.per_ip.get_mut(&self.ip) {
            *count -= 1;
            if *count == 0 {
                state.per_ip.remove(&self.ip);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloseAction {
    LeaveGame { account_id: u32, char_id: u32 },
    RemoveSession(u32),
    Nothing,
}

pub(crate) fn on_connection_closed(connection_id: u64, session: Option<&Session>) -> CloseAction {
    let Some(session) = session else {
        return CloseAction::Nothing;
    };
    let closed_map = session.map_connection_id == Some(connection_id);
    let closed_char = session.char_connection_id == Some(connection_id);
    match session.char_id {
        Some(char_id) if closed_map => CloseAction::LeaveGame {
            account_id: session.account_id,
            char_id,
        },
        // A selected character is mid-handoff to the map socket: the client drops the char socket first.
        None if closed_char && session.map_connection_id.is_none() => CloseAction::RemoveSession(session.account_id),
        _ => CloseAction::Nothing,
    }
}

pub(crate) fn close_events(action: &CloseAction, current_map_of: impl FnOnce(u32) -> Option<(String, u8)>) -> Vec<(GameEvent, usize)> {
    match action {
        CloseAction::LeaveGame { char_id, .. } => disconnect_events(Some(*char_id), current_map_of),
        CloseAction::RemoveSession(_) | CloseAction::Nothing => Vec::new(),
    }
}

pub(crate) fn run_critical<F: FnOnce()>(name: &str, on_panic: &dyn Fn(&str), f: F) {
    if panic::catch_unwind(AssertUnwindSafe(f)).is_err() {
        on_panic(name);
    }
}
