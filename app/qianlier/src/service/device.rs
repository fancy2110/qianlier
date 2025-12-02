use std::fmt::Display;

use gpui::SharedString;
use gpui_component::dropdown::DropdownItem;
use pcap::{Address, Linktype};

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

impl DropdownItem for DeviceInfo {
    type Value = DeviceInfo;

    fn title(&self) -> gpui::SharedString {
        self.name.clone()
    }

    fn value(&self) -> &Self::Value {
        self
    }
}
