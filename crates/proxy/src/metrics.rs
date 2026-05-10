use std::sync::atomic::{AtomicUsize, Ordering};

pub static ACTIVE_CONNECTIONS: AtomicUsize = AtomicUsize::new(0);

pub fn inc_connections() -> usize {
    ACTIVE_CONNECTIONS.fetch_add(1, Ordering::Relaxed) + 1
}

pub fn dec_connections() -> usize {
    ACTIVE_CONNECTIONS.fetch_sub(1, Ordering::Relaxed).saturating_sub(1)
}

pub fn active_connections() -> usize {
    ACTIVE_CONNECTIONS.load(Ordering::Relaxed)
}
