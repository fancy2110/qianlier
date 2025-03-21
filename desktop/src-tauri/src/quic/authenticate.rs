use std::net::SocketAddr;

use anyhow::{bail, Context, Result};
use tracing::{info, warn};

use crate::{
    connection::{TcpTunnelOutInfo, TunnelType, Upstream, UpstreamType},
    tunnel::TunnelMessage,
};

use super::{config::Config, Server};

impl Server {
    /// authenticate the connection
    pub(crate) async fn authenticate_connection(
        config: &Config,
        conn: quinn::Connection,
    ) -> Result<TunnelType> {
        let remote_addr = &conn.remote_address();

        info!("authenticating connection, addr:{remote_addr}");
        let (mut quic_send, mut quic_recv) = conn
            .accept_bi()
            .await
            .context(format!("login request not received in time: {remote_addr}"))?;

        info!("received bi_stream request: {remote_addr}");
        let tunnel_type;
        match TunnelMessage::recv(&mut quic_recv).await? {
            TunnelMessage::ReqTcpOutLogin(login_info) => {
                info!("received ReqTcpOutLogin request: {remote_addr}");

                if let Some(password) = &config.password {
                    Self::check_password(password.as_str(), login_info.password.as_str())?;
                }

                let upstream_addr = Self::obtain_upstream_addr(
                    false,
                    UpstreamType::Tcp,
                    &login_info.upstream,
                    &config.default_tcp_upstream,
                )?;

                TunnelMessage::send(&mut quic_send, &TunnelMessage::RespSuccess).await?;

                tunnel_type = TunnelType::TcpOut(TcpTunnelOutInfo {
                    conn,
                    upstream_addr,
                });
                info!("sent response for ReqTcpOutLogin request: {remote_addr}");
            }
            TunnelMessage::ReqTcpInLogin(login_info) => todo!(),
            TunnelMessage::ReqUdpInLogin(login_info) => todo!(),
            TunnelMessage::ReqUdpOutLogin(login_info) => todo!(),
            TunnelMessage::ReqUdpStart(udp_local_addr) => todo!(),
            TunnelMessage::RespFailure(_) => todo!(),
            TunnelMessage::RespSuccess => todo!(),
        }

        Ok(tunnel_type)
    }

    fn obtain_upstream_addr(
        is_tunnel_in: bool,
        upstream_type: UpstreamType,
        upstream: &Upstream,
        default_upstream: &Option<SocketAddr>,
    ) -> Result<SocketAddr> {
        Ok(match upstream {
            Upstream::PeerDefault => {
                if is_tunnel_in {
                    info!("explicit port is required to start TunnelIn mode tunneling");
                }

                if default_upstream.is_none() {
                    info!(
                        "explicit {upstream_type} upstream address must be specified when logging in because there's no default upstream specified for the server"
                    );
                }

                default_upstream.unwrap()
            }

            Upstream::ClientSpecified(addr) => {
                if is_tunnel_in && !addr.ip().is_unspecified() && !addr.ip().is_loopback() {
                    info!(
                        "only loopback or unspecified IP is allowed for TunnelIn mode tunelling: {addr:?}, or simply specify a port without the IP part"
                    );
                }

                *addr
            }
        })
    }

    fn check_password(password1: &str, password2: &str) -> Result<()> {
        if password1 != password2 {
            bail!("passwords don't match!")
        }
        Ok(())
    }
}
