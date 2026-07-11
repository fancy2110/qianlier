use bytes::{Buf, BufMut, Bytes, BytesMut};
use serde::{Deserialize, Serialize};

use crate::types::{ConnectionTarget, StreamType};

// ---------------------------------------------------------------------------
// Wire constants
// ---------------------------------------------------------------------------

/// Frame header size in bytes: type(1) + seq(2) + len(2) + reserved(1) = 6
pub const FRAME_HEADER_SIZE: usize = 6;

/// Stream frame header size in bytes: stream_id(2) + flags(1) + reserved(1) = 4
pub const STREAM_FRAME_HEADER_SIZE: usize = 4;

/// Max frame payload length carried in the 16-bit length field.
pub const MAX_FRAME_PAYLOAD: usize = 65535;

// ---------------------------------------------------------------------------
// Frame type
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FrameType {
    Control = 0x00,
    Stream = 0x01,
    Padding = 0x02,
}

impl FrameType {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0x00 => Some(Self::Control),
            0x01 => Some(Self::Stream),
            0x02 => Some(Self::Padding),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Frame header (6 bytes)
// ---------------------------------------------------------------------------

/// On-wire frame header.
///
/// Layout (big-endian):
///
/// ```text
/// ┌──────────┬──────────┬──────────┬──────────┐
/// │ type (1) │ seq  (2) │ len  (2) │ resv (1) │
/// └──────────┴──────────┴──────────┴──────────┘
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHeader {
    pub frame_type: FrameType,
    /// Per-session monotonic sequence number (anti-replay / ordering).
    pub sequence: u16,
    /// Payload length (after decryption).  Max 65535.
    pub payload_length: u16,
}

impl FrameHeader {
    /// Serialise into a 6-byte buffer.
    pub fn encode(&self, buf: &mut BytesMut) {
        buf.put_u8(self.frame_type as u8);
        buf.put_u16(self.sequence);
        buf.put_u16(self.payload_length);
        buf.put_u8(0); // reserved
    }

    /// Deserialise from 6 bytes.
    pub fn decode(src: &mut Bytes) -> Option<Self> {
        if src.remaining() < FRAME_HEADER_SIZE {
            return None;
        }
        let frame_type = FrameType::from_u8(src.get_u8())?;
        let sequence = src.get_u16();
        let payload_length = src.get_u16();
        let _reserved = src.get_u8();
        Some(Self {
            frame_type,
            sequence,
            payload_length,
        })
    }
}

// ---------------------------------------------------------------------------
// Stream flags (bitmask)
// ---------------------------------------------------------------------------

bitflags::bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub struct StreamFlags: u8 {
        const SYN  = 0b0000_0001;
        const DATA = 0b0000_0010;
        const FIN  = 0b0000_0100;
        const RST  = 0b0000_1000;
    }
}

// ---------------------------------------------------------------------------
// Stream frame (carried inside encrypted Frame payload)
// ---------------------------------------------------------------------------

/// Decrypted payload of a [`FrameType::Stream`] frame.
///
/// Layout:
///
/// ```text
/// ┌──────────────┬──────────┬──────────┬─────────────────────┐
/// │ stream_id(2) │ flags(1) │ resv (1) │ payload (variable)  │
/// └──────────────┴──────────┴──────────┴─────────────────────┘
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamFrame {
    pub stream_id: u16,
    pub flags: StreamFlags,
    pub payload: Bytes,
}

impl StreamFrame {
    /// Serialise stream frame into `buf`.
    pub fn encode(&self, buf: &mut BytesMut) {
        buf.put_u16(self.stream_id);
        buf.put_u8(self.flags.bits());
        buf.put_u8(0); // reserved
        buf.extend_from_slice(&self.payload);
    }

    /// Deserialise from buffer.  Returns `None` if truncated.
    pub fn decode(mut src: Bytes) -> Option<Self> {
        if src.remaining() < STREAM_FRAME_HEADER_SIZE {
            return None;
        }
        let stream_id = src.get_u16();
        let flags = StreamFlags::from_bits_truncate(src.get_u8());
        let _reserved = src.get_u8();
        Some(Self {
            stream_id,
            flags,
            payload: src,
        })
    }

