use anyhow::Error;
use pcap::{Active, Capture, Savefile};

use crate::service::{capture_source::CaptureSource, device::DeviceInfo};

pub struct Live {
    pub cap: Capture<Active>,
    pub save_file: Option<Savefile>,
}

pub struct Offline {
    cap: Capture<pcap::Offline>,
}

pub enum CaptureContext {
    Live(Live),
    Offline(Offline),
}

impl CaptureContext {
    pub fn from_source(source: &CaptureSource, save_file: Option<String>) -> Result<Self, Error> {
        match source {
            CaptureSource::Device(device) => {
                let inactive = Capture::from_device(device.clone())?;
                let cap = inactive
                    .promisc(true)
                    .buffer_size(2_000_000) // 2MB buffer -> 10k packets of 200 bytes
                    .snaplen(if save_file.is_some() {
                        i32::from(u16::MAX)
                    } else {
                        200 // limit stored packets slice dimension (to keep more in the buffer)
                    })
                    .immediate_mode(false)
                    .timeout(150) // ensure UI is updated even if no packets are captured
                    .open()?;
                Ok(CaptureContext::Live(Live {
                    cap: cap,
                    save_file: None,
                }))
            }
            CaptureSource::File() => {
                anyhow::bail!("File capture source is not yet implemented")
            }
            CaptureSource::Proxy() => {
                anyhow::bail!("Proxy capture source is not yet implemented")
            }
            CaptureSource::None => {
                anyhow::bail!("No capture source specified")
            }
        }
    }
}
