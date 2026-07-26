use serde::de::DeserializeOwned;
use tauri::{
    AppHandle, Runtime,
    plugin::{PluginApi, PluginHandle},
};

use crate::models::*;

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
        self.0
            .run_mobile_plugin("start", StartParams::default())
            .map_err(Into::into)
    }

    pub fn stop(&self) -> crate::Result<TunnelStatus> {
        self.0.run_mobile_plugin("stop", ()).map_err(Into::into)
    }

    pub fn status(&self) -> crate::Result<TunnelStatus> {
        self.0.run_mobile_plugin("status", ()).map_err(Into::into)
    }

    pub fn network_status(&self) -> crate::Result<NetworkStatus> {
        tracing::debug!("tunnel: invoking mobile plugin networkStatus");
        self.0
            .run_mobile_plugin("networkStatus", ())
            .map(|result: NetworkStatus| {
                tracing::info!(
                    "tunnel: networkStatus returned {} IPs on {} networks",
                    result.device_ips.len(),
                    result.device_networks.len()
                );
                result
            })
            .map_err(|e| {
                tracing::error!("tunnel: networkStatus mobile plugin failed: {}", e);
                e.into()
            })
    }

    pub fn pair(&self, params: PairParams) -> crate::Result<PairResult> {
        self.0.run_mobile_plugin("pair", params).map_err(Into::into)
    }

    pub fn connect_to_tunnel(&self, params: ConnectParams) -> crate::Result<TunnelStatus> {
        self.0
            .run_mobile_plugin("connect", params)
            .map_err(Into::into)
    }

    pub fn disconnect(&self) -> crate::Result<TunnelStatus> {
        self.0
            .run_mobile_plugin("disconnect", ())
            .map_err(Into::into)
    }

    pub fn list_devices(&self) -> crate::Result<Vec<DeviceInfo>> {
        self.0
            .run_mobile_plugin("listDevices", ())
            .map_err(Into::into)
    }

    pub fn list_sessions(&self) -> crate::Result<Vec<SessionInfo>> {
        self.0
            .run_mobile_plugin("listSessions", ())
            .map_err(Into::into)
    }
}
