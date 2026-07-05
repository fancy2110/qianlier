use std::collections::HashMap;
use std::sync::RwLock;
use tracing::info;

use tunnel_core::session::{SessionId, TunnelSession};
use tunnel_core::types::DeviceId;

/// Manages paired devices and active tunnel sessions.
#[derive(Debug, Default)]
pub struct SessionManager {
    /// Authorized device IDs.
    authorized: RwLock<HashMap<String, DeviceInfo>>,
    /// Active sessions keyed by SessionId.
    sessions: RwLock<HashMap<String, TunnelSession>>,
}

#[derive(Debug, Clone)]
pub struct DeviceInfo {
    pub device_id: DeviceId,
    pub device_name: String,
    pub paired_at: chrono::DateTime<chrono::Utc>,
    pub last_seen: chrono::DateTime<chrono::Utc>,
}

impl SessionManager {
    pub fn new() -> Self {
        Self::default()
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
                paired_at: now,
                last_seen: now,
            },
        );
        info!("Device authorized");
    }

    /// Revoke a device authorization.
    pub fn revoke_device(&self, device_id: &DeviceId) {
        let mut auth = self.authorized.write().unwrap();
        if auth.remove(&device_id.0).is_some() {
            let mut sessions = self.sessions.write().unwrap();
            sessions.retain(|_, s| s.device_id != device_id.0);
            info!("Device revoked: {}", device_id.0);
        }
    }

    /// List authorized devices.
    pub fn authorized_devices(&self) -> Vec<DeviceInfo> {
        self.authorized.read().unwrap().values().cloned().collect()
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
}

/// Lightweight session summary for IPC.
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
