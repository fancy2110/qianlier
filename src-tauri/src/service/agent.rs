use anyhow::Result;
use tokio::sync::broadcast;

use crate::model::traffic::TrafficRecord;
pub(crate) trait NetAgent: Send + Sync {
    fn start(&mut self) -> Result<()>;

    fn stop(&mut self);

    fn subscribe(&self) -> broadcast::Receiver<TrafficRecord>;

    fn name(&self) -> &'static str;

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
}
