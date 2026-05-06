use anyhow::Result;
use settings::NetworkMode;
use tokio::sync::{broadcast, mpsc::Receiver};

use crate::service::{
    device::{DeviceEvent, DeviceInfo},
    filter::FilterConfig,
    traffic::TrafficRecord,
};

pub(crate) trait NetAgent: Send + Sync {
    fn start(&mut self) -> Result<()>;

    fn stop(&mut self);

    fn is_running(&self) -> bool;

    fn subscribe(&self) -> Receiver<TrafficRecord>;

    fn set_filter(&mut self, filter: FilterConfig);

    fn network_mode(&self) -> NetworkMode;

    fn name(&self) -> &'static str;

    fn all_devices(&self) -> Vec<DeviceInfo>;

    fn set_target_device(&mut self, device: Option<DeviceInfo>);

    fn observe_devices(&self) -> broadcast::Receiver<DeviceEvent>;
}
