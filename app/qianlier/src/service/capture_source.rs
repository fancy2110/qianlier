use std::path::Display;

use crate::service::{capture_context::CaptureContext, device::DeviceInfo};

/// Capture source
/// include http/tcp proxy or local device capture data
#[derive(Clone)]
pub enum CaptureSource {
    Device(DeviceInfo), //network device
    Proxy(),            //proxy device
    File(),             // file data source
    None,
}

impl CaptureSource {
    pub fn from(device_info: &Option<DeviceInfo>) -> Self {
        match device_info {
            None => CaptureSource::None,
            Some(info) => CaptureSource::Device(info.clone()),
        }
    }
}

impl std::fmt::Display for CaptureSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CaptureSource::Device(device) => write!(f, "Device: {:?}", device),
            CaptureSource::Proxy() => write!(f, "Proxy"),
            CaptureSource::File() => write!(f, "File"),
            CaptureSource::None => write!(f, "None"),
        }
    }
}
