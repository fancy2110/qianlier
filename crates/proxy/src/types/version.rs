/// Protocol version for proxy-agnostic representation
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolVersion {
    Http10,
    Http11,
    Http2,
    Http3,
    Unknown(String),
}

impl std::fmt::Display for ProtocolVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Http10 => write!(f, "HTTP/1.0"),
            Self::Http11 => write!(f, "HTTP/1.1"),
            Self::Http2 => write!(f, "HTTP/2.0"),
            Self::Http3 => write!(f, "HTTP/3.0"),
            Self::Unknown(s) => write!(f, "{}", s),
        }
    }
}

impl Default for ProtocolVersion {
    fn default() -> Self {
        Self::Http11
    }
}
