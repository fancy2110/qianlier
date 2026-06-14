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
            addresses: device.addresses.iter().map(|a| format!("{:?}", a)).collect(),
            link_type: 0,
            version: String::new(),
        }
    }
}

impl Into<Device> for PcapDevice {
    fn into(self) -> Device {
        for device in Device::list().unwrap_or_default() {
            if device.name.eq(&self.name) {
                return device;
            }
        }

        Device::lookup().unwrap_or(None).unwrap_or_else(|| Device {
            name: String::new(),
            desc: None,
            addresses: vec![],
            flags: DeviceFlags::empty(),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyDevice {
    pub listen_addr: String,
    pub server_info: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VpnDevice {
    pub server_addr: String,
    pub device_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DeviceInfo {
    Pcap(PcapDevice),
    Proxy(ProxyDevice),
    Vpn(VpnDevice),
}

impl DeviceInfo {
    pub fn title(&self) -> String {
        match self {
            DeviceInfo::Pcap(d) => d.name.clone(),
            DeviceInfo::Proxy(d) => d.listen_addr.clone(),
            DeviceInfo::Vpn(d) => d.server_addr.clone(),
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            DeviceInfo::Pcap(_) => "Pcap",
            DeviceInfo::Proxy(_) => "Proxy",
            DeviceInfo::Vpn(_) => "VPN",
        }
    }

    pub fn info(&self) -> String {
        match self {
            DeviceInfo::Pcap(d) => d.desc.clone().unwrap_or_default(),
            DeviceInfo::Proxy(d) => d.server_info.clone(),
            DeviceInfo::Vpn(d) => d.device_name.clone(),
        }
    }

    pub fn as_pcap_mut(&mut self) -> Option<&mut PcapDevice> {
        match self {
            DeviceInfo::Pcap(d) => Some(d),
            _ => None,
        }
    }

    pub fn into_pcap(self) -> Option<PcapDevice> {
        match self {
            DeviceInfo::Pcap(d) => Some(d),
            _ => None,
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
            DeviceInfo::Proxy(d) => {
                writeln!(f, "Proxy: {}", d.listen_addr)?;
                writeln!(f, "  Info: {}", d.server_info)?;
            }
            DeviceInfo::Vpn(d) => {
                writeln!(f, "VPN: {}", d.server_addr)?;
                writeln!(f, "  Device: {}", d.device_name)?;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DeviceEvent {
    Added(DeviceInfo),
    Removed(DeviceInfo),
    Modified(DeviceInfo),
}

impl Display for DeviceEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DeviceEvent::Added(info) => write!(f, "Added: {}", info),
            DeviceEvent::Removed(info) => write!(f, "Removed: {}", info),
            DeviceEvent::Modified(info) => write!(f, "Modified: {}", info),
        }
    }
}
