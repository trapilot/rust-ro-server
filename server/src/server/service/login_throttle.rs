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

    pub fn is_blocked(&mut self, ip: IpAddr, now_ms: u128) -> bool {
        self.entries.get(&ip).is_some_and(|entry| entry.blocked_until > now_ms)
    }

    pub fn record_failure(&mut self, ip: IpAddr, now_ms: u128) {
        if self.entries.len() > MAX_TRACKED_IPS {
            self.evict_expired(now_ms);
        }
        if !self.entries.contains_key(&ip) && self.entries.len() > MAX_TRACKED_IPS {
            return;
        }
        let window_start = now_ms.saturating_sub(self.window_ms);
        let entry = self.entries.entry(ip).or_insert(Entry {
            failures: Vec::new(),
            blocked_until: 0,
        });
        entry.failures.retain(|failed_at| *failed_at > window_start);
        entry.failures.push(now_ms);
        if entry.failures.len() >= self.max_failed_attempts as usize {
            entry.blocked_until = now_ms + self.lockout_ms;
            entry.failures.clear();
        }
    }

    pub fn record_success(&mut self, ip: IpAddr) {
        self.entries.remove(&ip);
    }

    pub fn tracked_entries(&self) -> usize {
        self.entries.len()
    }

    fn evict_expired(&mut self, now_ms: u128) {
        let window_start = now_ms.saturating_sub(self.window_ms);
        self.entries
            .retain(|_, entry| entry.blocked_until > now_ms || entry.failures.iter().any(|failed_at| *failed_at > window_start));
    }
}
