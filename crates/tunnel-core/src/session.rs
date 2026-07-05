use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

// ---------------------------------------------------------------------------
// Session identifier
// ---------------------------------------------------------------------------

/// Opaque session ID (UUID v7 for time-ordered sort).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SessionId(pub String);

impl SessionId {
    pub fn new() -> Self {
        Self(uuid::Uuid::now_v7().to_string())
    }
}

impl std::fmt::Display for SessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

// ---------------------------------------------------------------------------
// Session state machine
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionState {
    /// Noise / TLS handshake in progress.
    Handshaking,
    /// Session active, streams can be opened.
    Active,
    /// Received GoAway – no new streams; drain existing.
    Draining,
    /// Session closed.
    Closed,
}

// ---------------------------------------------------------------------------
// Per-stream state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StreamState {
    #[default]
    Opening,
    Open,
    HalfClosed,
    Closed,
}

// ---------------------------------------------------------------------------
// Session metadata (non-wire, runtime bookkeeping)
// ---------------------------------------------------------------------------

/// Runtime bookkeeping for an active tunnel session.
///
/// This is not serialised on the wire – it represents the desktop-side
/// view of a connected device.
#[derive(Debug)]
pub struct TunnelSession {
    pub session_id: SessionId,
    pub device_id: String,
    pub state: SessionState,
    pub created_at: Instant,
    pub last_activity: Instant,
    pub bytes_sent: AtomicU64,
    pub bytes_recv: AtomicU64,
    pub active_streams: AtomicU64,
}

impl TunnelSession {
    pub fn new(device_id: String) -> Self {
        Self {
            session_id: SessionId::new(),
            device_id,
            state: SessionState::Handshaking,
            created_at: Instant::now(),
            last_activity: Instant::now(),
            bytes_sent: AtomicU64::new(0),
            bytes_recv: AtomicU64::new(0),
            active_streams: AtomicU64::new(0),
        }
    }

    pub fn touch(&mut self) {
        self.last_activity = Instant::now();
    }

    pub fn is_idle(&self, idle_timeout: std::time::Duration) -> bool {
        self.last_activity.elapsed() > idle_timeout
    }

    pub fn add_bytes_sent(&self, n: u64) {
        self.bytes_sent.fetch_add(n, Ordering::Relaxed);
    }

    pub fn add_bytes_recv(&self, n: u64) {
        self.bytes_recv.fetch_add(n, Ordering::Relaxed);
    }

    pub fn inc_streams(&self) {
        self.active_streams.fetch_add(1, Ordering::Relaxed);
    }

    pub fn dec_streams(&self) {
        self.active_streams.fetch_sub(1, Ordering::Relaxed);
    }
}
