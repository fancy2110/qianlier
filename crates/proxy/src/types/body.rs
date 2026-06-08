use std::task::{Context, Poll};

/// Stream-based body for streaming scenarios
pub trait BodyStream: Send + Unpin {
    fn poll_next(&mut self, cx: &mut Context<'_>) -> Poll<Option<crate::ProxyResult<Vec<u8>>>>;
}

/// Unified body content representation (replaces BodyContent in record.rs)
pub enum ProxyBody {
    Text(String),
    Binary(Vec<u8>),
    Base64(String),
    Stream(Box<dyn BodyStream>),
    Empty,
}

impl std::fmt::Debug for ProxyBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text(s) => f.debug_tuple("Text").field(s).finish(),
            Self::Binary(b) => f.debug_tuple("Binary").field(&b.len()).finish(),
            Self::Base64(s) => f.debug_tuple("Base64").field(&s.len()).finish(),
            Self::Stream(_) => f.debug_tuple("Stream").field(&"<opaque>").finish(),
            Self::Empty => write!(f, "Empty"),
        }
    }
}

impl Clone for ProxyBody {
    fn clone(&self) -> Self {
        match self {
            Self::Text(s) => Self::Text(s.clone()),
            Self::Binary(b) => Self::Binary(b.clone()),
            Self::Base64(s) => Self::Base64(s.clone()),
            Self::Stream(_) => Self::Empty,
            Self::Empty => Self::Empty,
        }
    }
}

impl ProxyBody {
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }

    pub fn size(&self) -> usize {
        match self {
            Self::Text(s) => s.len(),
            Self::Binary(b) => b.len(),
            Self::Base64(s) => s.len(),
            Self::Empty => 0,
            Self::Stream(_) => 0, // stream size is unknown
        }
    }

    /// Try to get as text, returns None for stream types
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(s) => Some(s),
            _ => None,
        }
    }

    /// Try to get as bytes, returns None for stream types
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Binary(b) => Some(b),
            Self::Text(s) => Some(s.as_bytes()),
            _ => None,
        }
    }
}
