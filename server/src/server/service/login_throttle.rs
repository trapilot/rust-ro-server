use std::collections::HashMap;
use std::net::IpAddr;

pub const MAX_TRACKED_IPS: usize = 10_000;

pub struct LoginThrottle {
    max_failed_attempts: u32,
    window_ms: u128,
    lockout_ms: u128,
    entries: HashMap<IpAddr, Entry>,
}

struct Entry {
    failures: Vec<u128>,
    blocked_until: u128,
}

impl LoginThrottle {
    pub fn new(max_failed_attempts: u32, window_secs: u64, lockout_secs: u64) -> Self {
        LoginThrottle {
            max_failed_attempts,
            window_ms: window_secs as u128 * 1000,
            lockout_ms: lockout_secs as u128 * 1000,
            entries: HashMap::new(),
        }
    }

    pub fn is_blocked(&mut self, _ip: IpAddr, _now_ms: u128) -> bool {
        todo!()
    }

    pub fn record_failure(&mut self, _ip: IpAddr, _now_ms: u128) {
        todo!()
    }

    pub fn record_success(&mut self, _ip: IpAddr) {
        todo!()
    }

    pub fn tracked_entries(&self) -> usize {
        self.entries.len()
    }
}
