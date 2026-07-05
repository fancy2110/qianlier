use serde::de::DeserializeOwned;
use tauri::{
    AppHandle, Runtime,
    plugin::{PluginApi, PluginHandle},
};

use crate::models::*;

// initializes the Kotlin or Swift plugin classes
pub fn init<R: Runtime, C: DeserializeOwned>(
    _app: &AppHandle<R>,
    api: PluginApi<R, C>,
) -> crate::Result<Tunnel<R>> {
    #[cfg(target_os = "android")]
    let handle = api.register_android_plugin("com.fancy2110.tunnel", "TunnelPlugin")?;
    #[cfg(not(target_os = "android"))]
    return Err(crate::Error::UnsupportedPlatform);
    Ok(Tunnel(handle))
}

/// Access to the tunnel APIs.
pub struct Tunnel<R: Runtime>(PluginHandle<R>);

impl<R: Runtime> Tunnel<R> {
    pub fn start(&self) -> crate::Result<TunnelStatus> {
        self.0.run_mobile_plugin("start", ()).map_err(Into::into)
    }

    pub fn stop(&self) -> crate::Result<TunnelStatus> {
        self.0.run_mobile_plugin("stop", ()).map_err(Into::into)
    }

    pub fn status(&self) -> crate::Result<TunnelStatus> {
        self.0.run_mobile_plugin("status", ()).map_err(Into::into)
    }
}