    /// Convenience: build a pure DATA frame (no SYN/FIN/RST flags).
    pub fn data(stream_id: u16, payload: impl Into<Bytes>) -> Self {
        Self {
            stream_id,
            flags: StreamFlags::DATA,
            payload: payload.into(),
        }
    }
}

// ---------------------------------------------------------------------------
// Stream Open (SYN payload)
// ---------------------------------------------------------------------------

/// Payload carried in the first DATA chunk of a SYN stream frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamOpen {
    pub stream_type: StreamType,
    pub target: ConnectionTarget,
}

impl StreamOpen {
    /// Encode as JSON bytes (predictable size, human-readable for debugging).
    pub fn encode_to_bytes(&self) -> Result<Bytes, serde_json::Error> {
        let json = serde_json::to_vec(self)?;
        Ok(Bytes::from(json))
    }

    /// Decode from JSON bytes.
    pub fn decode_from_bytes(data: &[u8]) -> Result<Self, serde_json::Error> {
        serde_json::from_slice(data)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_header_roundtrip() {
        let hdr = FrameHeader {
            frame_type: FrameType::Stream,
            sequence: 42,
            payload_length: 1024,
        };
        let mut buf = BytesMut::with_capacity(FRAME_HEADER_SIZE);
        hdr.encode(&mut buf);
        assert_eq!(buf.len(), FRAME_HEADER_SIZE);

        let decoded = FrameHeader::decode(&mut buf.freeze().into()).expect("decode");
        assert_eq!(decoded.frame_type, FrameType::Stream);
        assert_eq!(decoded.sequence, 42);
        assert_eq!(decoded.payload_length, 1024);
    }

    #[test]
    fn frame_header_truncated() {
        let mut bytes = Bytes::from_static(&[0x01, 0x00, 0x2a, 0x04]);
        assert!(FrameHeader::decode(&mut bytes).is_none());
    }

    #[test]
    fn stream_frame_roundtrip() {
        let sf = StreamFrame {
            stream_id: 7,
            flags: StreamFlags::SYN | StreamFlags::DATA,
            payload: Bytes::from_static(b"hello"),
        };
        let mut buf = BytesMut::new();
        sf.encode(&mut buf);

        let decoded = StreamFrame::decode(buf.freeze()).expect("decode");
        assert_eq!(decoded.stream_id, 7);
        assert!(decoded.flags.contains(StreamFlags::SYN));
        assert!(decoded.flags.contains(StreamFlags::DATA));
        assert!(!decoded.flags.contains(StreamFlags::FIN));
        assert_eq!(decoded.payload.as_ref(), b"hello");
    }

    #[test]
    fn stream_open_json_roundtrip() {
        let open = StreamOpen {
            stream_type: StreamType::TcpConnect,
            target: ConnectionTarget {
                host: "example.com".into(),
                port: 443,
            },
        };
        let bytes = open.encode_to_bytes().expect("encode");
        let decoded = StreamOpen::decode_from_bytes(&bytes).expect("decode");
        assert_eq!(decoded, open);
    }

    #[test]
    fn stream_frame_empty_payload() {
        let sf = StreamFrame {
            stream_id: 0,
            flags: StreamFlags::DATA,
            payload: Bytes::new(),
        };
        let mut buf = BytesMut::new();
        sf.encode(&mut buf);
        let decoded = StreamFrame::decode(buf.freeze()).expect("decode");
        assert!(decoded.payload.is_empty());
    }

    #[test]
    fn control_frame_type_roundtrip() {
        for v in [0x00u8, 0x01, 0x02] {
            let ft = FrameType::from_u8(v).expect("valid");
            assert_eq!(ft as u8, v);
        }
        assert!(FrameType::from_u8(0xff).is_none());
    }
}
