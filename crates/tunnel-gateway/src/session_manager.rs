use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock, atomic::Ordering};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

/// How many failed pairing confirmations are tolerated within
/// [`PAIRING_ATTEMPT_WINDOW`] before further attempts are rejected. Pairing
/// codes are six decimal digits, so unthrottled guessing makes brute force
/// feasible inside the 120-second pairing window.
const PAIRING_MAX_FAILED_ATTEMPTS: usize = 20;
const PAIRING_ATTEMPT_WINDOW: Duration = Duration::from_secs(60);
use tracing::{debug, info, warn};

use rand::Rng;

use tunnel_core::session::{ReconnectToken, SessionId, TunnelSession};
use tunnel_core::types::DeviceId;

use crate::sync;

// ---------------------------------------------------------------------------
// Device persistence file
// ---------------------------------------------------------------------------

const DEVICES_FILE: &str = "devices.json";

// ---------------------------------------------------------------------------
// Device info
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DeviceInfo {
    pub device_id: DeviceId,
    pub device_name: String,
    /// Hex-encoded X25519 public key for Noise authentication.
    pub public_key_hex: Option<String>,
    pub paired_at: chrono::DateTime<chrono::Utc>,
    pub last_seen: chrono::DateTime<chrono::Utc>,
}

// ---------------------------------------------------------------------------
// Pairing session
// ---------------------------------------------------------------------------

/// A time-limited pairing session with a one-time code.
#[derive(Debug, Clone)]
pub struct PairingSession {
    /// 6-digit pairing code displayed to the user.
    pub code: String,
    /// When this pairing session expires.
    pub expires_at: Instant,
    /// Optional device name provided by the connecting client.
    pub device_name: Option<String>,
}

// ---------------------------------------------------------------------------
// Session info
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct SessionInfo {
    pub session_id: SessionId,
    pub device_id: String,
    pub state: tunnel_core::session::SessionState,
    pub bytes_recv: u64,
    pub bytes_sent: u64,
    pub active_streams: u64,
    pub elapsed: std::time::Duration,
}

// ---------------------------------------------------------------------------
// Persisted device registry (JSON file)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default)]
struct PersistedDeviceEntry {
    device_id: String,
    device_name: String,
    public_key_hex: Option<String>,
    paired_at: String,
    last_seen: String,
}

// ---------------------------------------------------------------------------
// SessionManager
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct LiveSession {
    session: TunnelSession,
    cancel: CancellationToken,
}

/// Dropping a connection removes only its own registration. Revocation may
/// already have removed it while another connection was being accepted.
pub(crate) struct Connection {
    manager: Arc<SessionManager>,
    pub(crate) id: SessionId,
    pub(crate) device: DeviceId,
    pub(crate) name: String,
    pub(crate) cancel: CancellationToken,
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.manager.remove(&self.id);
    }
}

impl Connection {
    pub(crate) fn received(&self, bytes: usize) {
        if let Some(live) = sync::read(&self.manager.sessions, "sessions").get(&self.id.0) {
            live.session.add_bytes_recv(bytes as u64);
        }
    }
    pub(crate) fn sent(&self, bytes: usize) {
        if let Some(live) = sync::read(&self.manager.sessions, "sessions").get(&self.id.0) {
            live.session.add_bytes_sent(bytes as u64);
        }
    }

    /// Serialize reservations across sessions so a device cannot exceed
    /// its limit by opening multiple TLS connections.
    pub(crate) fn reserve(&self, limit: u64) -> Option<StreamSlot<'_>> {
        let sessions = sync::write(&self.manager.sessions, "sessions");
        let active: u64 = sessions
            .values()
            .filter(|l| l.session.device_id == self.device.0)
            .map(|l| l.session.active_streams.load(Ordering::Relaxed))
            .sum();
        if active >= limit {
            return None;
        }
        sessions.get(&self.id.0)?.session.inc_streams();
        Some(StreamSlot(self))
    }
}
pub(crate) struct StreamSlot<'a>(&'a Connection);
impl Drop for StreamSlot<'_> {
    fn drop(&mut self) {
        if let Some(live) = sync::read(&self.0.manager.sessions, "sessions").get(&self.0.id.0) {
            live.session.dec_streams();
        }
    }
}

