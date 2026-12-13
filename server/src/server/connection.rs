use std::collections::HashMap;
use std::net::IpAddr;
use std::panic::{self, AssertUnwindSafe};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::server::model::events::game_event::GameEvent;
use crate::server::model::session::Session;
use crate::server::request_handler::char::disconnect_events;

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
        Some(ConnectionGuard {
            limiter: self.clone(),
            ip,
        })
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
