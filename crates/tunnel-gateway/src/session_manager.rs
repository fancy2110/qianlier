use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock, atomic::Ordering};
use std::time::{Duration, Instant};
use time::{SignedDuration, UtcDateTime};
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
    #[serde(with = "device_time")]
    pub paired_at: UtcDateTime,
    #[serde(with = "device_time")]
    pub last_seen: UtcDateTime,
}

impl DeviceInfo {
    /// The exact timestamp used in both the desktop DTO and stale-revocation checks.
    pub fn paired_at_rfc3339(&self) -> String {
        device_time::format(self.paired_at, "+00:00")
    }
}

mod device_time {
    use serde::{Deserialize, Deserializer, Serializer};
    use time::{OffsetDateTime, UtcDateTime, format_description::well_known::Rfc3339};

    pub(super) fn parse(value: &str) -> Option<UtcDateTime> {
        OffsetDateTime::parse(value, &Rfc3339)
            .ok()?
            .checked_to_utc()
    }

    // Preserve the old 0/3/6/9 fractional digits, including trailing zeroes.
    // devices.json and revocation tokens use +00:00, DeviceInfo serde uses Z.
    pub(super) fn format(value: UtcDateTime, suffix: &str) -> String {
        let (hour, minute, second, nanos) = value.as_hms_nano();
        let fraction = match nanos {
            0 => String::new(),
            n if n.is_multiple_of(1_000_000) => format!(".{:03}", n / 1_000_000),
            n if n.is_multiple_of(1_000) => format!(".{:06}", n / 1_000),
            n => format!(".{n:09}"),
        };
        format!(
            "{}T{hour:02}:{minute:02}:{second:02}{fraction}{suffix}",
            value.date()
        )
    }

    pub(super) fn serialize<S: Serializer>(
        value: &UtcDateTime,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format(*value, "Z"))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<UtcDateTime, D::Error> {
        parse(&String::deserialize(deserializer)?)
            .ok_or_else(|| serde::de::Error::custom("invalid RFC3339 device timestamp"))
    }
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

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RegistryError {
    #[error("Device authorization changed. Review the device again.")]
    Changed,
    #[error(
        "Device changes are active but could not be saved. Restarting may restore revoked access. Retry saving before quitting."
    )]
    Unsaved,
}

#[derive(Debug, Default)]
struct RegistryWriter {
    pending: bool,
    last_pairing: Option<UtcDateTime>,
}

/// Manages paired devices and active tunnel sessions with disk persistence.
#[derive(Debug)]
pub struct SessionManager {
    authorized: RwLock<HashMap<String, DeviceInfo>>,
    sessions: RwLock<HashMap<String, LiveSession>>,
    // Serialize mutations through replacement. Admission never waits for disk I/O.
    persist: Mutex<RegistryWriter>,
    /// Reconnect tokens for session resumption.
    reconnect_tokens: RwLock<HashMap<String, ReconnectToken>>,
    /// Time-limited pairing sessions keyed by pairing code.
    pairing_sessions: RwLock<HashMap<String, PairingSession>>,
    /// Recent failed pairing confirmations, used to throttle code guessing.
    pairing_failures: RwLock<Vec<Instant>>,
    data_dir: Option<PathBuf>,
    #[cfg(feature = "test-support")]
    device_io_guard: Option<crate::test_guard::DeviceIoGuard>,
}

