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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_bytes() {
        assert_eq!(format_bytes(0), "0B");
        assert_eq!(format_bytes(512), "512B");
        assert_eq!(format_bytes(1024), "1.0KB");
        assert_eq!(format_bytes(1_048_576), "1.0MB");
        assert_eq!(format_bytes(1_073_741_824), "1.0GB");
        assert_eq!(format_bytes(2_684_354_560), "2.5GB");
    }

    #[test]
    fn test_connection_counter() {
        assert_eq!(inc_connections(), 1);
        assert_eq!(inc_connections(), 2);
        assert_eq!(active_connections(), 2);
        assert_eq!(dec_connections(), 1);
        assert_eq!(active_connections(), 1);
        assert_eq!(dec_connections(), 0);
        assert_eq!(active_connections(), 0);
    }

    #[test]
    fn test_byte_counters() {
        add_upload(100);
        add_upload(200);
        add_download(500);
        assert_eq!(bytes_uploaded(), 300);
        assert_eq!(bytes_downloaded(), 500);
    }
}
