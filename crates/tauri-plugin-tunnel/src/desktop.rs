use serde::de::DeserializeOwned;
use tauri::{AppHandle, Runtime, plugin::PluginApi};

use crate::models::*;

pub fn init<R: Runtime, C: DeserializeOwned>(
    app: &AppHandle<R>,
    _api: PluginApi<R, C>,
) -> crate::Result<Tunnel<R>> {
    Ok(Tunnel(app.clone()))
}

/// Access to the tunnel APIs.
pub struct Tunnel<R: Runtime>(AppHandle<R>);

impl<R: Runtime> Tunnel<R> {
    pub fn start(&self) -> crate::Result<TunnelStatus> {
        Ok(unsupported_status())
    }

    pub fn stop(&self) -> crate::Result<TunnelStatus> {
        Ok(unsupported_status())
    }

    pub fn status(&self) -> crate::Result<TunnelStatus> {
        Ok(unsupported_status())
    }
}

fn unsupported_status() -> TunnelStatus {
    TunnelStatus {
        state: "unsupported".into(),
        error: Some("The packet tunnel demo is available on Android only".into()),
        ..TunnelStatus::default()
    }
}
