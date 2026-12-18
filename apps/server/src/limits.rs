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

/// Token bucket per key, with a bounded number of keys. A full table evicts
/// the least recently used key rather than refusing new ones: refusing would
/// let whoever holds many keys lock everyone else out.
struct Buckets<K> {
    burst: f64,
    per_second: f64,
    capacity: usize,
    state: Mutex<HashMap<K, (f64, Instant)>>,
}

impl<K: Hash + Eq + Copy> Buckets<K> {
    fn new(burst: u32, per_minute: u32) -> Self {
        Self::with_capacity(burst, per_minute, CLIENTS)
    }

    fn with_capacity(burst: u32, per_minute: u32, capacity: usize) -> Self {
        Self {
            burst: f64::from(burst),
            per_second: f64::from(per_minute) / 60.0,
            capacity,
            state: Mutex::default(),
        }
    }

    fn take(&self, key: K, now: Instant) -> Result<()> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let level = |(left, at): (f64, Instant)| {
            (left + now.duration_since(at).as_secs_f64() * self.per_second).min(self.burst)
        };
        if state.len() >= self.capacity && !state.contains_key(&key) {
            // A full bucket is the same as no bucket.
            state.retain(|_, bucket| level(*bucket) < self.burst);
            if state.len() >= self.capacity {
                let oldest = state.iter().min_by_key(|(_, (_, at))| *at).map(|(k, _)| *k);
                if let Some(oldest) = oldest {
                    state.remove(&oldest);
                }
            }
        }
        let left = state.get(&key).map_or(self.burst, |bucket| level(*bucket));
        if left < 1.0 {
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
    /// The same, shared by a whole IPv6 /48, so that one allocation cannot
    /// pass for thousands of clients.
    prefixes: Buckets<IpAddr>,
    devices: Buckets<Uuid>,
}

impl Default for RateLimits {
    fn default() -> Self {
        Self {
            anonymous: Buckets::new(60, 60),
            prefixes: Buckets::new(240, 240),
            devices: Buckets::new(200, 1200),
        }
    }
}

/// The key of one client: an IPv4 address or an IPv6 /64.
pub(crate) fn group(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        // One IPv6 customer controls at least a whole /64.
        IpAddr::V6(ip) => IpAddr::V6((u128::from(ip) & !(u128::MAX >> 64)).into()),
        v4 => v4,
    }
}

/// The IPv6 /48 around a client, which one party often holds whole.
fn prefix(ip: IpAddr) -> Option<IpAddr> {
    match ip.to_canonical() {
        IpAddr::V6(ip) => Some(IpAddr::V6((u128::from(ip) & !(u128::MAX >> 48)).into())),
        IpAddr::V4(_) => None,
    }
}

impl RateLimits {
    pub fn anonymous(&self, ip: IpAddr) -> Result<()> {
        let now = Instant::now();
        if let Some(prefix) = prefix(ip) {
            self.prefixes.take(prefix, now)?;
        }
        self.anonymous.take(group(ip), now)
    }

    pub fn device(&self, id: Uuid) -> Result<()> {
        self.devices.take(id, Instant::now())
    }
}

/// Requests in progress per client, so that a few clients cannot take every
/// slot of the server, for example with bodies that never finish.
pub struct Slots {
    clients: Mutex<HashMap<IpAddr, usize>>,
    prefixes: Mutex<HashMap<IpAddr, usize>>,
    per_client: usize,
    per_prefix: usize,
}

impl Default for Slots {
    fn default() -> Self {
        Self::new(PER_CLIENT, PER_PREFIX)
    }
}

fn enter(map: &Mutex<HashMap<IpAddr, usize>>, key: IpAddr, cap: usize) -> bool {
    let mut map = map.lock().unwrap_or_else(PoisonError::into_inner);
    let count = map.entry(key).or_insert(0);
    if *count >= cap {
        return false;
    }
    *count += 1;
    true
}

fn leave(map: &Mutex<HashMap<IpAddr, usize>>, key: IpAddr) {
    let mut map = map.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(count) = map.get_mut(&key) {
        *count = count.saturating_sub(1);
        if *count == 0 {
            map.remove(&key);
        }
    }
}

