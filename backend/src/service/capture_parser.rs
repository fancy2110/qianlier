//! Shared Layer-2/Layer-3 packet parser used by the libpcap live backend and
//! the macOS Network Extension system-Capture backend, so every capture
//! source produces the identical [`RawTraffic`] shape.

use crate::model::traffic::RawTraffic;
use pcap::Linktype;

pub(crate) const MAX_PACKET_BYTES: usize = 16 * 1024;

// Both libpcap open paths use the default microsecond precision. libpcap
// converts nanosecond savefiles to that precision before returning a packet.
pub(super) fn parse_pcap(packet: pcap::Packet<'_>, link: Linktype) -> RawTraffic {
    let ts = packet.header.ts;
    let data = packet.data;
    let len = u64::from(packet.header.len);
    let bytes = &data[..data.len().min(MAX_PACKET_BYTES)];
    let mut traffic = match link {
        Linktype::ETHERNET => parse_packet(bytes, len),
        // The pcap crate's RAW constant is the file LINKTYPE (101).
        // pcap_datalink returns native DLT_RAW (12 on macOS and Linux).
        Linktype::RAW => parse_ip_packet(bytes, len),
        #[cfg(not(target_os = "openbsd"))]
        Linktype(12) => parse_ip_packet(bytes, len),
        Linktype::NULL | Linktype::LOOP => parse_loopback(bytes, len, link),
        _ => {
            let mut raw = new_raw_traffic(bytes, len);
            raw.protocol = format!("RAW (unsupported DLT {})", link.0);
            raw
        }
    };
    traffic.timestamp = (ts.tv_sec as i64)
        .saturating_mul(1000)
        .saturating_add((ts.tv_usec as i64).div_euclid(1000));
    traffic
}

fn parse_loopback(bytes: &[u8], len: u64, link: Linktype) -> RawTraffic {
    let mut raw = new_raw_traffic(bytes, len);
    let [a, b, c, d, ip, ..] = bytes else {
        raw.protocol = "Truncated loopback".into();
        return raw;
    };
    let header = [*a, *b, *c, *d];
    // NULL stores the producer's host byte order, LOOP uses network order.
    let family = if link == Linktype::NULL && *a != 0 {
        u32::from_le_bytes(header)
    } else {
        u32::from_be_bytes(header)
    };
    match (family, ip >> 4) {
        (2, 4) => parse_ipv4(bytes, 4, &mut raw),
        (10 | 24 | 28 | 30, 6) => parse_ipv6(bytes, 4, &mut raw),
        _ => raw.protocol = format!("RAW (loopback family {family})"),
    }
    raw
}

pub(crate) fn parse_packet(data: &[u8], original_length: u64) -> RawTraffic {
    use crate::model::traffic::{PacketField, ProtocolLayer};
    let bytes = &data[..data.len().min(MAX_PACKET_BYTES)];
    let mut traffic = new_raw_traffic(bytes, original_length);
    if bytes.len() < 14 {
        return traffic;
    }
    let ethertype = u16::from_be_bytes([bytes[12], bytes[13]]);
    traffic.layers.push(ProtocolLayer {
        name: "Ethernet".to_string(),
        summary: format!("EtherType 0x{ethertype:04x}"),
        offset: 0,
        length: 14,
        fields: vec![
            PacketField {
                name: "Destination MAC".to_string(),
                value: mac(&bytes[0..6]),
                offset: 0,
                length: 6,
            },
            PacketField {
                name: "Source MAC".to_string(),
                value: mac(&bytes[6..12]),
                offset: 6,
                length: 6,
            },
            PacketField {
                name: "EtherType".to_string(),
                value: format!("0x{ethertype:04x}"),
                offset: 12,
                length: 2,
            },
        ],
    });
    match ethertype {
        0x0800 => parse_ipv4(bytes, 14, &mut traffic),
        0x86dd => parse_ipv6(bytes, 14, &mut traffic),
        0x0806 => traffic.protocol = "ARP".to_string(),
        _ => traffic.protocol = "L2".to_string(),
    }
    traffic
}

