use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// Session identifier
// ---------------------------------------------------------------------------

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
// Reconnect token
// ---------------------------------------------------------------------------

/// Opaque token that lets a mobile client resume a session after
/// a temporary disconnection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconnectToken {
    pub session_id: SessionId,
    pub device_id: String,
    /// Secret bytes — validated by the desktop on reconnection.
    pub secret: Vec<u8>,
    /// Unix timestamp (ms) when this token expires.
    pub expires_at: u64,
}

impl ReconnectToken {
    const TOKEN_TTL_MS: u64 = 300_000; // 5 minutes
    const SECRET_LEN: usize = 32;

    /// Create a new reconnect token for a session.
    pub fn new(session_id: SessionId, device_id: String) -> Self {
        use sha2::{Digest, Sha256};
        let now = current_timestamp_ms();
        let seed = format!("{}-{}-{}", session_id.0, device_id, now);
        let hash = Sha256::digest(seed.as_bytes());
        let mut secret = vec![0u8; Self::SECRET_LEN];
        secret.copy_from_slice(&hash[..Self::SECRET_LEN]);
        Self {
            session_id,
            device_id,
            secret,
            expires_at: now + Self::TOKEN_TTL_MS,
        }
    }

    /// Check if this token is still valid.
    pub fn is_valid(&self) -> bool {
        current_timestamp_ms() < self.expires_at
    }

    /// Verify a claimed secret against this token (constant-time).
    pub fn verify_secret(&self, claimed: &[u8]) -> bool {
        use crate::crypto::constant_time_eq;
        claimed.len() == self.secret.len() && constant_time_eq(&self.secret, claimed)
    }

    /// Extend the token's TTL.
    pub fn refresh(&mut self) {
        self.expires_at = current_timestamp_ms() + Self::TOKEN_TTL_MS;
    }
}

// ---------------------------------------------------------------------------
// Session state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionState {
    Handshaking,
    Active,
    Draining,
    Closed,
}

// ---------------------------------------------------------------------------
// Stream state (with bi-directional half-close)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StreamState {
    #[default]
    Opening,
    Open,
    /// Local side sent FIN, remote may still send data.
    HalfClosedLocal,
    /// Remote sent FIN, local may still send data.
    HalfClosedRemote,
    Closed,
}

impl StreamState {
    /// Can the local side still send data?
    pub fn can_send(self) -> bool {
        matches!(
            self,
            StreamState::Opening | StreamState::Open | StreamState::HalfClosedRemote
        )
    }

    /// Can the local side still receive data?
    pub fn can_recv(self) -> bool {
        matches!(
            self,
            StreamState::Opening | StreamState::Open | StreamState::HalfClosedLocal
        )
    }
}

// ---------------------------------------------------------------------------
// Session metadata (runtime bookkeeping)
// ---------------------------------------------------------------------------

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
    /// Reconnect token, populated when session becomes Active.
    pub reconnect_token: Option<ReconnectToken>,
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
            reconnect_token: None,
        }
    }

    pub fn touch(&mut self) {
        self.last_activity = Instant::now();
    }

    pub fn is_idle(&self, idle_timeout: Duration) -> bool {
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

    /// Generate a reconnect token for this session (desktop side).
    pub fn generate_reconnect_token(&mut self) -> ReconnectToken {
        let token = ReconnectToken::new(self.session_id.clone(), self.device_id.clone());
        self.reconnect_token = Some(token.clone());
        token
    }
}

fn current_timestamp_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_id_generates_unique_ids() {
        let a = SessionId::new();
        let b = SessionId::new();
        assert_ne!(a, b);
    }

    #[test]
    fn reconnect_token_roundtrip() {
        let sid = SessionId::new();
        let token = ReconnectToken::new(sid.clone(), "dev-1".into());
        assert_eq!(token.session_id, sid);
        assert_eq!(token.device_id, "dev-1");
        assert!(token.is_valid());
        assert!(token.verify_secret(&token.secret));
        assert!(!token.verify_secret(b"wrong-secret"));
    }

    #[test]
    fn stream_state_half_close() {
        let state = StreamState::Open;
        assert!(state.can_send());
        assert!(state.can_recv());

        let local_fin = StreamState::HalfClosedLocal;
        assert!(!local_fin.can_send());
        assert!(local_fin.can_recv());

        let remote_fin = StreamState::HalfClosedRemote;
        assert!(remote_fin.can_send());
        assert!(!remote_fin.can_recv());

        let closed = StreamState::Closed;
        assert!(!closed.can_send());
        assert!(!closed.can_recv());
    }

    #[test]
    fn session_tracks_streams_and_bytes() {
        let mut session = TunnelSession::new("test-device".into());
        session.inc_streams();
        session.inc_streams();
        assert_eq!(session.active_streams.load(Ordering::Relaxed), 2);
        session.dec_streams();
        assert_eq!(session.active_streams.load(Ordering::Relaxed), 1);

        session.add_bytes_sent(100);
        session.add_bytes_recv(200);
        assert_eq!(session.bytes_sent.load(Ordering::Relaxed), 100);
        assert_eq!(session.bytes_recv.load(Ordering::Relaxed), 200);
    }
}

impl Clone for TunnelSession {
    fn clone(&self) -> Self {
        Self {
            session_id: self.session_id.clone(),
            device_id: self.device_id.clone(),
            state: self.state,
            created_at: self.created_at,
            last_activity: self.last_activity,
            bytes_sent: AtomicU64::new(self.bytes_sent.load(Ordering::Relaxed)),
            bytes_recv: AtomicU64::new(self.bytes_recv.load(Ordering::Relaxed)),
            active_streams: AtomicU64::new(self.active_streams.load(Ordering::Relaxed)),
            reconnect_token: self.reconnect_token.clone(),
        }
    }
}
