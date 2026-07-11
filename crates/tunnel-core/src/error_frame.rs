//! Client-visible error frames for tunnel stream failures.

use bytes::{BufMut, Bytes, BytesMut};

/// Error codes sent back to the mobile client when a stream cannot be opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum FrameErrorCode {
    /// Upstream TCP connect refused.
    ConnectRefused = 0x01,
    /// DNS resolution failed.
    DnsFailed = 0x02,
    /// Operation timed out.
    Timeout = 0x03,
    /// Request blocked by policy.
    PolicyRejected = 0x04,
    /// Per-device stream limit exceeded.
    StreamLimit = 0x05,
    /// Internal gateway error.
    InternalError = 0xFF,
}

impl FrameErrorCode {
    pub fn as_u16(&self) -> u16 {
        *self as u16
    }
}

/// Build the payload of an error frame.
///
/// Layout: code(2) + message_len(2) + message(variable)
pub fn error_frame_payload(code: FrameErrorCode, message: &str) -> Bytes {
    let msg = message.as_bytes();
    let cap = 4 + msg.len();
    let mut buf = BytesMut::with_capacity(cap);
    buf.put_u16(code as u16);
    buf.put_u16(msg.len() as u16);
    buf.extend_from_slice(msg);
    buf.freeze()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Buf;

    #[test]
    fn error_frame_payload_roundtrip() {
        let payload = error_frame_payload(FrameErrorCode::ConnectRefused, "connection refused");
        let mut b = payload.clone();
        let code = b.get_u16();
        let len = b.get_u16() as usize;
        let msg = String::from_utf8_lossy(&b[..len]).to_string();
        assert_eq!(code, FrameErrorCode::ConnectRefused as u16);
        assert_eq!(msg, "connection refused");
    }

    #[test]
    fn frame_error_codes_are_unique() {
        // All non-InternalError codes must be unique
        let codes = [
            FrameErrorCode::ConnectRefused as u16,
            FrameErrorCode::DnsFailed as u16,
            FrameErrorCode::Timeout as u16,
            FrameErrorCode::PolicyRejected as u16,
            FrameErrorCode::StreamLimit as u16,
        ];
        let mut sorted = codes.to_vec();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), codes.len());
    }
}
