//! What one client may take: requests per second and connections.

use std::collections::HashMap;
use std::hash::Hash;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::time::Instant;

/// Requests per key: a burst of `burst`, then `per_second`.
#[derive(Debug)]
pub(crate) struct Rate<K> {
    per_second: f64,
    burst: f64,
    left: Mutex<HashMap<K, (f64, Instant)>>,
}

impl<K: Eq + Hash> Rate<K> {
    pub(crate) fn new(per_second: f64, burst: f64) -> Self {
        Self {
            per_second,
            burst,
            left: Mutex::default(),
        }
    }

    /// Whether `key` may ask once more now.
    pub(crate) fn allows(&self, key: K) -> bool {
        let now = Instant::now();
        let mut left = self.left.lock().unwrap_or_else(PoisonError::into_inner);
        let refilled = |(tokens, at): (f64, Instant)| {
            let since = now.duration_since(at).as_secs_f64();
            (tokens + since * self.per_second).min(self.burst)
        };
        // A full bucket says nothing: the map holds the active keys only.
        left.retain(|_, bucket| refilled(*bucket) < self.burst);
        let tokens = left.get(&key).copied().map_or(self.burst, refilled);
        let allowed = tokens >= 1.0;
        left.insert(key, (if allowed { tokens - 1.0 } else { tokens }, now));
        allowed
    }
}

/// The open connections, in all and per address: one guest on the Wi-Fi
/// cannot take them all.
#[derive(Debug, Clone, Default)]
pub(crate) struct Connections(Arc<Mutex<HashMap<IpAddr, usize>>>);

pub(crate) const CONNECTIONS_MAX: usize = 32;
pub(crate) const CONNECTIONS_PER_ADDRESS: usize = 12;

/// A connection counted until it is dropped.
#[derive(Debug)]
pub(crate) struct Slot {
    all: Connections,
    address: IpAddr,
}

impl Connections {
    pub(crate) fn take(&self, address: IpAddr) -> Option<Slot> {
        let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let own = open.get(&address).copied().unwrap_or_default();
        if own >= CONNECTIONS_PER_ADDRESS || open.values().sum::<usize>() >= CONNECTIONS_MAX {
            return None;
        }
        open.insert(address, own + 1);
        Some(Slot {
            all: self.clone(),
            address,
        })
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut open = self.all.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(own) = open.get_mut(&self.address) {
            *own -= 1;
            if *own == 0 {
                open.remove(&self.address);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a_burst_then_the_rate() {
        let rate = Rate::new(20.0, 20.0);
        assert!((0..20).all(|_| rate.allows(1)));
        assert!(!rate.allows(1));
        assert!(rate.allows(2), "each device has its own");
        tokio::time::advance(Duration::from_millis(101)).await;
        assert!(rate.allows(1) && rate.allows(1));
        assert!(!rate.allows(1));
        tokio::time::advance(Duration::from_secs(10)).await;
        assert!((0..20).all(|_| rate.allows(1)));
        assert!(!rate.allows(1));
        assert_eq!(rate.left.lock().unwrap().len(), 1, "2 is forgotten");
    }

    #[test]
    fn connections_per_address_and_in_all() {
        let ip = |n: u8| IpAddr::from([192, 168, 1, n]);
        let all = Connections::default();
        let mut slots: Vec<Slot> = (0..CONNECTIONS_PER_ADDRESS)
            .map(|_| all.take(ip(1)).unwrap())
            .collect();
        assert!(all.take(ip(1)).is_none());
        slots.extend((2..).map_while(|n| all.take(ip(n))));
        assert_eq!(slots.len(), CONNECTIONS_MAX);
        slots.remove(0);
        assert!(all.take(ip(1)).is_some());
        slots.clear();
        assert!(all.0.lock().unwrap().is_empty());
    }
}
