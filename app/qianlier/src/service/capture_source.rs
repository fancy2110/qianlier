use std::net::SocketAddr;

use crate::service::device::DeviceInfo;

/// Capture source
/// include http/tcp proxy or local device capture data
#[derive(Clone)]
pub enum CaptureSource {
    Device(DeviceInfo),
    Proxy(ProxySource),
    File(FileSource),
    None,
}

#[derive(Clone)]
pub struct ProxySource {
    pub addr: SocketAddr,
}

impl ProxySource {
    pub fn new(addr: SocketAddr) -> Self {
        Self { addr }
    }
}

#[derive(Clone)]
pub struct FileSource {
    pub path: String,
}

impl FileSource {
    pub fn new(path: String) -> Self {
        Self { path }
    }
}

impl CaptureSource {
    pub fn from(device_info: &Option<DeviceInfo>) -> Self {
        match device_info {
            None => CaptureSource::None,
            Some(info) => CaptureSource::Device(info.clone()),
        }
    }

    pub fn is_device(&self) -> bool {
        matches!(self, CaptureSource::Device(_))
    }

    pub fn is_proxy(&self) -> bool {
        matches!(self, CaptureSource::Proxy(_))
    }

    pub fn is_file(&self) -> bool {
        matches!(self, CaptureSource::File(_))
    }
}

impl std::fmt::Display for CaptureSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CaptureSource::Device(device) => write!(f, "Device: {}", device.name),
            CaptureSource::Proxy(proxy) => write!(f, "Proxy[{}]", proxy.addr),
            CaptureSource::File(file) => write!(f, "File[{}]", file.path),
            CaptureSource::None => write!(f, "None"),
        }
    }
}
