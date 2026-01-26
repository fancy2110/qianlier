use crate::error::ProxyError;
use bytes::Bytes;
use futures::channel::mpsc::UnboundedReceiver;
use http_body_util::{BodyExt, Empty, Full, StreamBody, combinators};
use hyper::body::{Body, Frame, Incoming};
use std::pin::Pin;
use std::task::{Context, Poll};

pub type BoxBody = combinators::BoxBody<Bytes, hyper::Error>;

#[allow(dead_code)]
pub(crate) fn empty() -> BoxBody {
    Empty::<Bytes>::new()
        .map_err(|never| match never {})
        .boxed()
}

pub fn full(body: Bytes) -> BoxBody {
    Full::new(body).map_err(|never| match never {}).boxed()
}

pub fn full_from_string(s: String) -> BoxBody {
    full(Bytes::from(s))
}

pub fn full_from_static(s: &'static str) -> BoxBody {
    full(Bytes::from(s))
}

pub enum RequestBody {
    Incoming(Incoming),
    Boxed(BoxBody),
    Empty,
}

impl RequestBody {
    pub fn incoming(body: Incoming) -> Self {
        Self::Incoming(body)
    }

    pub fn boxed(body: BoxBody) -> Self {
        Self::Boxed(body)
    }

    pub fn empty() -> Self {
        Self::Empty
    }
}

impl Body for RequestBody {
    type Data = Bytes;
    type Error = ProxyError;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        match self.get_mut() {
            RequestBody::Incoming(incoming) => Pin::new(incoming)
                .poll_frame(cx)
                .map_err(ProxyError::HyperBodyError),
            RequestBody::Boxed(boxed) => Pin::new(boxed)
                .poll_frame(cx)
                .map_err(ProxyError::HyperBodyError),
            RequestBody::Empty => Poll::Ready(None),
        }
    }

    fn is_end_stream(&self) -> bool {
        match self {
            RequestBody::Incoming(incoming) => incoming.is_end_stream(),
            RequestBody::Boxed(boxed) => boxed.is_end_stream(),
            RequestBody::Empty => true,
        }
    }

    fn size_hint(&self) -> hyper::body::SizeHint {
        match self {
            RequestBody::Incoming(incoming) => incoming.size_hint(),
            RequestBody::Boxed(boxed) => boxed.size_hint(),
            RequestBody::Empty => hyper::body::SizeHint::with_exact(0),
        }
    }
}

impl Default for RequestBody {
    fn default() -> Self {
        Self::Empty
    }
}

impl From<Incoming> for RequestBody {
    fn from(body: Incoming) -> Self {
        Self::Incoming(body)
    }
}

impl From<BoxBody> for RequestBody {
    fn from(body: BoxBody) -> Self {
        Self::Boxed(body)
    }
}

impl From<String> for RequestBody {
    fn from(s: String) -> Self {
        Self::Boxed(full_from_string(s))
    }
}

impl From<&'static str> for RequestBody {
    fn from(s: &'static str) -> Self {
        Self::Boxed(full_from_static(s))
    }
}

impl From<Bytes> for RequestBody {
    fn from(bytes: Bytes) -> Self {
        Self::Boxed(full(bytes))
    }
}

impl From<Vec<u8>> for RequestBody {
    fn from(vec: Vec<u8>) -> Self {
        Self::Boxed(full(Bytes::from(vec)))
    }
}

pub type UnboundedStreamBody = StreamBody<UnboundedReceiver<Result<Frame<Bytes>, hyper::Error>>>;

pub enum ResponseBody {
    Incoming(Incoming),
    Boxed(BoxBody),
    Streamed(UnboundedStreamBody),
    Empty,
}

impl ResponseBody {
    pub fn incoming(body: Incoming) -> Self {
        Self::Incoming(body)
    }

    pub fn boxed(body: BoxBody) -> Self {
        Self::Boxed(body)
    }

    pub fn streamed(body: UnboundedStreamBody) -> Self {
        Self::Streamed(body)
    }

