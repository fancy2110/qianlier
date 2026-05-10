use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

pub static ACTIVE_CONNECTIONS: AtomicUsize = AtomicUsize::new(0);
pub static BYTES_UPLOADED: AtomicU64 = AtomicU64::new(0);
pub static BYTES_DOWNLOADED: AtomicU64 = AtomicU64::new(0);

pub fn inc_connections() -> usize {
    ACTIVE_CONNECTIONS.fetch_add(1, Ordering::Relaxed) + 1
}

pub fn dec_connections() -> usize {
    ACTIVE_CONNECTIONS
        .fetch_sub(1, Ordering::Relaxed)
        .saturating_sub(1)
}

pub fn active_connections() -> usize {
    ACTIVE_CONNECTIONS.load(Ordering::Relaxed)
}

pub fn add_upload(bytes: u64) {
    BYTES_UPLOADED.fetch_add(bytes, Ordering::Relaxed);
}

pub fn add_download(bytes: u64) {
    BYTES_DOWNLOADED.fetch_add(bytes, Ordering::Relaxed);
}

pub fn bytes_uploaded() -> u64 {
    BYTES_UPLOADED.load(Ordering::Relaxed)
}

pub fn bytes_downloaded() -> u64 {
    BYTES_DOWNLOADED.load(Ordering::Relaxed)
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_073_741_824 {
        format!("{:.1}GB", bytes as f64 / 1_073_741_824.0)
    } else if bytes >= 1_048_576 {
        format!("{:.1}MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.1}KB", bytes as f64 / 1024.0)
    } else {
        format!("{}B", bytes)
    }
}
