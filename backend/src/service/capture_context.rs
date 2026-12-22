use anyhow::{Context, Error};
use pcap::{Active, Capture};

use crate::service::capture_source::CaptureSource;

pub struct Live {
    pub cap: Capture<Active>,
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

fn apply_filter<T: pcap::Activated>(
    cap: &mut Capture<T>,
    bpf_filter: Option<&str>,
) -> Result<(), Error> {
    if let Some(filter) = bpf_filter {
        cap.filter(filter, true)
            .with_context(|| format!("Invalid BPF filter: {filter}"))?;
    }
    Ok(())
}

impl CaptureContext {
    pub(super) fn datalink(&self) -> pcap::Linktype {
        match self {
            Self::Live(live) => live.cap.get_datalink(),
            Self::Offline(file) => file.cap.get_datalink(),
        }
    }

    pub fn from_source(
        source: &CaptureSource,
        snaplen: i32,
        bpf_filter: Option<&str>,
        promiscuous: bool,
    ) -> Result<Self, Error> {
        match source {
            CaptureSource::Device(device_info) => {
                let capture_device = device_info
                    .clone()
                    .into_capture()
                    .ok_or_else(|| anyhow::anyhow!("Not a capture device"))?;
                let inactive = Capture::from_device(capture_device.name.as_str())?;
                let mut cap = inactive
                    .promisc(promiscuous)
                    .buffer_size(2_000_000)
                    .snaplen(snaplen)
                    .immediate_mode(false)
                    .timeout(150)
                    .open()?;
                apply_filter(&mut cap, bpf_filter)?;
                Ok(CaptureContext::Live(Live { cap }))
            }
            CaptureSource::File(file_source) => {
                let mut cap = Capture::from_file(&file_source.path).with_context(|| {
                    format!("Failed to open capture file: {}", file_source.path)
                })?;
                apply_filter(&mut cap, bpf_filter)?;
                Ok(CaptureContext::Offline(Offline { cap }))
            }
            CaptureSource::None => {
                anyhow::bail!("No capture source specified")
            }
            CaptureSource::SystemExtension => {
                anyhow::bail!("System Extension capture does not use libpcap")
            }
        }
    }
}
