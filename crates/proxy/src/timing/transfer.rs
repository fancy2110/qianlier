use super::*;
use crate::{
    ForwardRequest, HttpsForwarder, ProxyResult, RequestBody, ResponseBody, TrafficRecord,
};
use bytes::Bytes;
use http::{Request, Response};
use http_body_util::BodyExt;
use hyper::body::{Body, Frame};
use std::{
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
};
use tokio::sync::mpsc::UnboundedSender;

type Completion = (TrafficRecord, UnboundedSender<TrafficRecord>);
#[derive(Default)]
struct Count {
    bytes: u64,
    begin: Option<u64>,
    end: Option<u64>,
    failed: bool,
    dropped: bool,
    terminal: Option<Completion>,
}
impl Count {
    fn apply(&self, n: &mut NetworkTiming) {
        if self.failed {
            n.failure = Some(Failure::Download);
        }
        if let Some(end) = self.end {
            n.download_bytes = Some(self.bytes);
            if let Some(start) = self.begin
                && self.bytes > 0
            {
                n.download = Some(Span { start, end });
            }
        }
    }
}
struct Meter<B> {
    inner: B,
    count: Arc<Mutex<Count>>,
    origin: Instant,
}
impl<B> Drop for Meter<B> {
    fn drop(&mut self) {
        let mut c = self.count.lock().unwrap_or_else(|e| e.into_inner());
        c.dropped = true;
        if let Some((mut record, sender)) = c.terminal.take()
            && let Some(mut network) = record.timing.network.take()
        {
            network.streaming = false;
            network.finished_stream = true;
            network.total = micros(self.origin);
            c.failed |= c.end.is_none();
            c.apply(&mut network);
            network.install(&mut record.timing);
            if sender.send(record).is_err() {
                tracing::debug!("stream timing receiver closed");
            }
        }
    }
}
impl<B: Body<Data = Bytes, Error = hyper::Error> + Unpin> Body for Meter<B> {
    type Data = Bytes;
    type Error = hyper::Error;
    fn size_hint(&self) -> hyper::body::SizeHint {
        self.inner.size_hint()
    }
    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }
    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, hyper::Error>>> {
        let begin = micros(self.origin);
        let result = Pin::new(&mut self.inner).poll_frame(cx);
        let mut c = self.count.lock().unwrap_or_else(|e| e.into_inner());
        c.begin.get_or_insert(begin);
        if let Poll::Ready(frame) = &result {
            match frame {
                Some(Ok(f)) => {
                    c.bytes = c
                        .bytes
                        .saturating_add(f.data_ref().map_or(0, |b| b.len() as u64))
                }
                Some(Err(_)) => c.failed = true,
                None => {}
            }
            if !c.failed && (frame.is_none() || self.inner.is_end_stream()) {
                c.end.get_or_insert_with(|| micros(self.origin));
            }
        }
        result
    }
}

