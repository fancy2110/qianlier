use std::rc::Rc;

use gpui::{App, Global};
use proxy::TrafficRecord;
use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};

use crate::model::Session;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedSession {
    id: String,
    method: String,
    host: Option<String>,
    path: String,
    status_code: Option<u16>,
    tls_enabled: bool,
    start_time: u64,
}

const SESSION_STORE_FILE: &str = "session_store.json";
const MAX_SESSIONS: usize = 5000;

pub struct SessionStore {
    sessions: Vec<Rc<Session>>,
    selected_index: Option<usize>,
    persist_path: std::path::PathBuf,
    dirty: bool,
    pub focus_host: Option<String>,
}

impl Global for SessionStore {}

impl SessionStore {
    fn settings_path() -> std::path::PathBuf {
        paths::config_dir().join(SESSION_STORE_FILE)
    }

    pub fn init(cx: &mut App) {
        let path = Self::settings_path();
        let sessions = Self::load_persisted(&path);

        let store = Self {
            sessions,
            selected_index: None,
            persist_path: path,
            dirty: false,
            focus_host: None,
        };

        cx.set_global::<SessionStore>(store);

        cx.observe_global::<SessionStore>(|cx| {
            let store = SessionStore::global(cx);
            store.persist();
        })
        .detach();

        info!(
            "SessionStore initialized with {} sessions",
            SessionStore::global(cx).sessions.len()
        );
    }

    pub fn global(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    pub fn global_mut(cx: &mut App) -> &mut Self {
        cx.global_mut::<Self>()
    }

    fn load_persisted(path: &std::path::Path) -> Vec<Rc<Session>> {
        match std::fs::read_to_string(path) {
            Ok(json) => match serde_json::from_str::<Vec<PersistedSession>>(&json) {
                Ok(items) => {
                    let count = items.len();
                    info!(
                        "Loaded {} persisted session summaries from {:?}",
                        count, path
                    );
                    vec![]
                }
                Err(e) => {
                    warn!("Failed to parse session store {:?}: {}", path, e);
                    vec![]
                }
            },
            Err(_) => {
                debug!("No persisted session store at {:?}", path);
                vec![]
            }
        }
    }

    pub fn persist(&self) {
        let sessions: Vec<PersistedSession> = self
            .sessions
            .iter()
            .filter_map(|s| match s.as_ref() {
                Session::Traffic(record) => Some(PersistedSession {
                    id: record.id.clone(),
                    method: record.request.method.clone(),
                    host: record.request.host.clone(),
                    path: record.request.path.clone(),
                    status_code: record.response.as_ref().map(|r| r.status_code),
                    tls_enabled: record.metadata.tls_enabled,
                    start_time: record.timing.start_time,
                }),
                _ => None,
            })
            .collect();

        if let Some(parent) = self.persist_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        match serde_json::to_string_pretty(&sessions) {
            Ok(json) => {
                if let Err(e) = std::fs::write(&self.persist_path, &json) {
                    warn!("Failed to persist sessions: {}", e);
                }
            }
            Err(e) => {
                warn!("Failed to serialize sessions: {}", e);
            }
        }
    }

    pub fn add_traffic_record(&mut self, record: TrafficRecord) {
        let session = Rc::new(Session::Traffic(record));
        self.sessions.insert(0, session);

        if self.sessions.len() > MAX_SESSIONS {
            self.sessions.truncate(MAX_SESSIONS);
        }

        if let Some(ref mut idx) = self.selected_index {
            *idx += 1;
        }

        self.dirty = true;

        debug!(
            "SessionStore: {} sessions (added new record)",
            self.sessions.len()
        );
    }

    pub fn sessions(&self) -> &[Rc<Session>] {
        &self.sessions
    }

    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    pub fn get(&self, index: usize) -> Option<&Rc<Session>> {
        self.sessions.get(index)
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selected_index
    }

    pub fn selected_session(&self) -> Option<Rc<Session>> {
        self.selected_index
            .and_then(|idx| self.sessions.get(idx))
            .cloned()
    }

    pub fn select(&mut self, index: usize) {
        if index < self.sessions.len() {
            self.selected_index = Some(index);
        }
    }

    pub fn clear(&mut self) {
        self.sessions.clear();
        self.selected_index = None;
        self.dirty = true;
    }

    pub fn clear_selection(&mut self) {
        self.selected_index = None;
    }

    pub fn load_mock_data(&mut self) {
        use proxy::mock::create_mock_traffic_records;
        let records = create_mock_traffic_records();
        info!(
            "Loading {} mock traffic records for UI testing",
            records.len()
        );
        for record in records {
            self.sessions.push(Rc::new(Session::Traffic(record)));
        }
        self.dirty = true;
    }
}
