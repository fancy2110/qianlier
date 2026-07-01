use anyhow::Result;
use tokio::sync::broadcast;

use crate::model::traffic::TrafficRecord;
pub(crate) trait NetAgent: Send + Sync {
    fn start(&mut self) -> Result<()>;

    fn stop(&mut self);

    fn subscribe(&self) -> broadcast::Receiver<TrafficRecord>;

    fn name(&self) -> &'static str;

    /// Resume the currently paused breakpoint. Default: no-op (not all agents support breakpoints).
    fn respond_breakpoint(&self) {}
}
