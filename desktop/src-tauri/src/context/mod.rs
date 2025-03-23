use std::sync::Arc;

use byte_pool::Block;
use tauri::{
    ipc::Channel, path::BaseDirectory, App, AppHandle, EventLoopMessage, Manager, WindowEvent, Wry,
};
use tauri_plugin_store::{Store, StoreExt};
use tracing::{debug, info};

use crate::{
    command::server::Settings,
    quic::{
        config::{Config, ServiceMode},
        event::ConnectEvent,
        Server,
    },
};

pub const TUNNEL_MODE_IN: &str = "IN";
pub const TUNNEL_MODE_OUT: &str = "OUT";

pub struct Runtime {
    pub events: Option<Channel<ConnectEvent>>,
    pub server: Option<Server>,
    pub app: Option<AppHandle>,
    pub config: Option<Config>,
    pub store: Option<Arc<Store<Wry>>>,
}

impl Runtime {
    const COMMON_CONFIG_FILE: &str = "common.json";
    const KEY_PROXY_SERVER: &str = "key_proxy_server";
    pub const DEFAULT_CERT_FILE: &str = "resources/localhost.crt.pem";
    pub const DEFAULT_KEY_FILE: &str = "resources/localhost.key.pem";

    pub fn new() -> Self {
        Self {
            events: None,
            server: None,
            app: None,
            config: None,
            store: None,
        }
    }

    /// init runtime
    pub fn init(&mut self, app: &AppHandle) {
        let handle = app.clone();
        self.app = Some(handle);

        let kv = self.load_preference(Self::COMMON_CONFIG_FILE).unwrap();
        if let Some(config_json) = kv.get(Self::KEY_PROXY_SERVER) {
            debug!("runtime init, load config: {:?}", config_json);
            let settings: Settings = config_json.into();
            self.update_config(app, &settings);
        }
        self.store = Some(kv);
    }

    pub fn save_config(&mut self, app: &AppHandle, settings: Settings) -> Result<(), String> {
        debug!("save new config: {:?}", settings);
        let kv = self.store.as_ref().unwrap();
        kv.set(Self::KEY_PROXY_SERVER, &settings);
        self.update_config(app, &settings);
        Ok(())
    }

    /// update proxy server config
    fn update_config(&mut self, app: &AppHandle, settings: &Settings) {
        let addr = settings.host.parse().unwrap();
        let port = settings.port;
        let mode = ServiceMode::Tcp;

        let resolver = app.path();
        let crt_path = resolver
            .resolve(settings.cert_path.as_str(), BaseDirectory::Resource)
            .unwrap();
        let key_path = resolver
            .resolve(settings.key_path.as_str(), BaseDirectory::Resource)
            .unwrap();
        debug!("update config witch crt:{:?}, key:{:?}", crt_path, key_path);

        let new = if let Some(current) = self.config.take() {
            Config {
                addr,
                port,
                cert_path: crt_path,
                key_path,
                ..current
            }
        } else {
            Config::new(addr, port, crt_path, key_path, mode)
        };
        self.config = Some(new);
    }

    /// load kv
    pub fn load_preference(&self, path: &str) -> Result<Arc<Store<Wry>>, String> {
        if let Some(app) = &self.app {
            let kv = app.store(path);
            if let Ok(kv) = kv {
                Ok(kv)
            } else {
                return Err("load kv failed".to_owned());
            }
        } else {
            return Err("app is not prepared".to_owned());
        }
    }
}
