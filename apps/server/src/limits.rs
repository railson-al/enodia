//! Per-client request budgets.

use std::{
    collections::HashMap,
    hash::Hash,
    net::IpAddr,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use enodia_core::{Error, ErrorCode, Result};
use uuid::Uuid;

const CLIENTS: usize = 10_000;

/// Token bucket per key, with a bounded number of keys.
struct Buckets<K> {
    burst: f64,
    per_second: f64,
    state: Mutex<HashMap<K, (f64, Instant)>>,
}

impl<K: Hash + Eq> Buckets<K> {
    fn new(burst: u32, per_minute: u32) -> Self {
        Self {
            burst: f64::from(burst),
            per_second: f64::from(per_minute) / 60.0,
            state: Mutex::default(),
        }
    }

    fn take(&self, key: K, now: Instant) -> Result<()> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let level = |(left, at): (f64, Instant)| {
            (left + now.duration_since(at).as_secs_f64() * self.per_second).min(self.burst)
        };
        if state.len() >= CLIENTS {
            state.retain(|_, bucket| level(*bucket) < self.burst);
        }
        let left = state.get(&key).map_or(self.burst, |bucket| level(*bucket));
        if left < 1.0 || (state.len() >= CLIENTS && !state.contains_key(&key)) {
            return Err(Error {
                retryable: true,
                ..Error::new(
                    ErrorCode::LimitExceeded,
                    "Too many requests. Try again in a moment.",
                )
            });
        }
        state.insert(key, (left - 1.0, now));
        Ok(())
    }
}

pub struct RateLimits {
    /// Requests without a token: login, setup and pairing.
    anonymous: Buckets<IpAddr>,
    devices: Buckets<Uuid>,
}

impl Default for RateLimits {
    fn default() -> Self {
        Self {
            anonymous: Buckets::new(60, 60),
            devices: Buckets::new(200, 1200),
        }
    }
}

fn group(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        // One IPv6 customer controls at least a whole /64.
        IpAddr::V6(ip) => IpAddr::V6((u128::from(ip) & !(u128::MAX >> 64)).into()),
        v4 => v4,
    }
}

impl RateLimits {
    pub fn anonymous(&self, ip: IpAddr) -> Result<()> {
        self.anonymous.take(group(ip), Instant::now())
    }

    pub fn device(&self, id: Uuid) -> Result<()> {
        self.devices.take(id, Instant::now())
    }
}

/// Longest time a request may take, long polls included.
pub const REQUEST: Duration = Duration::from_secs(60);
pub const LONG_POLL: Duration = Duration::from_secs(25);
pub const CONCURRENT: usize = 512;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn budgets_refill_and_are_independent() {
        let buckets = Buckets::new(2, 60);
        let start = Instant::now();
        buckets.take(1, start).unwrap();
        buckets.take(1, start).unwrap();
        assert!(buckets.take(1, start).unwrap_err().retryable);
        buckets.take(2, start).unwrap();
        buckets.take(1, start + Duration::from_secs(1)).unwrap();
        assert!(buckets.take(1, start + Duration::from_secs(1)).is_err());
    }
}
