use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use anyhow::Error;
use tokio::sync::broadcast;
use tracing::{debug, error};

use crate::model::traffic::{TrafficEpoch, TrafficPublication, TrafficRecord};
use crate::service::capture_parser::parse_pcap;
use crate::service::{
    agent::NetAgent, capture_context::CaptureContext, capture_source::CaptureSource,
    device::DeviceInfo,
};

pub(crate) const DEFAULT_LIVE_SNAPLEN: i32 = 65_535;

#[derive(Clone)]
pub(crate) struct CaptureStartOptions {
    source: CaptureSource,
    bpf_filter: Option<String>,
    promiscuous: bool,
    snaplen: i32,
}

impl CaptureStartOptions {
    pub(crate) fn new(device: DeviceInfo, bpf_filter: Option<String>, promiscuous: bool) -> Self {
        Self {
            source: CaptureSource::Device(device),
            bpf_filter: bpf_filter.and_then(|filter| {
                let trimmed = filter.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_string())
            }),
            promiscuous,
            snaplen: DEFAULT_LIVE_SNAPLEN,
        }
    }

    /// Capture through the macOS Network Extension (system-level, no BPF).
    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn system_extension() -> Self {
        Self {
            source: CaptureSource::SystemExtension,
            bpf_filter: None,
            promiscuous: false,
            snaplen: DEFAULT_LIVE_SNAPLEN,
        }
    }

    pub(crate) fn is_system_extension(&self) -> bool {
        matches!(self.source, CaptureSource::SystemExtension)
    }
}

pub(super) type CaptureExit = tokio::sync::oneshot::Sender<Result<(), Error>>;

struct CaptureService {
    options: CaptureStartOptions,
    cancel: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
    traffic_tx: broadcast::Sender<TrafficPublication>,
    publication_epoch: TrafficEpoch,
    exit: Option<CaptureExit>,
}

impl NetAgent for CaptureService {
    fn start(&mut self) -> Result<(), Error> {
        if self.handle.is_some() {
            return Ok(());
        }
        let options = &self.options;
        let context = CaptureContext::from_source(
            &options.source,
            options.snaplen,
            options.bpf_filter.as_deref(),
            options.promiscuous,
        )?;
        let exit = self
            .exit
            .take()
            .ok_or_else(|| anyhow::anyhow!("Capture already stopped"))?;
        let traffic_tx = self.traffic_tx.clone();
        let publication_epoch = self.publication_epoch.clone();
        let cancel = self.cancel.clone();
        self.handle = Some(thread::Builder::new().name("qianlier-pcap".into()).spawn(
            move || {
                let result = capture_loop(context, traffic_tx, publication_epoch, cancel);
                if exit.send(result).is_err() {
                    debug!("Capture monitor closed");
                }
            },
        )?);
        Ok(())
    }

    fn stop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take()
            && handle.join().is_err()
        {
            error!("Capture thread panicked");
        }
    }

    fn subscribe(&self) -> broadcast::Receiver<TrafficPublication> {
        self.traffic_tx.subscribe()
    }

    fn name(&self) -> &'static str {
        "Capture"
    }
}

pub(super) fn factory_capture(
    options: CaptureStartOptions,
    exit: CaptureExit,
    publication_epoch: TrafficEpoch,
) -> Box<dyn NetAgent> {
    Box::new(CaptureService {
        options,
        cancel: Arc::new(AtomicBool::new(false)),
        handle: None,
        traffic_tx: broadcast::channel(1024).0,
        publication_epoch,
        exit: Some(exit),
    })
}

fn capture_loop(
    mut context: CaptureContext,
    traffic_tx: broadcast::Sender<TrafficPublication>,
    publication_epoch: TrafficEpoch,
    cancel: Arc<AtomicBool>,
) -> Result<(), Error> {
    let link = context.datalink();
    let offline = matches!(context, CaptureContext::Offline(_));
    while !cancel.load(Ordering::SeqCst) {
        let packet = match &mut context {
            CaptureContext::Live(live) => live.cap.next_packet(),
            CaptureContext::Offline(file) => file.next_packet(),
        };
        match packet {
            Ok(packet) => {
                let record = TrafficRecord::Capture(parse_pcap(packet, link));
                if traffic_tx
                    .send(TrafficPublication::untracked(record, &publication_epoch))
                    .is_err()
                {
                    anyhow::bail!("Capture traffic relay closed");
                }
            }
            Err(pcap::Error::TimeoutExpired) if !offline => continue,
            Err(pcap::Error::NoMorePackets) if offline => break,
            Err(error) => anyhow::bail!("Error reading packet: {error}"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::capture_parser::{MAX_PACKET_BYTES, parse_packet};
    use crate::service::device::CaptureDevice;

    fn test_device() -> DeviceInfo {
        DeviceInfo::Capture(CaptureDevice {
            name: "test0".to_string(),
            desc: None,
            addresses: Vec::new(),
            link_type: 0,
            version: String::new(),
        })
    }

    #[test]
    fn capture_start_options_trim_filter_and_use_full_snaplen() {
        let options =
            CaptureStartOptions::new(test_device(), Some("  tcp port 443  ".to_string()), true);
        assert_eq!(options.bpf_filter.as_deref(), Some("tcp port 443"));
        assert!(options.promiscuous);
        assert_eq!(options.snaplen, DEFAULT_LIVE_SNAPLEN);
    }

    #[test]
    fn capture_start_options_drop_empty_filter() {
        let options = CaptureStartOptions::new(test_device(), Some("  ".to_string()), false);
        assert_eq!(options.bpf_filter, None);
        assert!(!options.promiscuous);
    }

    #[test]
    fn short_packet_reports_raw_size() {
        let packet = [0_u8; 8];
        let parsed = parse_packet(&packet, packet.len() as u64);
        assert_eq!(parsed.protocol, "RAW");
        assert_eq!(parsed.size, 8);
        assert_eq!(parsed.raw_bytes, packet);
    }

    #[test]
    fn parses_ipv4_tcp_fixture_and_preserves_original_bytes() {
        let mut packet = vec![0_u8; 54];
        packet[12..14].copy_from_slice(&0x0800_u16.to_be_bytes());
        packet[14] = 0x45;
        packet[23] = 6;
        packet[26..30].copy_from_slice(&[192, 168, 1, 10]);
        packet[30..34].copy_from_slice(&[93, 184, 216, 34]);
        packet[34..36].copy_from_slice(&51_234_u16.to_be_bytes());
        packet[36..38].copy_from_slice(&443_u16.to_be_bytes());

        let parsed = parse_packet(&packet, packet.len() as u64);

        assert_eq!(parsed.raw_bytes, packet);
        assert_eq!(parsed.source, "192.168.1.10");
        assert_eq!(parsed.destination, "93.184.216.34");
        assert_eq!(parsed.protocol, "TCP");
        assert_eq!(
            parsed
                .layers
                .iter()
                .map(|layer| layer.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Ethernet", "IPv4", "TCP"]
        );
        assert_eq!(parsed.layers[2].fields[1].value, "443");
    }

    #[test]
    fn bounds_ipc_packet_bytes_and_marks_truncation() {
        let packet = vec![0_u8; MAX_PACKET_BYTES + 100];
        let parsed = parse_packet(&packet, packet.len() as u64);
        assert_eq!(parsed.raw_bytes.len(), MAX_PACKET_BYTES);
        assert!(parsed.truncated);
    }
}