    pub fn empty() -> Self {
        Self::Empty
    }

    pub fn from_string(s: String) -> Self {
        Self::Boxed(full_from_string(s))
    }

    pub fn from_static(s: &'static str) -> Self {
        Self::Boxed(full_from_static(s))
    }

    pub fn from_bytes(bytes: Bytes) -> Self {
        Self::Boxed(full(bytes))
    }
}

impl Body for ResponseBody {
    type Data = Bytes;
    type Error = ProxyError;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        match self.get_mut() {
            ResponseBody::Incoming(incoming) => Pin::new(incoming)
                .poll_frame(cx)
                .map_err(ProxyError::HyperBodyError),
            ResponseBody::Boxed(boxed) => Pin::new(boxed)
                .poll_frame(cx)
                .map_err(ProxyError::HyperBodyError),
            ResponseBody::Streamed(streamed) => Pin::new(streamed)
                .poll_frame(cx)
                .map_err(ProxyError::HyperBodyError),
            ResponseBody::Empty => Poll::Ready(None),
        }
    }

    fn is_end_stream(&self) -> bool {
        match self {
            ResponseBody::Incoming(incoming) => incoming.is_end_stream(),
            ResponseBody::Boxed(boxed) => boxed.is_end_stream(),
            ResponseBody::Streamed(streamed) => streamed.is_end_stream(),
            ResponseBody::Empty => true,
        }
    }

    fn size_hint(&self) -> hyper::body::SizeHint {
        match self {
            ResponseBody::Incoming(incoming) => incoming.size_hint(),
            ResponseBody::Boxed(boxed) => boxed.size_hint(),
            ResponseBody::Streamed(streamed) => streamed.size_hint(),
            ResponseBody::Empty => hyper::body::SizeHint::with_exact(0),
        }
    }
}

impl Default for ResponseBody {
    fn default() -> Self {
        Self::Empty
    }
}

impl From<Incoming> for ResponseBody {
    fn from(body: Incoming) -> Self {
        Self::Incoming(body)
    }
}

impl From<BoxBody> for ResponseBody {
    fn from(body: BoxBody) -> Self {
        Self::Boxed(body)
    }
}

impl From<String> for ResponseBody {
    fn from(s: String) -> Self {
        Self::from_string(s)
    }
}

impl From<&'static str> for ResponseBody {
    fn from(s: &'static str) -> Self {
        Self::from_static(s)
    }
}

impl From<Bytes> for ResponseBody {
    fn from(bytes: Bytes) -> Self {
        Self::from_bytes(bytes)
    }
}

impl From<Vec<u8>> for ResponseBody {
    fn from(vec: Vec<u8>) -> Self {
        Self::from_bytes(Bytes::from(vec))
    }
}

pub struct CapturedBody {
    pub data: Vec<u8>,
    pub truncated: bool,
}

impl CapturedBody {
    pub fn new(data: Vec<u8>, truncated: bool) -> Self {
        Self { data, truncated }
    }

    pub fn empty() -> Self {
        Self {
            data: Vec::new(),
            truncated: false,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.data
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.data
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_request_body_from_string() {
        let body: RequestBody = "test".into();
        assert!(!body.is_end_stream() || matches!(body, RequestBody::Boxed(_)));
    }

    #[test]
    fn test_response_body_from_string() {
        let body: ResponseBody = "test".into();
        assert!(!body.is_end_stream() || matches!(body, ResponseBody::Boxed(_)));
    }

    #[test]
    fn test_empty_bodies() {
        let req_body = RequestBody::empty();
        assert!(req_body.is_end_stream());

        let res_body = ResponseBody::empty();
        assert!(res_body.is_end_stream());
    }

    #[test]
    fn test_captured_body() {
        let captured = CapturedBody::new(vec![1, 2, 3], false);
        assert_eq!(captured.len(), 3);
        assert!(!captured.truncated);
        assert!(!captured.is_empty());
    }
}
