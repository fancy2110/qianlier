//! WebSocket frame/message model for traffic inspection.
//!
//! Based on RFC 6455 frame format:
//!   [FIN(1)|RSV(3)|Opcode(4)|Mask(1)|PayloadLength(7/7+16/7+64)]
//!   [Masking Key(0/4 bytes)][Payload Data]
//!
//! Uses the `tungstenite` crate (via async-tungstenite dep) for parsing.

use serde::{Deserialize, Serialize};
use std::time::SystemTime;

/// A parsed WebSocket frame ready for UI display.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WsFrame {
    /// Whether this is the final frame in a message.
    pub is_final: bool,
    /// Frame opcode: 1=Text, 2=Binary, 8=Close, 9=Ping, 10=Pong.
    pub opcode: u8,
    /// Human-readable opcode label.
    pub opcode_label: String,
    /// Whether this frame was masked (client→server).
    pub is_masked: bool,
    /// Payload length in bytes.
    pub payload_len: u64,
    /// Decoded payload (unmasked, incomplete if fragmented).
    /// UTF-8 for text frames, base64 for binary frames.
    pub payload_preview: String,
    /// Full payload as bytes (for hex view). Capped at 64KB.
    pub payload_bytes: Vec<u8>,
    /// Direction: true = client→server (sent), false = server→client (received).
    pub from_client: bool,
    /// Capture timestamp.
    pub timestamp: SystemTime,
    /// Frame sequence number within the connection.
    pub sequence: u64,
}

impl WsFrame {
    /// Empty placeholder used when a WebSocket session record has no frame.
    pub fn empty(from_client: bool) -> Self {
        Self {
            is_final: true,
            opcode: 0,
            opcode_label: "Continuation".to_string(),
            is_masked: from_client,
            payload_len: 0,
            payload_preview: String::new(),
            payload_bytes: Vec::new(),
            from_client,
            timestamp: SystemTime::now(),
            sequence: 0,
        }
    }
}

/// A WebSocket connection summary.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WsConnection {
    pub id: String,
    pub host: String,
    pub client_addr: String,
    pub server_addr: String,
    pub start_time: SystemTime,
    pub frames: Vec<WsFrame>,
}

impl WsFrame {
    /// Parse a raw WebSocket frame from bytes.
    /// `from_client` indicates the direction (for masking check per RFC 6455).
    pub fn parse(data: &[u8], from_client: bool, sequence: u64) -> Option<Self> {
        if data.len() < 2 {
            return None;
        }

        let first_byte = data[0];
        let second_byte = data[1];

        let is_final = (first_byte & 0x80) != 0;
        let opcode = first_byte & 0x0F;
        let is_masked = (second_byte & 0x80) != 0;

        // Per RFC 6455 §5.1: client→server frames MUST be masked
        if from_client && !is_masked {
            return None;
        }

        let mut payload_len = (second_byte & 0x7F) as u64;
        let mut header_offset = 2;

        if payload_len == 126 {
            if data.len() < 4 {
                return None;
            }
            payload_len = u16::from_be_bytes([data[2], data[3]]) as u64;
            header_offset = 4;
        } else if payload_len == 127 {
            if data.len() < 10 {
                return None;
            }
            payload_len = u64::from_be_bytes([
                data[2], data[3], data[4], data[5], data[6], data[7], data[8], data[9],
            ]);
            header_offset = 10;
        }

        let mask_offset = header_offset;
        let payload_offset = if is_masked {
            header_offset + 4
        } else {
            header_offset
        };
        let total_frame_len = payload_offset + payload_len as usize;

        if data.len() < total_frame_len {
            return None;
        }

        let mut payload_bytes = data[payload_offset..total_frame_len].to_vec();

        if is_masked {
            let mask = &data[mask_offset..mask_offset + 4];
            for i in 0..payload_bytes.len() {
                payload_bytes[i] ^= mask[i % 4];
            }
        }

        let store_bytes = if payload_bytes.len() > 65536 {
            payload_bytes[..65536].to_vec()
        } else {
            payload_bytes.clone()
        };

        let payload_preview = match opcode {
            1 => String::from_utf8(store_bytes.clone())
                .unwrap_or_else(|_| "[binary in text frame]".to_string()),
            2 => format!("[binary frame, {} bytes]", payload_len),
            8 => format!("[close frame, {} bytes]", payload_len),
            9 => format!("[ping frame, {} bytes]", payload_len),
            10 => format!("[pong frame, {} bytes]", payload_len),
            _ => format!("[opcode {}, {} bytes]", opcode, payload_len),
        };

        let opcode_label = match opcode {
            1 => "Text",
            2 => "Binary",
            8 => "Close",
            9 => "Ping",
            10 => "Pong",
            _ => "Unknown",
        };

        Some(WsFrame {
            is_final,
            opcode,
            opcode_label: opcode_label.to_string(),
            is_masked,
            payload_len,
            payload_preview,
            payload_bytes: store_bytes,
            from_client,
            timestamp: SystemTime::now(),
            sequence,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_text_frame_unmasked() {
        let frame = b"\x81\x05Hello";
        let parsed = WsFrame::parse(frame, false, 1).unwrap();
        assert!(parsed.is_final);
        assert_eq!(parsed.opcode, 1);
        assert!(!parsed.is_masked);
        assert_eq!(parsed.payload_len, 5);
        assert_eq!(parsed.payload_bytes, b"Hello");
    }

    #[test]
    fn test_parse_text_frame_masked() {
        // Mask key: 0x37FA213D → masked "Hello" = 0x7F9F4D5158
        let frame = b"\x81\x85\x37\xFA\x21\x3D\x7F\x9F\x4D\x51\x58";
        let parsed = WsFrame::parse(frame, true, 1).unwrap();
        assert!(parsed.is_masked);
        assert_eq!(parsed.payload_bytes, b"Hello");
    }

    #[test]
    fn test_parse_binary_frame() {
        let frame = b"\x82\x03\x01\x02\x03";
        let parsed = WsFrame::parse(frame, false, 2).unwrap();
        assert_eq!(parsed.opcode, 2);
        assert_eq!(parsed.payload_bytes, &[0x01, 0x02, 0x03]);
    }

    #[test]
    fn test_parse_control_frames() {
        assert_eq!(WsFrame::parse(b"\x89\x00", false, 3).unwrap().opcode, 9);
        assert_eq!(WsFrame::parse(b"\x8A\x00", false, 4).unwrap().opcode, 10);
        assert_eq!(WsFrame::parse(b"\x88\x00", false, 5).unwrap().opcode, 8);
    }

    #[test]
    fn test_client_frame_must_be_masked() {
        assert!(WsFrame::parse(b"\x81\x05Hello", true, 1).is_none());
    }

    #[test]
    fn test_truncated_frame() {
        assert!(WsFrame::parse(b"\x81\x10abc", false, 1).is_none());
    }

    #[test]
    fn test_extended_payload_16bit() {
        let mut frame = vec![0x82, 126, 0x00, 0xC8];
        frame.extend(vec![0u8; 200]);
        let parsed = WsFrame::parse(&frame, false, 7).unwrap();
        assert_eq!(parsed.payload_len, 200);
    }

    #[test]
    fn test_fragmented_frame() {
        let parsed = WsFrame::parse(b"\x01\x03abc", false, 6).unwrap();
        assert!(!parsed.is_final);
    }
}
