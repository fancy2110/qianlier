//! Shared Layer-2/Layer-3 packet parser used by the libpcap live backend and
//! the macOS Network Extension system-Capture backend, so every capture
//! source produces the identical [`RawTraffic`] shape.

use crate::model::traffic::RawTraffic;

pub(crate) const MAX_PACKET_BYTES: usize = 16 * 1024;

pub(crate) fn parse_packet(data: &[u8], original_length: u64) -> RawTraffic {
    use crate::model::traffic::{PacketField, ProtocolLayer};
    let bytes = &data[..data.len().min(MAX_PACKET_BYTES)];
    let mut traffic = RawTraffic {
        timestamp: chrono::Utc::now().timestamp_millis(),
        source: String::new(),
        destination: String::new(),
        protocol: "RAW".to_string(),
        size: original_length,
        metadata: std::collections::HashMap::new(),
        raw_bytes: bytes.to_vec(),
        captured_length: bytes.len() as u64,
        truncated: original_length > bytes.len() as u64,
        layers: Vec::new(),
    };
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
        0x0800 => parse_ipv4(bytes, &mut traffic),
        0x86dd => parse_ipv6(bytes, &mut traffic),
        0x0806 => traffic.protocol = "ARP".to_string(),
        _ => traffic.protocol = "L2".to_string(),
    }
    traffic
}

fn parse_ipv4(bytes: &[u8], traffic: &mut RawTraffic) {
    use crate::model::traffic::{PacketField, ProtocolLayer};
    let offset = 14;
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
    parse_transport(bytes, offset + header_len, protocol, traffic);
}

fn parse_ipv6(bytes: &[u8], traffic: &mut RawTraffic) {
    use crate::model::traffic::{PacketField, ProtocolLayer};
    let offset = 14;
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
        summary,
        offset,
        length: minimum,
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
