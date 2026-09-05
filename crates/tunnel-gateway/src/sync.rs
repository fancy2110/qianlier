//! Poison-recovering lock helpers.
//!
//! The gateway is a network-facing service: a panic while holding a lock must
//! not tear down every subsequent connection with a cascading panic. These
//! helpers recover the poisoned guard (the protected data is still structurally
//! valid for `HashMap`/`Vec` state) and log a warning once per acquisition.

use std::sync::{Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};
use tracing::warn;

/// Acquire a `Mutex` lock, recovering from poison instead of panicking.
pub(crate) fn lock<'a, T>(mutex: &'a Mutex<T>, what: &str) -> MutexGuard<'a, T> {
    mutex.lock().unwrap_or_else(|poisoned| {
        warn!(
            target: "qianlier_tunnel",
            lock = what,
            "mutex was poisoned by a previous panic; recovering the guard"
        );
        poisoned.into_inner()
    })
}

/// Acquire a `RwLock` read guard, recovering from poison instead of panicking.
pub(crate) fn read<'a, T>(lock: &'a RwLock<T>, what: &str) -> RwLockReadGuard<'a, T> {
    lock.read().unwrap_or_else(|poisoned| {
        warn!(
            target: "qianlier_tunnel",
            lock = what,
            "rwlock was poisoned by a previous panic; recovering the read guard"
        );
        poisoned.into_inner()
    })
}

/// Acquire a `RwLock` write guard, recovering from poison instead of panicking.
pub(crate) fn write<'a, T>(lock: &'a RwLock<T>, what: &str) -> RwLockWriteGuard<'a, T> {
    lock.write().unwrap_or_else(|poisoned| {
        warn!(
            target: "qianlier_tunnel",
            lock = what,
            "rwlock was poisoned by a previous panic; recovering the write guard"
        );
        poisoned.into_inner()
    })
}
