//! Shared tunnel protocol types for Qianlier mobile-to-desktop bridge.
//!
//! This crate has no platform or proxy dependencies.
//! It defines the wire format, session model, device identity, and
//! stream types used by both `tunnel-gateway` (desktop) and the
//! mobile client (Android/iOS, via Kotlin/Swift re-implementations).

pub mod framing;
pub mod session;
pub mod types;

pub use framing::{FrameHeader, FrameType, StreamFlags, StreamFrame, StreamOpen};
pub use session::{SessionId, SessionState, StreamState, TunnelSession};
pub use types::{ConnectionTarget, DeviceId, DevicePlatform, StreamType, TunnelType};