/// Parse an IP packet delivered by `NEFilterPacketProvider`. Unlike libpcap,
/// that API provides the network-layer packet rather than an Ethernet frame.
pub(crate) fn parse_ip_packet(data: &[u8], original_length: u64) -> RawTraffic {
    let bytes = &data[..data.len().min(MAX_PACKET_BYTES)];
    let mut traffic = new_raw_traffic(bytes, original_length);
    match bytes.first().map(|version| version >> 4) {
        Some(4) => parse_ipv4(bytes, 0, &mut traffic),
        Some(6) => parse_ipv6(bytes, 0, &mut traffic),
        _ => traffic.protocol = "RAW".to_string(),
    }
    traffic
}

fn new_raw_traffic(bytes: &[u8], original_length: u64) -> RawTraffic {
    RawTraffic {
        timestamp: 0, // Supplied by the pcap or Network Extension frame.
        source: String::new(),
        destination: String::new(),
        protocol: "RAW".to_string(),
        size: original_length,
        metadata: std::collections::HashMap::new(),
        raw_bytes: bytes.to_vec(),
        captured_length: bytes.len() as u64,
        truncated: original_length > bytes.len() as u64,
        layers: Vec::new(),
    }
}

fn parse_ipv4(bytes: &[u8], link_offset: usize, traffic: &mut RawTraffic) {
    use crate::model::traffic::{PacketField, ProtocolLayer};
    let offset = link_offset;
    if bytes.len() < offset + 20 {
        traffic.protocol = "Malformed IPv4".to_string();
        return;
    }
    let header_len = usize::from(bytes[offset] & 0x0f) * 4;
    if header_len < 20 || bytes.len() < offset + header_len {
        traffic.protocol = "Malformed IPv4".to_string();
        return;
    }
    let source = std::net::Ipv4Addr::new(
        bytes[offset + 12],
        bytes[offset + 13],
        bytes[offset + 14],
        bytes[offset + 15],
    )
    .to_string();
    let destination = std::net::Ipv4Addr::new(
        bytes[offset + 16],
        bytes[offset + 17],
        bytes[offset + 18],
        bytes[offset + 19],
    )
    .to_string();
    let protocol = bytes[offset + 9];
    traffic.source = source.clone();
    traffic.destination = destination.clone();
    traffic.layers.push(ProtocolLayer {
        name: "IPv4".to_string(),
        summary: format!("{source} -> {destination}"),
        offset,
        length: header_len,
        fields: vec![
            PacketField {
                name: "Source".to_string(),
                value: source,
                offset: offset + 12,
                length: 4,
            },
            PacketField {
                name: "Destination".to_string(),
                value: destination,
                offset: offset + 16,
                length: 4,
            },
            PacketField {
                name: "Protocol".to_string(),
                value: protocol.to_string(),
                offset: offset + 9,
                length: 1,
            },
        ],
    });
    // Only the first fragment starts with a transport header.
    let fragment = u16::from_be_bytes([bytes[offset + 6], bytes[offset + 7]]);
    if fragment & 0x1fff != 0 {
        traffic.protocol = "IPv4 fragment".to_string();
        return;
    }
    parse_transport(bytes, offset + header_len, protocol, traffic);
}

fn parse_ipv6(bytes: &[u8], link_offset: usize, traffic: &mut RawTraffic) {
    use crate::model::traffic::{PacketField, ProtocolLayer};
    let offset = link_offset;
    if bytes.len() < offset + 40 {
        traffic.protocol = "Malformed IPv6".to_string();
        return;
    }
    let source = std::net::Ipv6Addr::from(
        <[u8; 16]>::try_from(&bytes[offset + 8..offset + 24]).unwrap_or([0; 16]),
    )
    .to_string();
    let destination = std::net::Ipv6Addr::from(
        <[u8; 16]>::try_from(&bytes[offset + 24..offset + 40]).unwrap_or([0; 16]),
    )
    .to_string();
    let next = bytes[offset + 6];
    traffic.source = source.clone();
    traffic.destination = destination.clone();
    traffic.layers.push(ProtocolLayer {
        name: "IPv6".to_string(),
        summary: format!("{source} -> {destination}"),
        offset,
        length: 40,
        fields: vec![
            PacketField {
                name: "Source".to_string(),
                value: source,
                offset: offset + 8,
                length: 16,
            },
            PacketField {
                name: "Destination".to_string(),
                value: destination,
                offset: offset + 24,
                length: 16,
            },
            PacketField {
                name: "Next Header".to_string(),
                value: next.to_string(),
                offset: offset + 6,
                length: 1,
            },
        ],
    });
    parse_transport(bytes, offset + 40, next, traffic);
}

