use std::net::IpAddr;

use crate::server::model::events::game_event::GameEvent;
use crate::server::model::session::Session;

#[derive(Clone)]
pub struct ConnectionLimiter;

pub struct ConnectionGuard;

impl ConnectionLimiter {
    pub fn new(max_total: usize, max_per_ip: usize) -> Self {
        let _ = (max_total, max_per_ip);
        ConnectionLimiter
    }

    pub fn try_acquire(&self, ip: IpAddr) -> Option<ConnectionGuard> {
        let _ = ip;
        todo!()
    }

    pub fn active(&self) -> usize {
        todo!()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloseAction {
    LeaveGame { account_id: u32, char_id: u32 },
    RemoveSession(u32),
    Nothing,
}

pub(crate) fn on_connection_closed(connection_id: u64, session: Option<&Session>) -> CloseAction {
    let _ = (connection_id, session);
    todo!()
}

pub(crate) fn close_events(
    action: &CloseAction,
    current_map_of: impl FnOnce(u32) -> Option<(String, u8)>,
) -> Vec<(GameEvent, usize)> {
    let _ = (action, current_map_of);
    todo!()
}

pub(crate) fn run_critical<F: FnOnce()>(name: &str, on_panic: &dyn Fn(&str), f: F) {
    let _ = (name, on_panic, f);
    todo!()
}
