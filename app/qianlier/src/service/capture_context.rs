use anyhow::{Context, Error};
use pcap::{Active, Capture, Savefile};

use crate::service::capture_source::CaptureSource;

pub struct Live {
    pub cap: Capture<Active>,
    pub save_file: Option<Savefile>,
}

pub struct Offline {
    cap: Capture<pcap::Offline>,
}

impl Offline {
    pub fn next_packet(&mut self) -> Result<pcap::Packet<'_>, pcap::Error> {
        self.cap.next_packet()
    }
}

pub enum CaptureContext {
    Live(Live),
    Offline(Offline),
}

impl CaptureContext {
    pub fn from_source(source: &CaptureSource, save_file: Option<String>) -> Result<Self, Error> {
        match source {
            CaptureSource::Device(device_info) => {
                let pcap_dev = device_info
                    .clone()
                    .into_pcap()
                    .ok_or_else(|| anyhow::anyhow!("Not a pcap device"))?;
                let inactive = Capture::from_device(pcap_dev)?;
                let cap = inactive
                    .promisc(true)
                    .buffer_size(2_000_000)
                    .snaplen(if save_file.is_some() {
                        i32::from(u16::MAX)
                    } else {
                        200
                    })
                    .immediate_mode(false)
                    .timeout(150)
                    .open()?;
                Ok(CaptureContext::Live(Live {
                    cap,
                    save_file: None,
                }))
            }
            CaptureSource::File(file_source) => {
                let cap = Capture::from_file(&file_source.path)
                    .with_context(|| format!("Failed to open pcap file: {}", file_source.path))?;
                Ok(CaptureContext::Offline(Offline { cap }))
            }
            CaptureSource::Proxy(_proxy) => {
                anyhow::bail!(
                    "Proxy source data comes from the proxy traffic channel, \
                     not from pcap capture. Use ProxyService for proxy-based capture."
                )
            }
            CaptureSource::None => {
                anyhow::bail!("No capture source specified")
            }
        }
    }
}
