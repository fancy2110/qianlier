use tauri::{AppHandle, Runtime, command};

use crate::{Result, TunnelExt, TunnelStatus};

#[command]
pub(crate) async fn start<R: Runtime>(app: AppHandle<R>) -> Result<TunnelStatus> {
    app.tunnel().start()
}

#[command]
pub(crate) async fn stop<R: Runtime>(app: AppHandle<R>) -> Result<TunnelStatus> {
    app.tunnel().stop()
}

#[command]
pub(crate) async fn status<R: Runtime>(app: AppHandle<R>) -> Result<TunnelStatus> {
    app.tunnel().status()
}
