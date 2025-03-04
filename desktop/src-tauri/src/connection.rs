use std::{fmt::Display, net::SocketAddr};

use serde::{Deserialize, Serialize};

use crate::{tcp::TcpServer, udp::UdpServer};

pub enum UpstreamType {
    Tcp,
    Udp,
}

impl Display for UpstreamType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Tcp => write!(f, "tcp"),
            Self::Udp => write!(f, "udp"),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum Upstream {
    PeerDefault,
    ClientSpecified(SocketAddr),
}

#[derive(Debug)]
pub struct TcpTunnelOutInfo {
    pub(crate) conn: quinn::Connection,
    pub(crate) upstream_addr: SocketAddr,
}

#[derive(Debug)]
pub struct TcpTunnelInInfo {
    pub(crate) conn: quinn::Connection,
    pub(crate) tcp_server: TcpServer,
}

#[derive(Debug)]
pub struct UdpTunnelOutInfo {
    pub(crate) conn: quinn::Connection,
    pub(crate) upstream_addr: SocketAddr,
}

#[derive(Debug)]
pub struct UdpTunnelInInfo {
    pub(crate) conn: quinn::Connection,
    pub(crate) udp_server: UdpServer,
}

#[derive(Debug)]
pub enum TunnelType {
    TcpOut(TcpTunnelOutInfo),
    TcpIn(TcpTunnelInInfo),
    UdpOut(UdpTunnelOutInfo),
    UdpIn(UdpTunnelInInfo),
}
