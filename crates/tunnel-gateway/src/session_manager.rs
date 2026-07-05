use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::RwLock;
use tracing::{info, warn};

use tunnel_core::session::{ReconnectToken, SessionId, TunnelSession};
use tunnel_core::types::DeviceId;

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

/// Manages paired devices and active tunnel sessions with disk persistence.
#[derive(Debug)]
pub struct SessionManager {
    authorized: RwLock<HashMap<String, DeviceInfo>>,
    sessions: RwLock<HashMap<String, TunnelSession>>,
    /// Reconnect tokens for session resumption.
    reconnect_tokens: RwLock<HashMap<String, ReconnectToken>>,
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
            reconnect_tokens: RwLock::new(HashMap::new()),
            data_dir: Some(data_dir.clone()),
        };
        mgr.load_from_disk(&data_dir);
        mgr
    }

    // ── Device management ──

    /// Check if a device is authorized to connect.
    pub fn is_device_authorized(&self, device_id: &DeviceId) -> bool {
        self.authorized.read().unwrap().contains_key(&device_id.0)
    }

    /// Add an authorized device.
    pub fn authorize_device(&self, device_id: DeviceId, name: String) {
        let mut auth = self.authorized.write().unwrap();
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
        self.save_to_disk();
        info!("Device authorized");
    }

    /// Authorize a device with a Noise public key.
    pub fn authorize_device_with_key(
        &self,
        device_id: DeviceId,
        name: String,
        public_key_hex: String,
    ) {
        let mut auth = self.authorized.write().unwrap();
        let now = chrono::Utc::now();
        auth.insert(
            device_id.0.clone(),
            DeviceInfo {
                device_id,
                device_name: name,
                public_key_hex: Some(public_key_hex),
                paired_at: now,
                last_seen: now,
            },
        );
        self.save_to_disk();
        info!("Device authorized with Noise public key");
    }

    /// Revoke a device authorization.
    pub fn revoke_device(&self, device_id: &DeviceId) {
        let mut auth = self.authorized.write().unwrap();
        if auth.remove(&device_id.0).is_some() {
            let mut sessions = self.sessions.write().unwrap();
            sessions.retain(|_, s| s.device_id != device_id.0);
            let mut tokens = self.reconnect_tokens.write().unwrap();
            tokens.retain(|_, t| t.device_id != device_id.0);
            self.save_to_disk();
            info!("Device revoked: {}", device_id.0);
        }
    }

    /// List authorized devices.
    pub fn authorized_devices(&self) -> Vec<DeviceInfo> {
        self.authorized.read().unwrap().values().cloned().collect()
    }

    /// Get device info by ID.
    pub fn device_info(&self, device_id: &DeviceId) -> Option<DeviceInfo> {
        self.authorized.read().unwrap().get(&device_id.0).cloned()
    }

    /// Get the Noise public key for a device.
    pub fn device_public_key(&self, device_id: &DeviceId) -> Option<Vec<u8>> {
        self.authorized
            .read()
            .unwrap()
            .get(&device_id.0)
            .and_then(|d| d.public_key_hex.as_ref())
            .and_then(|hex| hex::decode(hex).ok())
    }

    // ── Session management ──

    /// Register an active session.
    pub fn register(&self, session_id: SessionId, session: TunnelSession) {
        self.sessions
            .write()
            .unwrap()
            .insert(session_id.to_string(), session);
    }

    /// Remove a session.
    pub fn remove(&self, session_id: &SessionId) {
        self.sessions
            .write()
            .unwrap()
            .remove(&session_id.to_string());
    }

    /// Update last-activity timestamp.
    pub fn touch(&self, session_id: &SessionId) {
        if let Some(s) = self
            .sessions
            .write()
            .unwrap()
            .get_mut(&session_id.to_string())
        {
            s.touch();
        }
    }

    /// Find a session by reconnect token.
    pub fn find_by_reconnect_token(&self, token: &ReconnectToken) -> Option<TunnelSession> {
        let sessions = self.sessions.read().unwrap();
        sessions.get(&token.session_id.0).cloned()
    }

    // ── Reconnect tokens ──

    /// Store a reconnect token.
    pub fn store_reconnect_token(&self, token: ReconnectToken) {
        self.reconnect_tokens
            .write()
            .unwrap()
            .insert(token.session_id.0.clone(), token);
    }

    /// Verify and consume a reconnect token.
    pub fn verify_reconnect_token(&self, session_id: &SessionId, secret: &[u8]) -> bool {
        let mut tokens = self.reconnect_tokens.write().unwrap();
        if let Some(token) = tokens.get(&session_id.0) {
            if token.is_valid() && token.verify_secret(secret) {
                tokens.remove(&session_id.0);
                return true;
            }
        }
        false
    }

    /// List active session summaries.
    pub fn active_sessions(&self) -> Vec<SessionInfo> {
        self.sessions
            .read()
            .unwrap()
            .values()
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
                    let mut auth = self.authorized.write().unwrap();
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
                    info!("Loaded {} authorized devices", auth.len());
                }
                Err(e) => warn!("Failed to parse {}: {}", path.display(), e),
            },
            Err(e) => warn!("Failed to read {}: {}", path.display(), e),
        }
    }

    fn save_to_disk(&self) {
        let data_dir = match &self.data_dir {
            Some(d) => d.clone(),
            None => return,
        };
        let path = self.devices_path(&data_dir);
        let entries: Vec<PersistedDeviceEntry> = self
            .authorized
            .read()
            .unwrap()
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
                    warn!("Failed to write {}: {}", path.display(), e);
                }
            }
            Err(e) => warn!("Failed to serialize devices: {}", e),
        }
    }
}

impl Default for SessionManager {
    fn default() -> Self {
        Self {
            authorized: RwLock::new(HashMap::new()),
            sessions: RwLock::new(HashMap::new()),
            reconnect_tokens: RwLock::new(HashMap::new()),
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
        let mgr = SessionManager::new();
        let dev_id = DeviceId("session-device".into());
        mgr.authorize_device(dev_id.clone(), "SessionPhone".into());

        let mut session = TunnelSession::new(dev_id.0.clone());
        let sid = session.session_id.clone();
        mgr.register(sid.clone(), session);
        assert_eq!(mgr.active_sessions().len(), 1);

        mgr.remove(&sid);
        assert_eq!(mgr.active_sessions().len(), 0);
    }

    #[test]
    fn reconnect_token_storage() {
        let mgr = SessionManager::new();
        let sid = SessionId::new();
        let token = ReconnectToken::new(sid.clone(), "reconnect-dev".into());
        mgr.store_reconnect_token(token.clone());

        let valid = mgr.verify_reconnect_token(&sid, &token.secret);
        assert!(valid);

        // Token consumed after verification
        let consumed = mgr.verify_reconnect_token(&sid, &token.secret);
        assert!(!consumed);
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
}