impl Slots {
    fn new(per_client: usize, per_prefix: usize) -> Self {
        Self {
            clients: Mutex::default(),
            prefixes: Mutex::default(),
            per_client,
            per_prefix,
        }
    }

    /// A slot for a request of `ip`, or `None` when it has too many running.
    pub fn take(&self, ip: IpAddr) -> Option<Slot<'_>> {
        let client = group(ip);
        let prefix = prefix(ip);
        if let Some(prefix) = prefix
            && !enter(&self.prefixes, prefix, self.per_prefix)
        {
            return None;
        }
        if !enter(&self.clients, client, self.per_client) {
            if let Some(prefix) = prefix {
                leave(&self.prefixes, prefix);
            }
            return None;
        }
        Some(Slot {
            slots: self,
            client,
            prefix,
        })
    }
}

pub struct Slot<'a> {
    slots: &'a Slots,
    client: IpAddr,
    prefix: Option<IpAddr>,
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        leave(&self.slots.clients, self.client);
        if let Some(prefix) = self.prefix {
            leave(&self.slots.prefixes, prefix);
        }
    }
}

/// Longest time a request may take, long polls included.
pub const REQUEST: Duration = Duration::from_secs(60);
pub const LONG_POLL: Duration = Duration::from_secs(25);
pub const CONCURRENT: usize = 512;
/// Requests one client (an IPv4 address or an IPv6 /64) may run at once.
pub const PER_CLIENT: usize = 32;
/// The same for a whole IPv6 /48.
pub const PER_PREFIX: usize = 96;
/// Longest time to receive a request body, apart from the time to answer it.
pub const BODY_READ: Duration = Duration::from_secs(30);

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

    #[test]
    fn a_full_table_evicts_instead_of_refusing() {
        let buckets = Buckets::with_capacity(60, 60, 100);
        let start = Instant::now();
        // Every key is kept below its burst, so none refills.
        for key in 0..100 {
            buckets.take(key, start).unwrap();
        }
        let later = start + Duration::from_millis(500);
        buckets.take(1000, later).unwrap();
        buckets.take(1001, later).unwrap();
        let state = buckets.state.lock().unwrap();
        assert_eq!(state.len(), 100);
        assert!(state.contains_key(&1000) && state.contains_key(&1001));
    }

    #[test]
    fn many_ipv6_networks_of_one_prefix_share_a_budget() {
        let limits = RateLimits::default();
        let network = |n: u128| IpAddr::V6((0x2001_0db8_0001_u128 << 80 | n << 64 | 1).into());
        let mut refused = false;
        for n in 0..400 {
            refused |= limits.anonymous(network(n)).is_err();
        }
        assert!(refused);
        // Another /48 and IPv4 clients are not affected.
        let other: IpAddr = "2001:db8:2::1".parse().unwrap();
        limits.anonymous(other).unwrap();
        limits.anonymous("192.0.2.1".parse().unwrap()).unwrap();
    }

    #[test]
    fn slots_are_per_client_and_released() {
        let slots = Slots::new(2, 3);
        let a: IpAddr = "192.0.2.1".parse().unwrap();
        let b: IpAddr = "192.0.2.2".parse().unwrap();
        let first = slots.take(a).unwrap();
        let second = slots.take(a).unwrap();
        assert!(slots.take(a).is_none());
        assert!(slots.take(b).is_some());
        drop(first);
        assert!(slots.take(a).is_some());

        // Networks of one /48 share a cap too.
        let v6 = |n: u128| IpAddr::V6((0x2001_0db8_0001_u128 << 80 | n << 64).into());
        let held: Vec<_> = (0..3).filter_map(|n| slots.take(v6(n))).collect();
        assert_eq!(held.len(), 3);
        assert!(slots.take(v6(9)).is_none());
        drop(held);
        assert!(slots.take(v6(9)).is_some());
        drop(second);
        assert!(slots.clients.lock().unwrap().is_empty());
    }
}
