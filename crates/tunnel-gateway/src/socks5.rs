//! SOCKS5 protocol parser for tunneled mobile traffic.
//!
//! Mobile clients can send SOCKS5-encoded streams through the tunnel.
//! The desktop gateway decodes the SOCKS5 handshake and proxies the
//! connection to the requested destination.
//!
//! P0: minimal SOCKS5 handshake parser (CONNECT only).
//! P1: UDP ASSOCIATE, BIND, authentication, IPv6.

use std::fmt;
use thiserror::Error;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, Error)]
pub enum SocksError {
    #[error("unsupported SOCKS version: {0}")]
    UnsupportedVersion(u8),
    #[error("unsupported command: {0}")]
    UnsupportedCommand(u8),
    #[error("unsupported address type: {0}")]
    UnsupportedAddressType(u8),
    #[error("truncated message")]
    Truncated,
    #[error("invalid message: {0}")]
    Invalid(String),
}

// ---------------------------------------------------------------------------
// SOCKS5 address
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SocksAddress {
    Ipv4([u8; 4]),
    Domain(String),
    Ipv6([u8; 16]),
}

impl fmt::Display for SocksAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ipv4(octets) => {
                write!(f, "{}.{}.{}.{}", octets[0], octets[1], octets[2], octets[3])
            }
            Self::Domain(d) => f.write_str(d),
            Self::Ipv6(octets) => {
                let groups: Vec<String> = octets
                    .chunks(2)
                    .map(|c| format!("{:02x}{:02x}", c[0], c[1]))
                    .collect();
                write!(f, "{}", groups.join(":"))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// SOCKS5 request (CONNECT)
// ---------------------------------------------------------------------------

/// Parsed SOCKS5 CONNECT request.
#[derive(Debug, Clone)]
pub struct SocksRequest {
    pub command: SocksCommand,
    pub address: SocksAddress,
    pub port: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocksCommand {
    Connect = 0x01,
    Bind = 0x02,
    UdpAssociate = 0x03,
}

// ---------------------------------------------------------------------------
// Handshake: no-auth
// ---------------------------------------------------------------------------

/// Build the initial greeting: `[0x05, 0x01, 0x00]` (SOCKS5, 1 method, no auth).
pub fn build_greeting() -> Vec<u8> {
    vec![0x05, 0x01, 0x00]
}

/// Parse the server's method selection response: `[0x05, method]`.
pub fn parse_method_response(data: &[u8]) -> Result<u8, SocksError> {
    if data.len() < 2 {
        return Err(SocksError::Truncated);
    }
    if data[0] != 0x05 {
        return Err(SocksError::UnsupportedVersion(data[0]));
    }
    Ok(data[1])
}

// ---------------------------------------------------------------------------
// Request parsing
// ---------------------------------------------------------------------------

/// Parse a SOCKS5 CONNECT request.
///
/// Wire format:
/// ```text
/// +----+-----+-------+------+----------+----------+
/// |VER | CMD |  RSV  | ATYP | DST.ADDR | DST.PORT |
/// +----+-----+-------+------+----------+----------+
/// | 1  |  1  | X'00' |  1   | Variable |    2     |
/// +----+-----+-------+------+----------+----------+
/// ```
pub fn parse_request(data: &[u8]) -> Result<SocksRequest, SocksError> {
    if data.len() < 4 {
        return Err(SocksError::Truncated);
    }
    if data[0] != 0x05 {
        return Err(SocksError::UnsupportedVersion(data[0]));
    }

    let cmd = match data[1] {
        0x01 => SocksCommand::Connect,
        0x02 => SocksCommand::Bind,
        0x03 => SocksCommand::UdpAssociate,
        other => return Err(SocksError::UnsupportedCommand(other)),
    };

    // Skip VER(1) + CMD(1) + RSV(1) = 3 bytes, then ATYP at index 3
    let atyp = data[3];
    let mut offset = 4usize;

    let address = match atyp {
        0x01 => {
            // IPv4: 4 bytes
            if data.len() < offset + 4 {
                return Err(SocksError::Truncated);
            }
            let mut octets = [0u8; 4];
            octets.copy_from_slice(&data[offset..offset + 4]);
            offset += 4;
            SocksAddress::Ipv4(octets)
        }
        0x03 => {
            // Domain name: 1 byte length + name
            if data.len() <= offset {
                return Err(SocksError::Truncated);
            }
            let len = data[offset] as usize;
            offset += 1;
            if data.len() < offset + len {
                return Err(SocksError::Truncated);
            }
            let domain = String::from_utf8_lossy(&data[offset..offset + len]).to_string();
            offset += len;
            SocksAddress::Domain(domain)
        }
        0x04 => {
            // IPv6: 16 bytes
            if data.len() < offset + 16 {
                return Err(SocksError::Truncated);
            }
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&data[offset..offset + 16]);
            offset += 16;
            SocksAddress::Ipv6(octets)
        }
        _ => return Err(SocksError::UnsupportedAddressType(atyp)),
    };

    // Port: 2 bytes
    if data.len() < offset + 2 {
        return Err(SocksError::Truncated);
    }
    let port = u16::from_be_bytes([data[offset], data[offset + 1]]);

    Ok(SocksRequest {
        command: cmd,
        address,
        port,
    })
}

// ---------------------------------------------------------------------------
// Response building
// ---------------------------------------------------------------------------

/// Build a SOCKS5 response.
///
/// `reply` is the reply field (0x00 = succeeded).
pub fn build_response(reply: u8, bind_addr: &SocksAddress, bind_port: u16) -> Vec<u8> {
    let mut buf = vec![0x05, reply, 0x00]; // VER, REP, RSV
    match bind_addr {
        SocksAddress::Ipv4(octets) => {
            buf.push(0x01);
            buf.extend_from_slice(octets);
        }
        SocksAddress::Domain(d) => {
            buf.push(0x03);
            buf.push(d.len() as u8);
            buf.extend_from_slice(d.as_bytes());
        }
        SocksAddress::Ipv6(octets) => {
            buf.push(0x04);
            buf.extend_from_slice(octets);
        }
    }
    buf.extend_from_slice(&bind_port.to_be_bytes());
    buf
}

/// Build a success response (REP = 0x00).
pub fn success_response(bind_addr: &SocksAddress, bind_port: u16) -> Vec<u8> {
    build_response(0x00, bind_addr, bind_port)
}

/// Build a generic failure response (REP = 0x01).
pub fn failure_response() -> Vec<u8> {
    vec![0x05, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ipv4_connect_request() {
        // CONNECT 93.184.216.34:443
        let data = &[
            0x05, // VER
            0x01, // CMD = CONNECT
            0x00, // RSV
            0x01, // ATYP = IPv4
            93, 184, 216, 34, // DST.ADDR
            0x01, 0xbb, // DST.PORT = 443
        ];
        let req = parse_request(data).unwrap();
        assert_eq!(req.command, SocksCommand::Connect);
        assert_eq!(req.address, SocksAddress::Ipv4([93, 184, 216, 34]));
        assert_eq!(req.port, 443);
    }

    #[test]
    fn parse_domain_connect_request() {
        // CONNECT example.com:80
        let data = &[
            0x05, // VER
            0x01, // CMD = CONNECT
            0x00, // RSV
            0x03, // ATYP = Domain
            0x0b, // len = 11
            b'e', b'x', b'a', b'm', b'p', b'l', b'e', b'.', b'c', b'o', b'm', 0x00,
            0x50, // DST.PORT = 80
        ];
        let req = parse_request(data).unwrap();
        assert_eq!(req.command, SocksCommand::Connect);
        assert_eq!(req.address, SocksAddress::Domain("example.com".into()));
        assert_eq!(req.port, 80);
    }

    #[test]
    fn parse_ipv6_connect_request() {
        // CONNECT [::1]:8080
        let data = &[
            0x05, // VER
            0x01, // CMD = CONNECT
            0x00, // RSV
            0x04, // ATYP = IPv6
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0x1f, 0x90, // DST.PORT = 8080
        ];
        let req = parse_request(data).unwrap();
        assert_eq!(req.command, SocksCommand::Connect);
        assert_eq!(
            req.address,
            SocksAddress::Ipv6([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1])
        );
        assert_eq!(req.port, 8080);
    }

    #[test]
    fn unsupported_command_returns_error() {
        let data = &[0x05, 0xff, 0x00, 0x01, 0x7f, 0x00, 0x00, 0x01, 0x00, 0x50];
        let result = parse_request(data);
        assert!(result.is_err());
    }

    #[test]
    fn success_response_format() {
        let addr = SocksAddress::Ipv4([0, 0, 0, 0]);
        let resp = success_response(&addr, 0);
        assert_eq!(resp.len(), 10);
        assert_eq!(resp[0], 0x05);
        assert_eq!(resp[1], 0x00); // success
    }

    #[test]
    fn failure_response_format() {
        let resp = failure_response();
        assert_eq!(resp[0], 0x05);
        assert_eq!(resp[1], 0x01); // general failure
    }

    #[test]
    fn greeting_build() {
        let g = build_greeting();
        assert_eq!(g, vec![0x05, 0x01, 0x00]);
    }

    #[test]
    fn method_response_ok() {
        assert_eq!(parse_method_response(&[0x05, 0x00]).unwrap(), 0x00);
    }

    #[test]
    fn method_response_invalid_version() {
        assert!(parse_method_response(&[0x04, 0x00]).is_err());
    }

    #[test]
    fn truncated_request() {
        assert!(parse_request(&[0x05, 0x01]).is_err());
    }
}