fn parse_transport(bytes: &[u8], offset: usize, protocol: u8, traffic: &mut RawTraffic) {
    use crate::model::traffic::{PacketField, ProtocolLayer};
    let (name, minimum) = match protocol {
        6 => ("TCP", 20),
        17 => ("UDP", 8),
        1 => ("ICMP", 4),
        58 => ("ICMPv6", 4),
        _ => {
            traffic.protocol = if traffic.layers.last().is_some_and(|l| l.name == "IPv6") {
                "IPv6"
            } else {
                "IPv4"
            }
            .to_string();
            return;
        }
    };
    traffic.protocol = name.to_string();
    if bytes.len() < offset + minimum {
        traffic.protocol = format!("Malformed {name}");
        return;
    }
    let mut length = minimum;
    let mut issue = None;
    if protocol == 6 {
        let declared = usize::from(bytes[offset + 12] >> 4) * 4;
        if declared < minimum {
            issue = Some("Malformed TCP data offset");
        } else {
            length = declared.min(bytes.len() - offset);
            if length < declared {
                issue = Some("Truncated TCP header");
                traffic.truncated = true;
            }
        }
    }
    let mut fields = Vec::new();
    let summary = if protocol == 6 || protocol == 17 {
        let source = u16::from_be_bytes([bytes[offset], bytes[offset + 1]]);
        let destination = u16::from_be_bytes([bytes[offset + 2], bytes[offset + 3]]);
        fields.push(PacketField {
            name: "Source Port".to_string(),
            value: source.to_string(),
            offset,
            length: 2,
        });
        fields.push(PacketField {
            name: "Destination Port".to_string(),
            value: destination.to_string(),
            offset: offset + 2,
            length: 2,
        });
        format!("{source} -> {destination}")
    } else {
        fields.push(PacketField {
            name: "Type".to_string(),
            value: bytes[offset].to_string(),
            offset,
            length: 1,
        });
        fields.push(PacketField {
            name: "Code".to_string(),
            value: bytes[offset + 1].to_string(),
            offset: offset + 1,
            length: 1,
        });
        format!("Type {}, code {}", bytes[offset], bytes[offset + 1])
    };
    traffic.layers.push(ProtocolLayer {
        name: name.to_string(),
        summary: match issue {
            Some(problem) => format!("{summary} · {problem}"),
            None => summary,
        },
        offset,
        length,
        fields,
    });
}

fn mac(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_tcp_ipv4_packet() -> Vec<u8> {
        let mut packet = Vec::new();
        packet.extend([0xaa; 6]);
        packet.extend([0xbb; 6]);
        packet.extend([0x08, 0x00]);
        packet.extend([
            0x45, 0x00, 0x00, 0x28, 0x00, 0x00, 0x00, 0x00, 0x40, 0x06, 0x00, 0x00, 10, 0, 0, 1,
            10, 0, 0, 2,
        ]);
        packet.extend([
            0x04, 0xd2, 0x1f, 0x90, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x50, 0x18,
            0x20, 0x00, 0x00, 0x00, 0x00, 0x00,
        ]);
        packet
    }

    #[test]
    fn network_extension_ipv4_packet_starts_at_ip_layer() {
        let packet = minimal_tcp_ipv4_packet();
        let ip_packet = packet[14..].to_vec();
        let parsed = parse_ip_packet(&ip_packet, 60);
        assert_eq!(parsed.source, "10.0.0.1");
        assert_eq!(parsed.destination, "10.0.0.2");
        assert_eq!(parsed.protocol, "TCP");
        assert_eq!(parsed.layers[0].name, "IPv4");
        assert_eq!(parsed.layers[0].offset, 0);
        assert_eq!(parsed.layers[1].name, "TCP");
        assert_eq!(parsed.layers[1].offset, 20);
        assert_eq!(parsed.size, 60);
        assert!(parsed.truncated);
    }

    #[test]
    fn libpcap_ipv4_packet_starts_at_ethernet_layer() {
        let parsed = parse_packet(&minimal_tcp_ipv4_packet(), 54);
        assert_eq!(parsed.protocol, "TCP");
        assert_eq!(parsed.layers[0].name, "Ethernet");
        assert_eq!(parsed.layers[1].offset, 14);
        assert_eq!(parsed.layers[2].offset, 34);
    }
}
