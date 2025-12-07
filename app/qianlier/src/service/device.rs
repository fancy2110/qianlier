use std::fmt::Display;

use gpui::SharedString;
use pcap::{Address, Device, DeviceFlags, Linktype};

#[derive(Debug, Clone)]
pub(crate) struct DeviceInfo {
    pub desc: Option<String>,
    pub addresses: Vec<Address>,
    pub link_type: Linktype,
    pub name: SharedString,
    pub version: String,
}

impl DeviceInfo {
    pub(crate) fn from_pcap_device(device: pcap::Device) -> Self {
        DeviceInfo {
            name: SharedString::new(device.name),
            desc: device.desc,
            addresses: device.addresses,
            link_type: Linktype::NULL,
            version: "".to_string(),
        }
    }
}

impl Into<Device> for DeviceInfo {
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

impl Display for DeviceInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "Device: {}", self.name)?;

        if let Some(desc) = &self.desc {
            writeln!(f, "  Description: {}", desc)?;
        }

        if !self.version.is_empty() {
            writeln!(f, "  Version: {}", self.version)?;
        }

        writeln!(f, "  Link Type: {:?}", self.link_type)?;

        Ok(())
    }
}

// impl DropdownItem for DeviceInfo {
//     type Value = DeviceInfo;

//     fn title(&self) -> gpui::SharedString {
//         self.name.clone()
//     }

//     fn value(&self) -> &Self::Value {
//         self
//     }
// }
