//! Memory a quiet server gives back. Two minutes after the last request closes (IDLE_RELEASE_SECONDS),
//! SQLite's page caches are released (PRAGMA shrink_memory). The timer is armed by requests ending,
//! never by a clock: a server nobody uses wakes up for nothing.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::Duration;

use tokio::sync::Notify;

pub struct Idle {
    in_flight: AtomicI64,
    /// Bumped by every request that ends; a sleeper that sees it changed starts over.
    epoch: AtomicU64,
    wake: Notify,
}

impl Idle {
    pub fn new() -> Arc<Self> {
        Arc::new(Self { in_flight: AtomicI64::new(0), epoch: AtomicU64::new(0), wake: Notify::new() })
    }

    pub fn begin(&self) {
        self.in_flight.fetch_add(1, Ordering::SeqCst);
    }

    pub fn end(&self) {
        self.in_flight.fetch_sub(1, Ordering::SeqCst);
        self.epoch.fetch_add(1, Ordering::SeqCst);
        self.wake.notify_one();
    }

    /// Runs `release` once after each quiet spell of `after`.
    pub fn spawn(self: &Arc<Self>, after: Duration, release: impl Fn() + Send + Sync + 'static) {
        let me = Arc::clone(self);
        tokio::spawn(async move {
            loop {
                // sleep until a request has ended since the last release
                me.wake.notified().await;
                loop {
                    let seen = me.epoch.load(Ordering::SeqCst);
                    tokio::time::sleep(after).await;
                    if me.in_flight.load(Ordering::SeqCst) == 0 && me.epoch.load(Ordering::SeqCst) == seen {
                        break;
                    }
                }
                release();
            }
        });
    }
}

pub fn after() -> Duration {
    Duration::from_secs(crate::config::env_num("IDLE_RELEASE_SECONDS", 120_u64).max(10))
}