pub(crate) struct Exchange {
    pub origin: Instant,
    pub data: NetworkTiming,
    upload: Arc<Mutex<Count>>,
    download: Arc<Mutex<Count>>,
}
impl Exchange {
    pub fn new(origin: Instant) -> Self {
        Self {
            origin,
            data: Default::default(),
            upload: Default::default(),
            download: Default::default(),
        }
    }
    pub fn now(&self) -> u64 {
        micros(self.origin)
    }
    pub fn span(&self, start: u64) -> Span {
        Span {
            start,
            end: self.now(),
        }
    }
    pub async fn request(
        &mut self,
        forwarder: &HttpsForwarder,
        req: Request<RequestBody>,
    ) -> ProxyResult<Response<ResponseBody>> {
        self.data.host = req
            .uri()
            .host()
            .map(|s| s.trim_matches(['[', ']']).to_owned());
        self.data.https = req.uri().scheme_str() == Some("https");
        self.data.conditional = req.headers().contains_key("if-none-match")
            || req.headers().contains_key("if-modified-since");
        let attempt = connector::Attempt {
            start: self.origin,
            h2: req.version() == http::Version::HTTP_2,
            failed: Default::default(),
        };
        let empty_upload = req.body().is_end_stream();
        let mut req = req.map(|body| {
            if body.is_end_stream() {
                return body;
            }
            let inner = match body {
                RequestBody::Incoming(b) => b.boxed(),
                RequestBody::Boxed(b) => b,
                RequestBody::Empty => return RequestBody::Empty,
            };
            RequestBody::boxed(
                Meter {
                    inner,
                    count: self.upload.clone(),
                    origin: self.origin,
                }
                .boxed(),
            )
        });
        let captured = hyper_util::client::legacy::connect::capture_connection(&mut req);
        let start = self.now();
        let response = connector::REQUEST
            .scope(attempt.clone(), forwarder.request(req))
            .await;
        let headers = self.span(start);
        attempt.finish(
            captured.connection_metadata().as_ref(),
            &mut self.data,
            response.is_err(),
        );
        let response = response?;
        if empty_upload {
            self.data.upload_bytes = Some(0);
        }
        self.data.headers = Some(headers);
        self.data.upstream = Some(format!("{:?}", response.version()));
        self.data.server = server_metrics(response.headers());
        self.data.revalidated = self.data.conditional && response.status() == 304;
        self.data.encoded = !response.body().is_end_stream()
            && response
                .headers()
                .get("content-encoding")
                .is_some_and(|v| !v.as_bytes().eq_ignore_ascii_case(b"identity"));
        self.data.compressible = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(crate::record::is_text_content_type);
        Ok(response.map(|body| {
            if body.is_end_stream() {
                self.data.download_bytes = Some(0);
                return body;
            }
            let ResponseBody::Incoming(inner) = body else {
                return body;
            };
            ResponseBody::boxed(
                Meter {
                    inner,
                    count: self.download.clone(),
                    origin: self.origin,
                }
                .boxed(),
            )
        }))
    }

    pub fn finish(mut self, record: &mut TrafficRecord, sender: &UnboundedSender<TrafficRecord>) {
        let mut down = self.download.lock().unwrap_or_else(|e| e.into_inner());
        let up = self.upload.lock().unwrap_or_else(|e| e.into_inner());
        if up.end.is_some() {
            self.data.upload_bytes = Some(up.bytes);
        }
        down.apply(&mut self.data);
        if self.data.failure.is_none() && record.metadata.tags.iter().any(|t| t == "error") {
            self.data.failure = Some(Failure::Proxy);
        }
        let streaming = !down.dropped
            && self.data.headers.is_some()
            && self.data.download_bytes.is_none()
            && self.data.failure.is_none();
        self.data.streaming = streaming;
        self.data.total = self.now();
        self.data.install(&mut record.timing);
        if streaming {
            record.timing.total_duration_ms = None;
            record.timing.end_time = None;
            down.terminal = Some((record.clone(), sender.clone()));
        }
    }
}

#[cfg(all(test, feature = "rustls-backend"))]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn invalid_tls_peer_fails_before_any_http_write() {
        crate::ensure_crypto_provider();
        let origin = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = origin.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut peer, _) = origin.accept().await.unwrap();
            let mut buf = [0; 4096];
            assert!(peer.read(&mut buf).await.unwrap() > 0);
            assert_eq!(buf[0], 22);
            peer.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.unwrap();
        });
        let f = crate::create_forwarder(&Arc::new(Default::default()))
            .await
            .unwrap();
        let mut x = Exchange::new(Instant::now());
        let req = Request::get(format!("https://{addr}/"))
            .body(RequestBody::empty())
            .unwrap();
        assert!(
            tokio::time::timeout(std::time::Duration::from_secs(3), x.request(&f, req))
                .await
                .unwrap()
                .is_err()
        );
        assert_eq!(x.data.failure, Some(Failure::Tls));
        assert!(x.data.tcp.is_some() && x.data.tls.is_some());
        assert!(x.data.dns.is_none() && x.data.headers.is_none() && x.data.wait.is_none());
        server.await.unwrap();
    }
}