/// Manages paired devices and active tunnel sessions with disk persistence.
#[derive(Debug)]
pub struct SessionManager {
    authorized: RwLock<HashMap<String, DeviceInfo>>,
    sessions: RwLock<HashMap<String, LiveSession>>,
    persist: Mutex<()>,
    /// Reconnect tokens for session resumption.
    reconnect_tokens: RwLock<HashMap<String, ReconnectToken>>,
    /// Time-limited pairing sessions keyed by pairing code.
    pairing_sessions: RwLock<HashMap<String, PairingSession>>,
    /// Recent failed pairing confirmations, used to throttle code guessing.
    pairing_failures: RwLock<Vec<Instant>>,
    data_dir: Option<PathBuf>,
}

impl SessionManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Create with a data directory for persistence.
    pub fn with_data_dir(data_dir: PathBuf) -> Self {
        let mgr = Self {
            authorized: RwLock::new(HashMap::new()),
            sessions: RwLock::new(HashMap::new()),
            persist: Mutex::new(()),
            reconnect_tokens: RwLock::new(HashMap::new()),
            pairing_sessions: RwLock::new(HashMap::new()),
            pairing_failures: RwLock::new(Vec::new()),
            data_dir: Some(data_dir.clone()),
        };
        mgr.load_from_disk(&data_dir);
        mgr
    }

    // ── Device management ──

    /// Check if a device is authorized to connect.
    pub fn is_device_authorized(&self, device_id: &DeviceId) -> bool {
        sync::read(&self.authorized, "authorized_devices").contains_key(&device_id.0)
    }

    /// Add an authorized device.
    pub fn authorize_device(&self, device_id: DeviceId, name: String) {
        let device_id_for_log = device_id.0.clone();
        let name_for_log = name.clone();
        {
            let mut auth = sync::write(&self.authorized, "authorized_devices");
            let now = chrono::Utc::now();
            auth.insert(
                device_id.0.clone(),
                DeviceInfo {
                    device_id,
                    device_name: name,
                    public_key_hex: None,
                    paired_at: now,
                    last_seen: now,
                },
            );
        }
        self.save_to_disk();
        info!(
            target: "qianlier_tunnel",
            device_id = %device_id_for_log,
            device_name = %name_for_log,
            has_public_key = false,
            "tunnel.device.authorized"
        );
    }

    /// Authorize a device with a Noise public key.
    pub fn authorize_device_with_key(
        &self,
        device_id: DeviceId,
        name: String,
        public_key_hex: String,
    ) -> DeviceInfo {
        let now = chrono::Utc::now();
        let info = DeviceInfo {
            device_id,
            device_name: name,
            public_key_hex: Some(public_key_hex),
            paired_at: now,
            last_seen: now,
        };
        {
            let mut auth = sync::write(&self.authorized, "authorized_devices");
            auth.insert(info.device_id.0.clone(), info.clone());
        }
        self.save_to_disk();
        info!(
            target: "qianlier_tunnel",
            device_id = %info.device_id.0,
            device_name = %info.device_name,
            has_public_key = true,
            "tunnel.device.authorized"
        );
        info
    }

    /// Revoke a device authorization.
    pub fn revoke_device(&self, device_id: &DeviceId) {
        self.revoke_if_current(device_id, None);
    }

    pub fn revoke_if_current(&self, device_id: &DeviceId, paired_at: Option<&str>) -> bool {
        // Lock order is authorization → sessions → tokens, also used by admission.
        let mut auth = sync::write(&self.authorized, "authorized_devices");
        if let Some(expected) = paired_at
            && !auth
                .get(&device_id.0)
                .is_some_and(|d| d.paired_at.to_rfc3339() == expected)
        {
            return false;
        }
        if auth.remove(&device_id.0).is_some() {
            sync::write(&self.sessions, "sessions").retain(|_, live| {
                if live.session.device_id == device_id.0 {
                    live.cancel.cancel();
                    false
                } else {
                    true
                }
            });
            sync::write(&self.reconnect_tokens, "reconnect_tokens")
                .retain(|_, t| t.device_id != device_id.0);
            drop(auth);
            self.save_to_disk();
            info!(
                target: "qianlier_tunnel",
                device_id = %device_id.0,
                "tunnel.device.revoked"
            );
        }
        true
    }

    /// List authorized devices.
    pub fn authorized_devices(&self) -> Vec<DeviceInfo> {
        sync::read(&self.authorized, "authorized_devices")
            .values()
            .cloned()
            .collect()
    }

    /// Get device info by ID.
    pub fn device_info(&self, device_id: &DeviceId) -> Option<DeviceInfo> {
        sync::read(&self.authorized, "authorized_devices")
            .get(&device_id.0)
            .cloned()
    }

    /// Get the Noise public key for a device.
    pub fn device_public_key(&self, device_id: &DeviceId) -> Option<Vec<u8>> {
        sync::read(&self.authorized, "authorized_devices")
            .get(&device_id.0)
            .and_then(|d| d.public_key_hex.as_ref())
            .and_then(|hex| hex::decode(hex).ok())
    }

    // ── Session management ──

    pub(crate) fn admit(self: &Arc<Self>, device: DeviceId) -> Option<Connection> {
        let auth = sync::read(&self.authorized, "authorized_devices");
        let name = auth.get(&device.0)?.device_name.clone();
        let mut session = TunnelSession::new(device.0.clone());
        session.state = tunnel_core::session::SessionState::Active;
        let id = session.session_id.clone();
        let cancel = CancellationToken::new();
        sync::write(&self.sessions, "sessions").insert(
            id.0.clone(),
            LiveSession {
                session,
                cancel: cancel.clone(),
            },
        );
        Some(Connection {
            manager: self.clone(),
            id,
            device,
            name,
            cancel,
        })
    }

    fn remove(&self, id: &SessionId) {
        sync::write(&self.sessions, "sessions").remove(&id.0);
    }

    /// Update last-activity timestamp.
    pub fn touch(&self, session_id: &SessionId) {
        if let Some(s) =
            sync::write(&self.sessions, "tunnel_sessions").get_mut(&session_id.to_string())
        {
            s.session.touch();
        }
    }

    /// Find a session by reconnect token.
    pub fn find_by_reconnect_token(&self, token: &ReconnectToken) -> Option<TunnelSession> {
        let sessions = sync::read(&self.sessions, "tunnel_sessions");
        sessions
            .get(&token.session_id.0)
            .map(|live| live.session.clone())
    }

    // ── Reconnect tokens ──

    /// Store a reconnect token.
    pub fn store_reconnect_token(&self, token: ReconnectToken) {
        let auth = sync::read(&self.authorized, "authorized_devices");
        if !auth.contains_key(&token.device_id) {
            return;
        }
        let session_id = token.session_id.clone();
        let device_id = token.device_id.clone();
        sync::write(&self.reconnect_tokens, "reconnect_tokens").insert(session_id.0.clone(), token);
        debug!(
            target: "qianlier_tunnel",
            session_id = %session_id,
            device_id = %device_id,
            "tunnel.reconnect_token.stored"
        );
    }

    /// Verify and consume a reconnect token.
    pub fn verify_reconnect_token(&self, session_id: &SessionId, secret: &[u8]) -> bool {
        let mut tokens = sync::write(&self.reconnect_tokens, "reconnect_tokens");
        if let Some(token) = tokens.get(&session_id.0) {
            if token.is_valid() && token.verify_secret(secret) {
                tokens.remove(&session_id.0);
                debug!(
                    target: "qianlier_tunnel",
                    session_id = %session_id,
                    "tunnel.reconnect_token.consumed"
                );
                return true;
            }
        }
        debug!(
            target: "qianlier_tunnel",
            session_id = %session_id,
            "tunnel.reconnect_token.rejected"
        );
        false
    }

    /// List active session summaries.
    pub fn active_sessions(&self) -> Vec<SessionInfo> {
        sync::read(&self.sessions, "tunnel_sessions")
            .values()
            .map(|live| &live.session)
            .map(|s| SessionInfo {
                session_id: s.session_id.clone(),
                device_id: s.device_id.clone(),
                state: s.state,
                bytes_recv: s.bytes_recv.load(std::sync::atomic::Ordering::Relaxed),
                bytes_sent: s.bytes_sent.load(std::sync::atomic::Ordering::Relaxed),
                active_streams: s.active_streams.load(std::sync::atomic::Ordering::Relaxed),
                elapsed: s.created_at.elapsed(),
            })
            .collect()
    }

    // ── Pairing ──

    /// Start a new pairing session. Returns the session with a random 6-digit code.
    /// Sessions expire after 120 seconds.
    pub fn start_pairing(&self) -> anyhow::Result<PairingSession> {
        let mut pending = sync::write(&self.pairing_sessions, "pairing_sessions");
        pending.retain(|_, v| v.expires_at > Instant::now());
        anyhow::ensure!(pending.len() < 64, "Too many pending pairings");
        let code = loop {
            let candidate = format!("{:06}", rand::rng().random_range(0u32..1_000_000));
            if !pending.contains_key(&candidate) {
                break candidate;
            }
        };
        let session = PairingSession {
            code: code.clone(),
            expires_at: Instant::now() + Duration::from_secs(120),
            device_name: None,
        };
        pending.insert(code, session.clone());
        info!(
            target: "qianlier_tunnel",
            expires_in_secs = 120,
            "tunnel.pairing.started"
        );
        Ok(session)
    }

    /// Match both fields so a delayed cancellation cannot remove a reused code.
    pub fn cancel_pairing(&self, code: &str, expires_at: Instant) -> bool {
        let mut pending = sync::write(&self.pairing_sessions, "pairing_sessions");
        if pending
            .get(code)
            .is_some_and(|p| p.expires_at == expires_at)
        {
            return pending.remove(code).is_some();
        }
        false
    }

    pub fn cancel_all_pairings(&self) {
        sync::write(&self.pairing_sessions, "pairing_sessions").clear();
    }

    /// Confirm a pairing: verify the code is valid, authorize the device, remove the
    /// pairing session. Returns the authorized DeviceInfo.
    pub fn confirm_pairing(
        &self,
        code: &str,
        device_id: DeviceId,
        device_name: String,
        public_key_hex: Option<String>,
    ) -> anyhow::Result<DeviceInfo> {
        // Brute-force gate: prune timestamps outside the window and reject
        // while too many failed attempts remain.
        {
            let now = Instant::now();
            let mut failures = sync::write(&self.pairing_failures, "pairing_failures");
            failures.retain(|t| now.duration_since(*t) < PAIRING_ATTEMPT_WINDOW);
            if failures.len() >= PAIRING_MAX_FAILED_ATTEMPTS {
                warn!(
                    target: "qianlier_tunnel",
                    device_id = %device_id.0,
                    recent_failures = failures.len(),
                    "tunnel.pairing.rate_limited"
                );
                anyhow::bail!("Too many pairing attempts; wait a moment and retry");
            }
        }

        let mut pairings = sync::write(&self.pairing_sessions, "pairing_sessions");
        let session = pairings.get(code).ok_or_else(|| {
            self.record_pairing_failure();
            warn!(
                target: "qianlier_tunnel",
                device_id = %device_id.0,
                "tunnel.pairing.invalid_code"
            );
            anyhow::anyhow!("Invalid pairing code")
        })?;
        if Instant::now() > session.expires_at {
            pairings.remove(code);
            self.record_pairing_failure();
            warn!(
                target: "qianlier_tunnel",
                device_id = %device_id.0,
                "tunnel.pairing.expired"
            );
            anyhow::bail!("Pairing code expired");
        }
        pairings.remove(code);
        // Drop the write lock before calling authorize_device_with_key to avoid deadlock
        drop(pairings);

        let info = match public_key_hex {
            Some(public_key_hex) if !public_key_hex.is_empty() => self.authorize_device_with_key(
                device_id.clone(),
                device_name.clone(),
                public_key_hex,
            ),
            _ => {
                self.authorize_device(device_id.clone(), device_name.clone());
                self.device_info(&device_id)
                    .ok_or_else(|| anyhow::anyhow!("paired device was not stored"))?
            }
        };
        info!(
            target: "qianlier_tunnel",
            device_id = %info.device_id.0,
            device_name = %info.device_name,
            has_public_key = info.public_key_hex.is_some(),
            "tunnel.pairing.confirmed"
        );
        Ok(info)
    }

    /// Record one failed pairing attempt for rate limiting.
    fn record_pairing_failure(&self) {
        let mut failures = sync::write(&self.pairing_failures, "pairing_failures");
        failures.push(Instant::now());
        // Keep the buffer bounded; old entries are pruned on the next confirm.
        if failures.len() > PAIRING_MAX_FAILED_ATTEMPTS * 4 {
            let drain_to = failures.len() - PAIRING_MAX_FAILED_ATTEMPTS * 2;
            failures.drain(..drain_to);
        }
    }

    /// List currently active (non-expired) pairing sessions.
    pub fn active_pairings(&self) -> Vec<PairingSession> {
        self.expire_stale_pairings();
        sync::read(&self.pairing_sessions, "pairing_sessions")
            .values()
            .cloned()
            .collect()
    }

    /// Expire stale pairing sessions. Called periodically or before listing.
    pub fn expire_stale_pairings(&self) {
        let now = Instant::now();
        let mut pairings = sync::write(&self.pairing_sessions, "pairing_sessions");
        let before = pairings.len();
        pairings.retain(|_, s| now <= s.expires_at);
        let expired = before.saturating_sub(pairings.len());
        if expired > 0 {
            info!(
                target: "qianlier_tunnel",
                expired = expired,
                remaining = pairings.len(),
                "tunnel.pairing.expired_stale"
            );
        }
    }

    // ── Persistence ──

    fn devices_path(&self, data_dir: &PathBuf) -> PathBuf {
        data_dir.join(DEVICES_FILE)
    }

    fn load_from_disk(&self, data_dir: &PathBuf) {
        let path = self.devices_path(data_dir);
        if !path.exists() {
            return;
        }
        match std::fs::read_to_string(&path) {
            Ok(json) => match serde_json::from_str::<Vec<PersistedDeviceEntry>>(&json) {
                Ok(entries) => {
                    let mut auth = sync::write(&self.authorized, "authorized_devices");
                    for e in entries {
                        let paired_at = chrono::DateTime::parse_from_rfc3339(&e.paired_at)
                            .map(|d| d.with_timezone(&chrono::Utc))
                            .unwrap_or_else(|_| chrono::Utc::now());
                        let last_seen = chrono::DateTime::parse_from_rfc3339(&e.last_seen)
                            .map(|d| d.with_timezone(&chrono::Utc))
                            .unwrap_or_else(|_| chrono::Utc::now());
                        auth.insert(
                            e.device_id.clone(),
                            DeviceInfo {
                                device_id: DeviceId(e.device_id),
                                device_name: e.device_name,
                                public_key_hex: e.public_key_hex,
                                paired_at,
                                last_seen,
                            },
                        );
                    }
                    info!(
                        target: "qianlier_tunnel",
                        path = %path.display(),
                        devices = auth.len(),
                        "tunnel.devices.loaded"
                    );
                }
                Err(e) => warn!(
                    target: "qianlier_tunnel",
                    path = %path.display(),
                    error = %e,
                    "tunnel.devices.parse_failed"
                ),
            },
            Err(e) => warn!(
                target: "qianlier_tunnel",
                path = %path.display(),
                error = %e,
                "tunnel.devices.read_failed"
            ),
        }
    }

    fn save_to_disk(&self) {
        let data_dir = match &self.data_dir {
            Some(d) => d.clone(),
            None => return,
        };
        let _guard = sync::lock(&self.persist, "devices_file");
        let path = self.devices_path(&data_dir);
        let entries: Vec<PersistedDeviceEntry> = sync::read(&self.authorized, "authorized_devices")
            .values()
            .map(|d| PersistedDeviceEntry {
                device_id: d.device_id.0.clone(),
                device_name: d.device_name.clone(),
                public_key_hex: d.public_key_hex.clone(),
                paired_at: d.paired_at.to_rfc3339(),
                last_seen: d.last_seen.to_rfc3339(),
            })
            .collect();

        match serde_json::to_string_pretty(&entries) {
            Ok(json) => {
                if let Err(e) = std::fs::write(&path, &json) {
                    warn!(
                        target: "qianlier_tunnel",
                        path = %path.display(),
                        error = %e,
                        "tunnel.devices.write_failed"
                    );
                } else {
                    debug!(
                        target: "qianlier_tunnel",
                        path = %path.display(),
                        devices = entries.len(),
                        "tunnel.devices.saved"
                    );
                }
            }
            Err(e) => warn!(
                target: "qianlier_tunnel",
                error = %e,
                "tunnel.devices.serialize_failed"
            ),
        }
    }
}

