use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Connection target
// ---------------------------------------------------------------------------

/// Destination the mobile client wants to reach.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ConnectionTarget {
    pub host: String,
    pub port: u16,
}

// ---------------------------------------------------------------------------
// Stream type (what kind of traffic this stream carries)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StreamType {
    /// TCP connection (e.g. HTTP, HTTPS, raw TCP).
    TcpConnect,
    /// UDP associate (datagram relay).
    UdpAssociate,
    /// DNS query proxy.
    DnsQuery,
}

// ---------------------------------------------------------------------------
// Device identity
// ---------------------------------------------------------------------------

/// Stable device identifier (Ed25519 public key SHA-256 fingerprint, hex).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DeviceId(pub String);

impl DeviceId {
    pub fn from_public_key_bytes(pk: &[u8]) -> Self {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(pk);
        let digest = hasher.finalize();
        Self(hex::encode(digest))
    }
}

impl std::fmt::Display for DeviceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

// ---------------------------------------------------------------------------
// Device platform
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DevicePlatform {
    #[serde(rename = "android")]
    Android,
    #[serde(rename = "ios")]
    Ios,
    #[serde(rename = "desktop")]
    Desktop,
}

// ---------------------------------------------------------------------------
// Tunnel transport type
// ---------------------------------------------------------------------------

/// How the tunnel reaches the desktop gateway.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TunnelType {
    #[serde(rename = "lan_direct")]
    LanDirect,
    #[serde(rename = "existing_vpn")]
    ExistingVpn,
    #[serde(rename = "reverse_tunnel")]
    ReverseTunnel,
    #[serde(rename = "usb_bridge")]
    UsbBridge,
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_id_from_pubkey_is_deterministic() {
        let pk = b"test-public-key-material-32b!!";
        let id1 = DeviceId::from_public_key_bytes(pk);
        let id2 = DeviceId::from_public_key_bytes(pk);
        assert_eq!(id1, id2);
    }

    #[test]
    fn device_id_different_keys() {
        let id1 = DeviceId::from_public_key_bytes(b"aaa");
        let id2 = DeviceId::from_public_key_bytes(b"bbb");
        assert_ne!(id1, id2);
    }

    #[test]
    fn connection_target_serde_roundtrip() {
        let target = ConnectionTarget {
            host: "example.com".into(),
            port: 443,
        };
        let json = serde_json::to_string(&target).unwrap();
        let decoded: ConnectionTarget = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, target);
    }
}
