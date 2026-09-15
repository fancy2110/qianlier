use serde::{Deserialize, Serialize};

use crate::service::device::DeviceInfo;

#[derive(Clone, Serialize, Deserialize)]
pub enum CaptureSource {
    Device(DeviceInfo),
    File(FileSource),
    /// System-level capture fed by the macOS Network Extension over a Unix
    /// socket — no direct `/dev/bpf` access required.
    SystemExtension,
    None,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct FileSource {
    pub path: String,
}

impl std::fmt::Display for CaptureSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CaptureSource::Device(device) => write!(f, "{}", device),
            CaptureSource::File(file) => write!(f, "File[{}]", file.path),
            CaptureSource::SystemExtension => write!(f, "SystemExtension"),
            CaptureSource::None => write!(f, "None"),
        }
    }
}
