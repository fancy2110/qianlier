use anyhow::Result;
use tokio::sync::broadcast;

use crate::model::traffic::NetworkMode;
use crate::service::device::{DeviceEvent, DeviceInfo};
use crate::service::filter::FilterConfig;
use crate::model::traffic::TrafficRecord;

pub(crate) trait NetAgent: Send + Sync {
    fn start(&mut self) -> Result<()>;

    fn stop(&mut self);

    fn is_running(&self) -> bool;

    fn subscribe(&self) -> broadcast::Receiver<TrafficRecord>;

    fn set_filter(&mut self, filter: FilterConfig);

    fn network_mode(&self) -> NetworkMode;

    fn name(&self) -> &'static str;

    fn all_devices(&self) -> Vec<DeviceInfo>;

    fn set_target_device(&mut self, device: Option<DeviceInfo>);

    fn observe_devices(&self) -> broadcast::Receiver<DeviceEvent>;

    /// Resume the currently paused breakpoint. Default: no-op (not all agents support breakpoints).
    fn respond_breakpoint(&self) {}
}
