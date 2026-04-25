use std::fmt;

use proxy::TrafficRecord;

pub mod session_store;

/// Session type
/// describes all information about a specific connection protocol
#[derive(Debug, Clone)]
pub enum Session {
    Http { title: String },
    Traffic(TrafficRecord),
    Tcp,
    Udp,
}

impl Session {
    pub fn title(&self) -> &str {
        match self {
            Session::Http { title } => title.as_str(),
            Session::Traffic(record) => record
                .request
                .host
                .as_deref()
                .unwrap_or(&record.request.path),
            Session::Tcp => "TCP",
            Session::Udp => "UDP",
        }
    }

    pub fn protocol_name(&self) -> &str {
        match self {
            Session::Http { .. } => "HTTP",
            Session::Traffic(record) => {
                if record.metadata.tls_enabled {
                    "HTTPS"
                } else {
                    "HTTP"
                }
            }
            Session::Tcp => "TCP",
            Session::Udp => "UDP",
        }
    }

    pub fn traffic_record(&self) -> Option<&TrafficRecord> {
        match self {
            Session::Traffic(record) => Some(record),
            _ => None,
        }
    }

    pub fn status_code(&self) -> Option<u16> {
        match self {
            Session::Traffic(record) => record.response.as_ref().map(|r| r.status_code),
            _ => None,
        }
    }

    pub fn method(&self) -> &str {
        match self {
            Session::Traffic(record) => &record.request.method,
            Session::Http { .. } => "GET",
            _ => "",
        }
    }

    pub fn path(&self) -> &str {
        match self {
            Session::Traffic(record) => &record.request.path,
            _ => "",
        }
    }

    pub fn duration_ms(&self) -> Option<u64> {
        match self {
            Session::Traffic(record) => record.timing.total_duration_ms,
            _ => None,
        }
    }
}

impl fmt::Display for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Session::Http { title } => write!(f, "[HTTP] {}", title),
            Session::Traffic(record) => {
                let status = record
                    .response
                    .as_ref()
                    .map(|r| r.status_code.to_string())
                    .unwrap_or_else(|| "...".to_string());
                write!(
                    f,
                    "[{}] {} {} → {}",
                    if record.metadata.tls_enabled {
                        "HTTPS"
                    } else {
                        "HTTP"
                    },
                    record.request.method,
                    record.request.host.as_deref().unwrap_or("unknown"),
                    status,
                )
            }
            Session::Tcp => write!(f, "[TCP]"),
            Session::Udp => write!(f, "[UDP]"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Host {
    pub ip: String,
    pub port: u16,
}