impl SessionManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Create with a data directory for persistence.
    pub fn with_data_dir(data_dir: PathBuf) -> Self {
        let mgr = Self {
            data_dir: Some(data_dir.clone()),
            ..Self::default()
        };
        mgr.load_from_disk(&data_dir);
        mgr
    }

    #[cfg(feature = "test-support")]
    pub fn new_with_device_io_guard(guard: crate::test_guard::DeviceIoGuard) -> Self {
        Self {
            device_io_guard: Some(guard),
            ..Self::default()
        }
    }

    #[cfg(feature = "test-support")]
    pub fn with_data_dir_guarded(
        data_dir: PathBuf,
        guard: crate::test_guard::DeviceIoGuard,
    ) -> Self {
        let manager = Self {
            data_dir: Some(data_dir.clone()),
            device_io_guard: Some(guard.clone()),
            ..Self::default()
        };
        if !guard.block_device_path(crate::test_guard::Boundary::DeviceLoad, &data_dir) {
            manager.load_from_disk(&data_dir);
        }
        manager
    }

    // ── Device management ──

    /// Check if a device is authorized to connect.
    pub fn is_device_authorized(&self, device_id: &DeviceId) -> bool {
        sync::read(&self.authorized, "authorized_devices").contains_key(&device_id.0)
    }

    pub fn authorize_device(
        &self,
        device_id: DeviceId,
        name: String,
    ) -> Result<DeviceInfo, RegistryError> {
        self.authorize(device_id, name, None)
    }

    pub fn authorize_device_with_key(
        &self,
        device_id: DeviceId,
        name: String,
        public_key_hex: String,
    ) -> Result<DeviceInfo, RegistryError> {
        self.authorize(device_id, name, Some(public_key_hex))
    }

    fn authorize(
        &self,
        device_id: DeviceId,
        device_name: String,
        public_key_hex: Option<String>,
    ) -> Result<DeviceInfo, RegistryError> {
        let mut writer = sync::lock(&self.persist, "devices_file");
        // paired_at guards delayed confirmations even if the clock repeats or goes backwards.
        let mut now = UtcDateTime::now();
        if let Some(previous) = writer.last_pairing {
            now = now.max(
                previous
                    .checked_add(SignedDuration::nanoseconds(1))
                    .ok_or(RegistryError::Changed)?,
            );
        }
        writer.last_pairing = Some(now);
        let info = DeviceInfo {
            device_id,
            device_name,
            public_key_hex,
            paired_at: now,
            last_seen: now,
        };
        sync::write(&self.authorized, "authorized_devices")
            .insert(info.device_id.0.clone(), info.clone());
        self.save_to_disk(&mut writer)?;
        info!(target: "qianlier_tunnel", has_public_key = info.public_key_hex.is_some(), "tunnel.device.authorized");
        Ok(info)
    }

    pub fn revoke_device(&self, device_id: &DeviceId) -> Result<(), RegistryError> {
        self.revoke_if_current(device_id, None)
    }

    pub fn revoke_if_current(
        &self,
        device_id: &DeviceId,
        paired_at: Option<&str>,
    ) -> Result<(), RegistryError> {
        let mut writer = sync::lock(&self.persist, "devices_file");
        // Lock order is authorization → sessions → tokens, also used by admission.
        let mut auth = sync::write(&self.authorized, "authorized_devices");
        let current = auth.get(&device_id.0).ok_or(RegistryError::Changed)?;
        if paired_at.is_some_and(|expected| current.paired_at_rfc3339() != expected) {
            return Err(RegistryError::Changed);
        }
        auth.remove(&device_id.0);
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
        self.save_to_disk(&mut writer)?;
        info!(target: "qianlier_tunnel", "tunnel.device.revoked");
        Ok(())
    }

    pub fn has_unsaved_devices(&self) -> bool {
        sync::lock(&self.persist, "devices_file").pending
    }

    /// Flush only the latest registry. A delayed retry never replays a revocation.
    pub fn retry_device_save(&self) -> Result<(), RegistryError> {
        let mut writer = sync::lock(&self.persist, "devices_file");
        if writer.pending {
            self.save_to_disk(&mut writer)?;
        }
        Ok(())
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
        // Release the pairing lock before registry I/O.
        drop(pairings);

        let info = self.authorize(
            device_id,
            device_name,
            public_key_hex.filter(|key| !key.is_empty()),
        )?;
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
        #[cfg(feature = "test-support")]
        let json = {
            let guarded_read = self
                .device_io_guard
                .as_ref()
                .and_then(|guard| guard.read_test_device_registry(data_dir));
            match guarded_read {
                Some(Ok(mut file)) => {
                    use std::io::Read;
                    let mut json = String::new();
                    file.read_to_string(&mut json).map(|_| json)
                }
                Some(Err(error)) if error.kind() == std::io::ErrorKind::NotFound => return,
                Some(Err(error)) => Err(error),
                None => {
                    if !path.exists() {
                        return;
                    }
                    std::fs::read_to_string(&path)
                }
            }
        };
        #[cfg(not(feature = "test-support"))]
        let json = {
            if !path.exists() {
                return;
            }
            std::fs::read_to_string(&path)
        };
        let json = match json {
            Ok(json) => json,
            Err(error) => {
                warn!(target: "qianlier_tunnel", path = %path.display(), error = %error, "tunnel.devices.read_failed");
                return;
            }
        };
        match serde_json::from_str::<Vec<PersistedDeviceEntry>>(&json) {
            Ok(entries) => {
                let mut writer = sync::lock(&self.persist, "devices_file");
                let mut auth = sync::write(&self.authorized, "authorized_devices");
                for e in entries {
                    let paired_at =
                        device_time::parse(&e.paired_at).unwrap_or_else(UtcDateTime::now);
                    let last_seen =
                        device_time::parse(&e.last_seen).unwrap_or_else(UtcDateTime::now);
                    writer.last_pairing = writer.last_pairing.max(Some(paired_at));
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
        }
    }

    fn save_to_disk(&self, writer: &mut RegistryWriter) -> Result<(), RegistryError> {
        let Some(dir) = &self.data_dir else {
            return Ok(());
        };
        #[cfg(feature = "test-support")]
        if self.device_io_guard.as_ref().is_some_and(|guard| {
            guard.block_device_path(crate::test_guard::Boundary::DevicePersist, dir)
        }) {
            return Err(RegistryError::Unsaved);
        }
        writer.pending = true;
        self.replace_registry(dir).map_err(|error| {
            warn!(target: "qianlier_tunnel", kind = ?error.kind(), "tunnel.devices.write_failed");
            RegistryError::Unsaved
        })?;
        writer.pending = false;
        Ok(())
    }

    fn replace_registry(&self, dir: &std::path::Path) -> std::io::Result<()> {
        let entries: Vec<PersistedDeviceEntry> = sync::read(&self.authorized, "authorized_devices")
            .values()
            .map(|d| PersistedDeviceEntry {
                device_id: d.device_id.0.clone(),
                device_name: d.device_name.clone(),
                public_key_hex: d.public_key_hex.clone(),
                paired_at: d.paired_at_rfc3339(),
                last_seen: device_time::format(d.last_seen, "+00:00"),
            })
            .collect();

        #[cfg(feature = "test-support")]
        if let Some(guard) = &self.device_io_guard {
            if let Some(result) =
                guard.replace_test_device_registry(dir, &serde_json::to_vec_pretty(&entries)?)
            {
                return result;
            }
        }
        // Same-directory replacement keeps the previous complete file on write failure.
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(file.as_file_mut(), &entries)?;
        file.as_file().sync_all()?;
        file.persist(dir.join(DEVICES_FILE)).map_err(|e| e.error)?;
        #[cfg(unix)]
        std::fs::File::open(dir)?.sync_all()?;
        Ok(())
    }
}

impl Default for SessionManager {
    fn default() -> Self {
        Self {
            authorized: RwLock::new(HashMap::new()),
            sessions: RwLock::new(HashMap::new()),
            persist: Mutex::default(),
            reconnect_tokens: RwLock::new(HashMap::new()),
            pairing_sessions: RwLock::new(HashMap::new()),
            pairing_failures: RwLock::new(Vec::new()),
            data_dir: None,
            #[cfg(feature = "test-support")]
            device_io_guard: None,
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "test-support")]
    #[test]
    fn guarded_device_load_and_persist_are_fixture_scoped_and_pre_io() {
        let first_dir = tempfile::tempdir().expect("first fixture directory");
        let second_dir = tempfile::tempdir().expect("second fixture directory");
        let first_guard = crate::test_guard::DeviceIoGuard::blocking();
        let second_guard = crate::test_guard::DeviceIoGuard::blocking();
        let first =
            SessionManager::with_data_dir_guarded(first_dir.path().to_owned(), first_guard.clone());
        let second = SessionManager::with_data_dir_guarded(
            second_dir.path().to_owned(),
            second_guard.clone(),
        );

        assert!(
            first
                .authorize_device(DeviceId("blocked-first".into()), "synthetic".into())
                .is_err()
        );
        assert!(
            second
                .authorize_device(DeviceId("blocked-second".into()), "synthetic".into())
                .is_err()
        );
        assert_eq!(first_guard.counts(), [1, 1, 0]);
        assert_eq!(second_guard.counts(), [1, 1, 0]);
        assert!(!first_dir.path().join(DEVICES_FILE).exists());
        assert!(!second_dir.path().join(DEVICES_FILE).exists());
    }

    #[cfg(all(feature = "test-support", unix))]
    #[test]
    fn owned_device_directory_reopens_and_rejects_foreign_or_linked_paths() {
        let directory =
            crate::test_guard::TestDeviceDataDir::create().expect("owned fixture directory");
        let guard = crate::test_guard::DeviceIoGuard::allowing_test_directory(directory.clone());
        let first =
            SessionManager::with_data_dir_guarded(directory.path().to_owned(), guard.clone());
        first
            .authorize_device(DeviceId("synthetic-reopen".into()), "fixture".into())
            .expect("owned fixture directory permits persistence");
        drop(first);
        let reopened =
            SessionManager::with_data_dir_guarded(directory.path().to_owned(), guard.clone());
        assert!(reopened.is_device_authorized(&DeviceId("synthetic-reopen".into())));

        let foreign = tempfile::tempdir().expect("foreign synthetic directory");
        let foreign_path = foreign.path().join(DEVICES_FILE);
        std::fs::write(&foreign_path, "sentinel").expect("foreign sentinel");
        let rejected =
            SessionManager::with_data_dir_guarded(foreign.path().to_owned(), guard.clone());
        assert!(!rejected.is_device_authorized(&DeviceId("synthetic-reopen".into())));
        assert!(
            rejected
                .authorize_device(DeviceId("foreign-write".into()), "fixture".into())
                .is_err()
        );
        assert_eq!(std::fs::read_to_string(&foreign_path).unwrap(), "sentinel");

        let link_dir = crate::test_guard::TestDeviceDataDir::create()
            .expect("owned symlink fixture directory");
        let link_guard =
            crate::test_guard::DeviceIoGuard::allowing_test_directory(link_dir.clone());
        let outside = tempfile::tempdir().expect("synthetic symlink target");
        let sentinel = outside.path().join("sentinel.json");
        std::fs::write(&sentinel, "outside-sentinel").expect("symlink sentinel");
        std::os::unix::fs::symlink(&sentinel, link_dir.path().join(DEVICES_FILE))
            .expect("synthetic registry symlink");
        let linked =
            SessionManager::with_data_dir_guarded(link_dir.path().to_owned(), link_guard.clone());
        assert!(!linked.is_device_authorized(&DeviceId("synthetic-reopen".into())));
        assert!(
            linked
                .authorize_device(DeviceId("linked-write".into()), "fixture".into())
                .is_err()
        );
        assert_eq!(
            std::fs::read_to_string(&sentinel).unwrap(),
            "outside-sentinel"
        );
        assert_eq!(guard.counts(), [1, 1, 0]);
        assert_eq!(link_guard.counts(), [1, 1, 0]);
        assert!(guard.block(crate::test_guard::Boundary::ListenerBind));
        assert_eq!(guard.counts(), [1, 1, 1]);
    }

    #[cfg(all(feature = "test-support", windows))]
    #[test]
    fn windows_owned_device_directory_persists_and_rejects_foreign_paths() {
        let directory =
            crate::test_guard::TestDeviceDataDir::create().expect("owned fixture directory");
        let guard = crate::test_guard::DeviceIoGuard::allowing_test_directory(directory.clone());
        let first =
            SessionManager::with_data_dir_guarded(directory.path().to_owned(), guard.clone());
        first
            .authorize_device(DeviceId("synthetic-reopen".into()), "fixture".into())
            .expect("owned fixture directory permits persistence");
        drop(first);
        let reopened =
            SessionManager::with_data_dir_guarded(directory.path().to_owned(), guard.clone());
        assert!(reopened.is_device_authorized(&DeviceId("synthetic-reopen".into())));

        let foreign = tempfile::tempdir().expect("foreign synthetic directory");
        let foreign_path = foreign.path().join(DEVICES_FILE);
        std::fs::write(&foreign_path, "sentinel").expect("foreign sentinel");
        let rejected =
            SessionManager::with_data_dir_guarded(foreign.path().to_owned(), guard.clone());
        assert!(!rejected.is_device_authorized(&DeviceId("synthetic-reopen".into())));
        assert!(
            rejected
                .authorize_device(DeviceId("foreign-write".into()), "fixture".into())
                .is_err()
        );
        assert_eq!(std::fs::read_to_string(&foreign_path).unwrap(), "sentinel");
        assert_eq!(guard.counts(), [1, 1, 0]);
    }

    #[cfg(all(feature = "test-support", unix))]
    #[test]
    fn replaced_owned_device_directory_rejects_io_and_preserves_replacement_on_drop() {
        let directory = crate::test_guard::TestDeviceDataDir::create()
            .expect("owned replacement fixture directory");
        let guard = crate::test_guard::DeviceIoGuard::allowing_test_directory(directory.clone());
        let path = directory.path().to_owned();
        let parent = path.parent().expect("fixture parent").to_owned();
        let saved = parent.join(format!(
            "{}-held",
            path.file_name().unwrap().to_string_lossy()
        ));
        std::fs::rename(&path, &saved).expect("move original fixture aside");
        std::fs::create_dir(&path).expect("place replacement fixture directory");
        let sentinel = path.join(DEVICES_FILE);
        std::fs::write(&sentinel, "replacement-sentinel").expect("replacement sentinel");

        let replacement = SessionManager::with_data_dir_guarded(path.clone(), guard.clone());
        assert!(!replacement.is_device_authorized(&DeviceId("synthetic-reopen".into())));
        assert!(
            replacement
                .authorize_device(DeviceId("replacement-write".into()), "fixture".into())
                .is_err()
        );
        assert_eq!(
            std::fs::read_to_string(&sentinel).unwrap(),
            "replacement-sentinel"
        );
        drop(replacement);
        assert_eq!(guard.counts(), [1, 1, 0]);

        drop(guard);
        drop(directory);
        assert_eq!(
            std::fs::read_to_string(&sentinel).unwrap(),
            "replacement-sentinel"
        );
        std::fs::remove_dir_all(&path).expect("remove our replacement sentinel directory");
        std::fs::remove_dir_all(&saved).expect("remove our displaced original fixture");
    }

    #[test]
    fn authorize_device_basic() {
        let mgr = SessionManager::new();
        let dev_id = DeviceId("test-device".into());
        mgr.authorize_device(dev_id.clone(), "Test Phone".into())
            .unwrap();
        assert!(mgr.is_device_authorized(&dev_id));
    }

    #[test]
    fn revoke_device_removes_authorization() {
        let mgr = SessionManager::new();
        let dev_id = DeviceId("test-device".into());
        mgr.authorize_device(dev_id.clone(), "Test Phone".into())
            .unwrap();
        mgr.revoke_device(&dev_id).unwrap();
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
        )
        .unwrap();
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
        mgr.authorize_device(dev_id.clone(), "My Android".into())
            .unwrap();
        let info = mgr.device_info(&dev_id).unwrap();
        assert_eq!(info.device_name, "My Android");
    }

    #[test]
    fn session_lifecycle() {
        let mgr = Arc::new(SessionManager::new());
        let dev_id = DeviceId("session-device".into());
        mgr.authorize_device(dev_id.clone(), "SessionPhone".into())
            .unwrap();

        let first = mgr.admit(dev_id.clone()).unwrap();
        let second = mgr.admit(dev_id.clone()).unwrap();
        let slot = first.reserve(1).unwrap();
        assert!(second.reserve(1).is_none());
        drop(slot);
        assert!(second.reserve(1).is_some());
        mgr.revoke_device(&dev_id).unwrap();
        assert!(first.cancel.is_cancelled() && second.cancel.is_cancelled());
        assert!(mgr.admit(dev_id.clone()).is_none());
        mgr.authorize_device(dev_id.clone(), "New".into()).unwrap();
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
        mgr.authorize_device(device.clone(), "Lab".into()).unwrap();
        let token = ReconnectToken::new(sid.clone(), device.0.clone());
        mgr.store_reconnect_token(token.clone());

        let valid = mgr.verify_reconnect_token(&sid, &token.secret);
        assert!(valid);

        // Token consumed after verification
        let consumed = mgr.verify_reconnect_token(&sid, &token.secret);
        assert!(!consumed);
        mgr.store_reconnect_token(token.clone());
        mgr.revoke_device(&device).unwrap();
        mgr.store_reconnect_token(token.clone());
        assert!(!mgr.verify_reconnect_token(&sid, &token.secret));
    }

    #[test]
    fn failed_revoke_drops_tokens_and_retry_persists_concurrent_pairings() {
        let dir = tempfile::tempdir().unwrap();
        let manager = Arc::new(SessionManager::with_data_dir(dir.path().to_owned()));
        let revoked = DeviceId("revoked".into());
        let kept = DeviceId("kept".into());
        let new = DeviceId("new".into());
        manager
            .authorize_device(revoked.clone(), "Old".into())
            .unwrap();
        manager
            .authorize_device_with_key(kept.clone(), "Other".into(), "abcd".into())
            .unwrap();
        let old = manager.admit(revoked.clone()).unwrap();
        let other = manager.admit(kept.clone()).unwrap();
        let token = ReconnectToken::new(old.id.clone(), revoked.0.clone());
        manager.store_reconnect_token(token.clone());
        let path = dir.path().join(DEVICES_FILE);
        let backup = dir.path().join("old");
        std::fs::rename(&path, &backup).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert_eq!(manager.revoke_device(&revoked), Err(RegistryError::Unsaved));
        assert!(old.cancel.is_cancelled());
        assert!(!other.cancel.is_cancelled());
        assert!(!manager.verify_reconnect_token(&old.id, &token.secret));
        assert!(manager.admit(revoked.clone()).is_none());
        assert!(manager.has_unsaved_devices());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
        std::fs::remove_dir(&path).unwrap();
        std::fs::rename(&backup, &path).unwrap();

        // An open reader of the old registry must see the complete original file.
        let previous = std::fs::File::open(&path).unwrap();
        let pairing = manager.start_pairing().unwrap();
        std::thread::scope(|scope| {
            let retry = scope.spawn(|| manager.retry_device_save());
            manager
                .confirm_pairing(&pairing.code, new.clone(), "New".into(), None)
                .unwrap();
            retry.join().unwrap().unwrap();
        });
        assert!(!manager.has_unsaved_devices());
        assert!(!manager.verify_reconnect_token(&old.id, &token.secret));
        let original: Vec<PersistedDeviceEntry> = serde_json::from_reader(previous).unwrap();
        assert!(original.iter().any(|e| e.device_id == revoked.0));
        let reopened = Arc::new(SessionManager::with_data_dir(dir.path().to_owned()));
        assert!(reopened.admit(revoked).is_none());
        assert!(reopened.admit(new).is_some());
        assert_eq!(reopened.device_public_key(&kept), Some(vec![0xab, 0xcd]));
    }

    #[test]
    fn stale_confirmation_and_retry_preserve_new_grant_for_same_id() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("registry");
        let backup = root.path().join("previous");
        std::fs::create_dir(&dir).unwrap();
        let manager = Arc::new(SessionManager::with_data_dir(dir.clone()));
        let device = DeviceId("same".into());
        let first = manager
            .authorize_device(device.clone(), "First".into())
            .unwrap();
        let at = first.paired_at_rfc3339();
        std::fs::rename(&dir, &backup).unwrap();
        std::fs::write(&dir, []).unwrap();
        assert_eq!(
            manager.revoke_if_current(&device, Some(&at)),
            Err(RegistryError::Unsaved)
        );
        assert_eq!(manager.retry_device_save(), Err(RegistryError::Unsaved));
        assert!(manager.has_unsaved_devices());
        let side = DeviceId("concurrent".into());
        let grant = manager.start_pairing().unwrap();
        let failure = manager
            .confirm_pairing(&grant.code, side.clone(), "Concurrent".into(), None)
            .unwrap_err();
        assert_eq!(
            failure.downcast_ref::<RegistryError>(),
            Some(&RegistryError::Unsaved)
        );
        assert!(manager.is_device_authorized(&side));
        assert!(!manager.is_device_authorized(&device));
        std::fs::remove_file(&dir).unwrap();
        std::fs::rename(&backup, &dir).unwrap();
        let next = manager.start_pairing().unwrap();
        let fresh = manager
            .confirm_pairing(&next.code, device.clone(), "Second".into(), None)
            .unwrap();
        let connection = manager.admit(device.clone()).unwrap();
        let token = ReconnectToken::new(connection.id.clone(), device.0.clone());
        manager.store_reconnect_token(token.clone());
        assert!(!manager.has_unsaved_devices());
        assert_eq!(
            manager.revoke_if_current(&device, Some(&at)),
            Err(RegistryError::Changed)
        );
        manager.retry_device_save().unwrap();
        assert!(!connection.cancel.is_cancelled());
        assert!(manager.verify_reconnect_token(&connection.id, &token.secret));
        let reloaded = SessionManager::with_data_dir(dir);
        assert!(reloaded.is_device_authorized(&side));
        assert_eq!(
            reloaded.device_info(&device).unwrap().paired_at,
            fresh.paired_at
        );
        assert_eq!(
            reloaded.revoke_if_current(&device, Some(&at)),
            Err(RegistryError::Changed)
        );
    }

    #[test]
    fn persistence_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let mgr = SessionManager::with_data_dir(dir.path().to_path_buf());

        let dev_id = DeviceId("persist-device".into());
        mgr.authorize_device_with_key(dev_id.clone(), "Persisted Phone".into(), "deadbeef".into())
            .unwrap();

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
