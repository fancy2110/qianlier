use std::fmt::Display;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureDevice {
    pub name: String,
    pub desc: Option<String>,
    pub addresses: Vec<String>,
    pub link_type: i32,
    pub version: String,
}

impl CaptureDevice {
    pub(crate) fn from_device(device: pcap::Device) -> Self {
        CaptureDevice {
            name: device.name,
            desc: device.desc,
            addresses: device
                .addresses
                .iter()
                .map(|a| format!("{:?}", a))
                .collect(),
            link_type: 0,
            version: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DeviceInfo {
    #[serde(alias = "Pcap")]
    Capture(CaptureDevice),
}

impl DeviceInfo {
    pub fn into_capture(self) -> Option<CaptureDevice> {
        match self {
            DeviceInfo::Capture(d) => Some(d),
        }
    }
}

impl Display for DeviceInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DeviceInfo::Capture(d) => {
                writeln!(f, "Device: {}", d.name)?;
                if let Some(desc) = &d.desc {
                    writeln!(f, "  Description: {}", desc)?;
                }
                if !d.version.is_empty() {
                    writeln!(f, "  Version: {}", d.version)?;
                }
                writeln!(f, "  Link Type: {}", d.link_type)?;
            }
        }
        Ok(())
    }
}
