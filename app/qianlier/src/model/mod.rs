use std::fmt;

/// Session type
/// describes all information about a specific connection protocol
#[derive(Debug, Clone)]
pub enum Session {
    Http { title: String },
    Tcp,
    Udp,
}

impl Session {
    pub fn title(&self) -> &str {
        match self {
            Session::Http { title } => title.as_str(),
            Session::Tcp => "TCP",
            Session::Udp => "UDP",
        }
    }

    pub fn protocol_name(&self) -> &str {
        match self {
            Session::Http { .. } => "HTTP",
            Session::Tcp => "TCP",
            Session::Udp => "UDP",
        }
    }
}

impl fmt::Display for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Session::Http { title } => write!(f, "[HTTP] {}", title),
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
