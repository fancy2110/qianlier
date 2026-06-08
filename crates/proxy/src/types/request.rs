use std::collections::HashMap;

use super::body::ProxyBody;
use super::version::ProtocolVersion;

/// Protocol-agnostic request (does NOT depend on Hyper)
#[derive(Debug, Clone)]
pub struct ProxyRequest {
    pub method: String,
    pub uri: String,
    pub scheme: Option<String>,
    pub host: Option<String>,
    pub path: String,
    pub query: Option<String>,
    pub headers: HashMap<String, Vec<String>>,
    pub body: Option<ProxyBody>,
    pub version: ProtocolVersion,
    pub is_connect: bool,
}

impl ProxyRequest {
    /// Create a CONNECT-style request
    pub fn connect(host_port: &str) -> Self {
        Self {
            method: "CONNECT".to_string(),
            uri: host_port.to_string(),
            scheme: None,
            host: Some(host_port.to_string()),
            path: String::new(),
            query: None,
            headers: HashMap::new(),
            body: None,
            version: ProtocolVersion::Http11,
            is_connect: true,
        }
    }

    /// Extract host:port from CONNECT target
    pub fn connect_target(&self) -> Option<(&str, u16)> {
        if !self.is_connect {
            return None;
        }
        let parts: Vec<&str> = self.uri.rsplitn(2, ':').collect();
        if parts.len() == 2 {
            let port: u16 = parts[0].parse().unwrap_or(443);
            Some((parts[1], port))
        } else {
            Some((&self.uri, 443))
        }
    }
}
