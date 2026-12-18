//! Bounds the handshakes that strangers can hold open, in total and per
//! source, so that a few senders cannot keep members out.

use std::{
    collections::HashMap,
    net::{IpAddr, Ipv6Addr},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use iroh::endpoint::{Incoming, IncomingAddr};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Source {
    Ip(IpAddr),
    /// Through a relay, where the sender's address is unknown.
    Relayed,
}

impl Source {
    fn of(address: &IncomingAddr) -> Self {
        match address {
            IncomingAddr::Ip(socket) => Self::Ip(network(socket.ip())),
            _ => Self::Relayed,
        }
    }
}

/// An IPv6 host usually holds a whole /64, so it counts as one source.
fn network(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => {
            let [a, b, c, d, ..] = v6.segments();
            IpAddr::V6(Ipv6Addr::new(a, b, c, d, 0, 0, 0, 0))
        }
        v4 => v4,
    }
}

pub(crate) struct Gate {
    total: usize,
    per_source: usize,
    pending: Mutex<HashMap<Source, usize>>,
}

/// One handshake in progress. Dropping it frees the place.
pub(crate) struct Pass {
    gate: Arc<Gate>,
    source: Source,
}

impl Gate {
    pub fn new(total: usize, per_source: usize) -> Arc<Self> {
        Arc::new(Self {
            total,
            per_source,
            pending: Mutex::default(),
        })
    }

    fn pending(&self) -> MutexGuard<'_, HashMap<Source, usize>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn enter(self: &Arc<Self>, source: Source) -> Option<Pass> {
        let mut pending = self.pending();
        let all: usize = pending.values().sum();
        let count = pending.entry(source.clone()).or_insert(0);
        if all >= self.total || *count >= self.per_source {
            if *count == 0 {
                pending.remove(&source);
            }
            return None;
        }
        *count += 1;
        Some(Pass {
            gate: self.clone(),
            source,
        })
    }

    /// Whether to go on with `incoming`. A sender that has not proven its
    /// address is asked to first (a QUIC retry), so the limit per source
    /// counts addresses it can really receive at.
    pub fn admit(self: &Arc<Self>, incoming: Incoming) -> Option<(Incoming, Pass)> {
        let address = incoming.remote_addr();
        if matches!(address, IncomingAddr::Ip(_)) && !incoming.remote_addr_validated() {
            let _ = incoming.retry();
            return None;
        }
        match self.enter(Source::of(&address)) {
            Some(pass) => Some((incoming, pass)),
            None => {
                incoming.refuse();
                None
            }
        }
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        let mut pending = self.gate.pending();
        if let Some(count) = pending.get_mut(&self.source) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                pending.remove(&self.source);
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn ip(text: &str) -> Source {
        Source::Ip(network(text.parse().unwrap()))
    }

    #[test]
    fn one_source_cannot_take_every_place() {
        let gate = Gate::new(4, 2);
        let a: Vec<_> = (0..3).filter_map(|_| gate.enter(ip("192.0.2.1"))).collect();
        assert_eq!(a.len(), 2);
        // The same /64 is the same source.
        let b1 = gate.enter(ip("2001:db8::1")).unwrap();
        let b2 = gate.enter(ip("2001:db8::ffff:2")).unwrap();
        assert!(gate.enter(ip("2001:db8::3")).is_none());
        // Full in total, until one ends.
        assert!(gate.enter(ip("198.51.100.7")).is_none());
        drop(b1);
        let c = gate.enter(ip("198.51.100.7")).unwrap();
        drop((a, b2, c));
        assert!(gate.pending().is_empty());
        assert_eq!(ip("::ffff:192.0.2.1"), ip("192.0.2.1"));
    }
}
