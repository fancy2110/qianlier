//! Desktop gateway for Qianlier mobile-to-desktop tunnel connections.
//!
//! # Architecture
//!
//! ```text
//! Mobile Client                        Desktop Gateway
//! ┌──────────┐    TLS/Noise     ┌───────────────────┐
//! │ TUN  IP  │─── encrypted ──→│   TunnelAcceptor   │
//! │ packets  │    frames        │   (TcpListener)    │
//! └──────────┘                  └────────┬──────────┘
//!                                        │
//!                              ┌─────────┴──────────┐
//!                              │  SessionManager    │
//!                              │  (stream routing)  │
//!                              └──┬───────┬──────┬──┘
//!                                 │       │      │
//!                          ┌──────┘  ┌────┘  ┌───┘
//!                          ▼         ▼       ▼
//!                     TCP Relay  UDP Relay  DNS Proxy
//!                          │         │       │
//!                          └────┬────┴───────┘
//!                               ▼
//!                     ┌─────────────────┐
//!                     │ Transparent      │
//!                     │   Ingress        │
//!                     │ (protocol detect)│
//!                     └────────┬────────┘
//!                              │
//!              ┌───────────────┼───────────────┐
//!              ▼               ▼               ▼
//!        HTTP MITM      TLS Passthrough    Raw TCP
//!      (proxy handler)  (relay)           (relay)
//! ```

pub mod acceptor;
pub mod dns_proxy;
pub mod ingress;
pub mod proxy_adapter;
mod record_channel;
pub use record_channel::{QueuedTunnelRecord, TunnelRecordSendError, TunnelRecordSender};
pub mod session_manager;
pub mod socks5;
pub(crate) mod sync;

pub use acceptor::TunnelAcceptor;
pub use dns_proxy::{DnsCache, DnsProxy};
pub use ingress::{ProtocolHint, TransparentIngress};
pub use proxy_adapter::ProxyIngressAdapter;
pub use session_manager::{DeviceInfo, PairingSession, SessionInfo, SessionManager};
pub use socks5::{
    SocksAddress, SocksCommand, SocksError, SocksRequest, build_greeting, build_response,
    failure_response, parse_method_response, parse_request, success_response,
};
#[cfg(feature = "test-support")]
pub mod test_guard;