impl Default for SessionManager {
    fn default() -> Self {
        Self {
            authorized: RwLock::new(HashMap::new()),
            sessions: RwLock::new(HashMap::new()),
            persist: Mutex::new(()),
            reconnect_tokens: RwLock::new(HashMap::new()),
            pairing_sessions: RwLock::new(HashMap::new()),
            pairing_failures: RwLock::new(Vec::new()),
            data_dir: None,
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authorize_device_basic() {
        let mgr = SessionManager::new();
        let dev_id = DeviceId("test-device".into());
        mgr.authorize_device(dev_id.clone(), "Test Phone".into());
        assert!(mgr.is_device_authorized(&dev_id));
    }

    #[test]
    fn revoke_device_removes_authorization() {
        let mgr = SessionManager::new();
        let dev_id = DeviceId("test-device".into());
        mgr.authorize_device(dev_id.clone(), "Test Phone".into());
        mgr.revoke_device(&dev_id);
        assert!(!mgr.is_device_authorized(&dev_id));
    }

    #[test]
    fn unknown_device_not_authorized() {
        let mgr = SessionManager::new();
        assert!(!mgr.is_device_authorized(&DeviceId("unknown".into())));
    }

    #[test]
    fn authorize_device_with_key() {
        let mgr = SessionManager::new();
        let dev_id = DeviceId("dev-with-key".into());
        mgr.authorize_device_with_key(
            dev_id.clone(),
            "Secured Phone".into(),
            "abcdef0123456789".into(),
        );
        assert!(mgr.is_device_authorized(&dev_id));
        assert_eq!(
            mgr.device_public_key(&dev_id),
            Some(hex::decode("abcdef0123456789").unwrap())
        );
    }

    #[test]
    fn device_info_returns_correct_data() {
        let mgr = SessionManager::new();
        let dev_id = DeviceId("info-device".into());
        mgr.authorize_device(dev_id.clone(), "My Android".into());
        let info = mgr.device_info(&dev_id).unwrap();
        assert_eq!(info.device_name, "My Android");
    }

    #[test]
    fn session_lifecycle() {
        let mgr = Arc::new(SessionManager::new());
        let dev_id = DeviceId("session-device".into());
        mgr.authorize_device(dev_id.clone(), "SessionPhone".into());

        let first = mgr.admit(dev_id.clone()).unwrap();
        let second = mgr.admit(dev_id.clone()).unwrap();
        let slot = first.reserve(1).unwrap();
        assert!(second.reserve(1).is_none());
        drop(slot);
        assert!(second.reserve(1).is_some());
        mgr.revoke_device(&dev_id);
        assert!(first.cancel.is_cancelled() && second.cancel.is_cancelled());
        assert!(mgr.admit(dev_id.clone()).is_none());
        mgr.authorize_device(dev_id.clone(), "New".into());
        let fresh = mgr.admit(dev_id).unwrap();
        drop((first, second));
        assert_eq!(mgr.active_sessions()[0].session_id, fresh.id);
        drop(fresh);
        assert_eq!(mgr.active_sessions().len(), 0);
    }

    #[test]
    fn reconnect_token_storage() {
        let mgr = SessionManager::new();
        let sid = SessionId::new();
        let device = DeviceId("reconnect-dev".into());
        mgr.authorize_device(device.clone(), "Lab".into());
        let token = ReconnectToken::new(sid.clone(), device.0.clone());
        mgr.store_reconnect_token(token.clone());

        let valid = mgr.verify_reconnect_token(&sid, &token.secret);
        assert!(valid);

        // Token consumed after verification
        let consumed = mgr.verify_reconnect_token(&sid, &token.secret);
        assert!(!consumed);
        mgr.store_reconnect_token(token.clone());
        mgr.revoke_device(&device);
        mgr.store_reconnect_token(token.clone());
        assert!(!mgr.verify_reconnect_token(&sid, &token.secret));
    }

    #[test]
    fn persistence_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let mgr = SessionManager::with_data_dir(dir.path().to_path_buf());

        let dev_id = DeviceId("persist-device".into());
        mgr.authorize_device_with_key(dev_id.clone(), "Persisted Phone".into(), "deadbeef".into());

        // Create a new manager from disk
        let mgr2 = SessionManager::with_data_dir(dir.path().to_path_buf());
        assert!(mgr2.is_device_authorized(&dev_id));
        let info = mgr2.device_info(&dev_id).unwrap();
        assert_eq!(info.device_name, "Persisted Phone");
        assert_eq!(info.public_key_hex, Some("deadbeef".into()));
    }

    #[test]
    fn pairing_session_lifecycle() {
        let mgr = SessionManager::new();
        let session = mgr.start_pairing().unwrap();
        assert_eq!(session.code.len(), 6);

        let dev_id = DeviceId("paired-dev".into());
        let info = mgr
            .confirm_pairing(
                &session.code,
                dev_id.clone(),
                "My Phone".into(),
                Some("pubkeyhex".into()),
            )
            .unwrap();
        assert_eq!(info.device_name, "My Phone");
        assert!(mgr.is_device_authorized(&dev_id));

        // Code consumed
        assert!(mgr.active_pairings().is_empty());
    }

    #[test]
    fn pairing_code_expired() {
        let mgr = SessionManager::new();
        let p = mgr.start_pairing().unwrap();
        mgr.pairing_sessions
            .write()
            .unwrap()
            .get_mut(&p.code)
            .unwrap()
            .expires_at = Instant::now() - Duration::from_secs(1);
        let result = mgr.confirm_pairing(&p.code, DeviceId("x".into()), "x".into(), None);
        assert!(result.is_err());
    }

    #[test]
    fn pairing_code_wrong_code_rejected() {
        let mgr = SessionManager::new();
        let a = mgr.start_pairing().unwrap();
        let wrong = if a.code == "999999" {
            "000000"
        } else {
            "999999"
        };
        let result = mgr.confirm_pairing(wrong, DeviceId("x".into()), "x".into(), None);
        assert!(result.is_err());
    }

    #[test]
    fn cancellation_is_scoped_to_pending_generation() {
        let mgr = SessionManager::new();
        let a = mgr.start_pairing().unwrap();
        let b = mgr.start_pairing().unwrap();
        assert!(!mgr.cancel_pairing(&a.code, b.expires_at + Duration::from_secs(1)));
        assert!(mgr.cancel_pairing(&a.code, a.expires_at));
        let id = DeviceId("lab".into());
        assert!(
            mgr.confirm_pairing(&a.code, id.clone(), "Lab".into(), None)
                .is_err()
        );
        mgr.confirm_pairing(&b.code, id.clone(), "Lab".into(), None)
            .unwrap();
        assert!(!mgr.cancel_pairing(&b.code, b.expires_at));
        assert!(mgr.is_device_authorized(&id));
    }

    #[test]
    fn pairing_brute_force_is_rate_limited() {
        let mgr = SessionManager::new();
        mgr.start_pairing().unwrap();
        // Burn attempts on malformed (7-digit) codes that can never match a
        // real 6-digit code, so the test never depends on the random draw.
        for _ in 0..PAIRING_MAX_FAILED_ATTEMPTS {
            let r = mgr.confirm_pairing("0000000", DeviceId("x".into()), "x".into(), None);
            assert!(r.is_err());
        }
        // Even a plausibly valid attempt is now rejected by the throttle.
        let throttled = mgr.confirm_pairing("123456", DeviceId("y".into()), "y".into(), None);
        assert!(throttled.is_err());
        assert!(
            throttled
                .unwrap_err()
                .to_string()
                .contains("Too many pairing attempts")
        );
    }
}
