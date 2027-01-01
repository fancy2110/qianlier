use anyhow::Result;
use tokio::sync::broadcast;

use crate::model::traffic::TrafficPublication;
pub(crate) trait NetAgent: Send + Sync {
    fn start(&mut self) -> Result<()>;

    fn stop(&mut self);

    fn subscribe(&self) -> broadcast::Receiver<TrafficPublication>;

    fn name(&self) -> &'static str;

    fn running_http_port(&self) -> Option<u16> {
        None
    }

    fn traffic_storage(&self) -> Option<std::sync::Arc<proxy::TrafficStorage>> {
        None
    }

    fn respond_breakpoint(
        &self,
        _id: &str,
        _decision: proxy::breakpoint::BreakpointDecision,
    ) -> Result<()> {
        anyhow::bail!("This capture agent does not support breakpoints")
    }

    /// Toggle per-host HTTPS decryption, hot-updating a running proxy.
    /// Returns the resulting decryption state.
    fn set_host_decryption(&mut self, _host: &str, _enabled: bool) -> Result<bool> {
        anyhow::bail!("This capture agent does not support per-host HTTPS decryption")
    }
}
