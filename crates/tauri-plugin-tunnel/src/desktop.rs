use serde::de::DeserializeOwned;
use tauri::{AppHandle, Runtime, plugin::PluginApi};

use crate::models::*;

pub fn init<R: Runtime, C: DeserializeOwned>(
    app: &AppHandle<R>,
    _api: PluginApi<R, C>,
) -> crate::Result<Tunnel<R>> {
    Ok(Tunnel(app.clone()))
}

/// Access to the tunnel APIs (desktop — unsupported).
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

    pub fn network_status(&self) -> crate::Result<NetworkStatus> {
        tracing::debug!("tunnel: networkStatus on desktop — returning placeholder");
        // Desktop has no Android network APIs. Return a synthetic entry so the
        // UI can distinguish "><bold></bold>desktop (no tunnel)" from "no networks detected" on mobile.
        Ok(NetworkStatus {
            device_ips: vec![],
            device_networks: vec![DeviceNetworkInfo {
                interface_name: "lo".into(),
                display_name: "Desktop (tunnel unavailable)".into(),
                address: "127.0.0.1".into(),
                prefix_length: 8,
                subnet: Some("127.0.0.0/8".into()),
            }],
        })
    }

    pub fn pair(&self, _params: PairParams) -> crate::Result<PairResult> {
        Ok(PairResult {
            success: false,
            device_id: String::new(),
            session_id: String::new(),
            message: "Pairing is only available on Android".into(),
        })
    }

    pub fn connect_to_tunnel(&self, _params: ConnectParams) -> crate::Result<TunnelStatus> {
        Ok(unsupported_status())
    }

    pub fn disconnect(&self) -> crate::Result<TunnelStatus> {
        Ok(unsupported_status())
    }

    pub fn list_devices(&self) -> crate::Result<Vec<DeviceInfo>> {
        Ok(Vec::new())
    }

    pub fn list_sessions(&self) -> crate::Result<Vec<SessionInfo>> {
        Ok(Vec::new())
    }
}

fn unsupported_status() -> TunnelStatus {
    TunnelStatus {
        state: "unsupported".into(),
        error: Some("The packet tunnel demo is available on Android only".into()),
        ..TunnelStatus::default()
    }
}
