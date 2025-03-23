use anyhow::Result;
use clap::error::Error;
use serde_json::json;
use tauri::Wry;
use tauri::{command, ipc::Channel, path::BaseDirectory, AppHandle, Manager, WindowEvent};
use tauri_plugin_store::JsonValue;
use tauri_plugin_store::StoreExt;
use tracing::{debug, error, event, info, Level};

use crate::{
    quic::{
        config::{Config, ServiceMode},
        event::ConnectEvent,
        Server,
    },
    RUNTIME,
};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    pub host: String,
    pub port: u16,
    pub cert_path: String,
    pub key_path: String,
    pub mode: u8,
    name: String,
    description: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            host: Default::default(),
            port: Default::default(),
            name: Default::default(),
            description: Default::default(),
            cert_path: "".into(),
            key_path: "".into(),
            mode: 0,
        }
    }
}

impl From<JsonValue> for Settings {
    fn from(value: JsonValue) -> Self {
        serde_json::from_value::<Settings>(value).unwrap_or_default()
    }
}

impl From<&Settings> for JsonValue {
    fn from(value: &Settings) -> Self {
        serde_json::to_value(value).unwrap_or_else(|_| JsonValue::Null)
    }
}

#[command]
pub fn save_config(app: AppHandle, settings: Settings) -> Result<(), String> {
    debug!("save config: {:?}", settings);
    let mut rt = RUNTIME.lock().unwrap();
    rt.save_config(&app, settings)
}

/**
 * start proxy server
 */
#[command]
pub fn connect(app: AppHandle) -> Result<(), String> {
    debug!("try to steup connecting");
    let mut rt = RUNTIME.lock().unwrap();

    if let None = rt.server {
        if let Some(config) = &rt.config {
            debug!("prepare server with config: {:?}", config);
            let server = Server::new(config.clone());
            rt.server = Some(server);
        } else {
            error!("failed to start server, config is not set");
        };
    }

    if let Some(server) = &mut rt.server {
        debug!("start connecting");
        match server.start() {
            Ok(_) => {
                debug!("start connecting success");
                Ok(())
            }
            Err(_err) => {
                error!("failed to start server, {:?}", _err);
                Err(_err.to_string())
            }
        }
    } else {
        error!("failed to start server, server is not prepared");
        Err("server is not prepared".to_string())
    }
}

#[command]
pub async fn listen_to_channel(
    app: AppHandle,
    on_event: Channel<ConnectEvent>,
) -> Result<(), String> {
    // 处理 Channel 监听逻辑
    // 这里可以根据需求实现具体的逻辑
    info!("something happened");
    let mut rt = RUNTIME.lock().unwrap();
    rt.events = Some(on_event);
    Ok(())
}
