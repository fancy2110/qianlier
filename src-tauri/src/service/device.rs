use std::fmt::Display;

use pcap::{Device, DeviceFlags};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PcapDevice {
    pub name: String,
    pub desc: Option<String>,
    pub addresses: Vec<String>,
    pub link_type: i32,
    pub version: String,
}

impl PcapDevice {
    pub(crate) fn from_pcap_device(device: pcap::Device) -> Self {
        PcapDevice {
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

impl From<PcapDevice> for Device {
    fn from(pcap_dev: PcapDevice) -> Device {
        // Try to find the exact device by name
        if let Ok(devices) = Device::list() {
            for device in devices {
                if device.name == pcap_dev.name {
                    return device;
                }
            }
        }

        // Fallback to default lookup device
        Device::lookup().ok().flatten().unwrap_or_else(|| Device {
            name: String::new(),
            desc: None,
            addresses: vec![],
            flags: DeviceFlags::empty(),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DeviceInfo {
    Pcap(PcapDevice),
}

impl DeviceInfo {
    pub fn into_pcap(self) -> Option<PcapDevice> {
        match self {
            DeviceInfo::Pcap(d) => Some(d),
        }
    }
}

impl Display for DeviceInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DeviceInfo::Pcap(d) => {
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
