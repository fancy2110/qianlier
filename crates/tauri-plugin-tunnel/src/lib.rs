use tauri::{
    Manager, Runtime,
    plugin::{Builder, TauriPlugin},
};

pub use models::*;

#[cfg(desktop)]
mod desktop;
#[cfg(mobile)]
mod mobile;

mod commands;
mod error;
mod models;

pub use error::{Error, Result};

#[cfg(desktop)]
use desktop::Tunnel;
#[cfg(mobile)]
use mobile::Tunnel;

/// Extensions to [`tauri::App`], [`tauri::AppHandle`] and [`tauri::Window`] to access the tunnel APIs.
pub trait TunnelExt<R: Runtime> {
    fn tunnel(&self) -> &Tunnel<R>;
}

impl<R: Runtime, T: Manager<R>> crate::TunnelExt<R> for T {
    fn tunnel(&self) -> &Tunnel<R> {
        self.state::<Tunnel<R>>().inner()
    }
}

/// Initializes the plugin.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("tunnel")
        .invoke_handler(tauri::generate_handler![
            commands::start,
            commands::stop,
            commands::status,
            commands::network_status,
            commands::pair,
            commands::connect_to_tunnel,
            commands::disconnect,
            commands::list_devices,
            commands::list_sessions,
        ])
        .setup(|app, api| {
            #[cfg(mobile)]
            let tunnel = mobile::init(app, api)?;
            #[cfg(desktop)]
            let tunnel = desktop::init(app, api)?;
            app.manage(tunnel);
            Ok(())
        })
        .build()
}
