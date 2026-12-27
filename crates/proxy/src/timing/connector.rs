//! Decorate Hyper's existing resolver, TCP connector and verified TLS connector.
//! A pool checkout can win against a speculative dial. Only Connected extras
//! identify the socket actually used, including across executor task switches.
use super::*;
use http::Uri;
use hyper_util::client::legacy::connect::{
    Connected, Connection, HttpConnector,
    dns::{GaiResolver, Name},
};
use hyper_util::rt::TokioIo;
use std::{
    io,
    net::SocketAddr,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard},
    task::{Context, Poll},
};
use tokio::io::{AsyncRead as Read, AsyncWrite as Write, ReadBuf};
use tower_service::Service;

type Job<T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send>>;
type Shared<T> = Arc<Mutex<T>>;
fn lock<T>(v: &Mutex<T>) -> MutexGuard<'_, T> {
    v.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone)]
pub(crate) struct Attempt {
    pub start: Instant,
    pub h2: bool,
    pub failed: Shared<Option<NetworkTiming>>,
}
tokio::task_local! {pub(crate) static REQUEST: Attempt;}
tokio::task_local! {static DIAL: Dial;}

#[derive(Clone)]
struct Dial {
    owner: Attempt,
    data: Shared<NetworkTiming>,
}
#[derive(Clone, Default)]
pub struct Resolver;
impl Service<Name> for Resolver {
    type Response = std::vec::IntoIter<SocketAddr>;
    type Error = io::Error;
    type Future = Job<Self::Response, Self::Error>;
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        GaiResolver::new().poll_ready(cx)
    }
    fn call(&mut self, name: Name) -> Self::Future {
        let start = Instant::now();
        Box::pin(observe_dns(
            DIAL.try_with(Clone::clone).ok(),
            start,
            GaiResolver::new().call(name),
        ))
    }
}

async fn observe_dns<I: Iterator<Item = SocketAddr>>(
    dial: Option<Dial>,
    start: Instant,
    future: impl Future<Output = io::Result<I>>,
) -> io::Result<std::vec::IntoIter<SocketAddr>> {
    let result = future.await.map(|iter| iter.collect::<Vec<_>>());
    if let Some(d) = dial {
        let mut n = lock(&d.data);
        n.dns = Some(Span {
            start: start.duration_since(d.owner.start).as_micros() as u64,
            end: micros(d.owner.start),
        });
        match &result {
            Ok(addrs) if !addrs.is_empty() => {
                n.addresses = addrs.iter().take(32).map(SocketAddr::ip).collect();
                n.addresses_truncated = addrs.len() > 32;
            }
            _ => {
                n.failure = Some(Failure::Dns);
                n.error = Some(
                    result
                        .as_ref()
                        .err()
                        .map_or_else(|| "∅".into(), ToString::to_string),
                );
            }
        }
    }
    result.map(Vec::into_iter)
}

#[derive(Clone)]
pub struct Tcp(pub HttpConnector<Resolver>);
type Http = HttpConnector<Resolver>;
impl Service<Uri> for Tcp {
    type Response = <Http as Service<Uri>>::Response;
    type Error = <Http as Service<Uri>>::Error;
    type Future = Job<Self::Response, Self::Error>;
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.0.poll_ready(cx)
    }
    fn call(&mut self, uri: Uri) -> Self::Future {
        let future = self.0.call(uri);
        Box::pin(async move {
            let dial = DIAL.try_with(Clone::clone).ok();
            let begin = Instant::now();
            let result = future.await;
            if let Some(d) = dial {
                let mut n = lock(&d.data);
                if n.failure.is_none() {
                    let start = n.dns.map_or_else(
                        || begin.duration_since(d.owner.start).as_micros() as u64,
                        |s| s.end,
                    );
                    n.tcp = Some(Span {
                        start,
                        end: micros(d.owner.start),
                    });
                    match &result {
                        Ok(stream) => n.peer = stream.inner().peer_addr().ok().map(|a| a.ip()),
                        Err(e) => {
                            n.failure = Some(Failure::Tcp);
                            n.error = Some(e.to_string());
                        }
                    }
                }
            }
            result
        })
    }
}

#[derive(Clone)]
pub struct Observe<C>(pub C);
impl<C: Service<Uri>> Service<Uri> for Observe<C>
where
    C::Future: Send + 'static,
    C::Response: Connection + Send + 'static,
    C::Error: std::fmt::Display + Send + 'static,
{
    type Response = TokioIo<Wire<TokioIo<C::Response>>>;
    type Error = C::Error;
    type Future = Job<Self::Response, Self::Error>;
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.0.poll_ready(cx)
    }
    fn call(&mut self, uri: Uri) -> Self::Future {
        let owner = REQUEST.try_with(Clone::clone).unwrap_or_else(|_| Attempt {
            start: Instant::now(),
            h2: false,
            failed: Default::default(),
        });
        let https = uri.scheme_str() == Some("https");
        let dial = Dial {
            owner,
            data: Default::default(),
        };
        let future = self.0.call(uri);
        Box::pin(async move {
            let result = DIAL.scope(dial.clone(), future).await;
            let mut data = std::mem::take(&mut *lock(&dial.data));
            if https
                && let Some(tcp) = data.tcp
                && data.failure.is_none()
            {
                data.tls = Some(Span {
                    start: tcp.end,
                    end: micros(dial.owner.start),
                });
            }
            match result {
                Ok(inner) => {
                    let h2 = dial.owner.h2 || inner.connected().is_negotiated_h2();
                    let meta = Meta {
                        owner: dial.owner.failed,
                        setup: Arc::new(data),
                        io: (!h2).then(Default::default),
                    };
                    Ok(TokioIo::new(Wire {
                        inner: TokioIo::new(inner),
                        meta,
                    }))
                }
                Err(err) => {
                    if data.failure.is_none() {
                        data.failure = Some(if https {
                            Failure::Tls
                        } else {
                            Failure::Upstream
                        });
                        data.error = Some(err.to_string());
                    }
                    *lock(&dial.owner.failed) = Some(data);
                    Err(err)
                }
            }
        })
    }
}

#[derive(Clone)]
struct Meta {
    owner: Shared<Option<NetworkTiming>>,
    setup: Arc<NetworkTiming>,
    io: Option<Shared<Writes>>,
}
#[derive(Default)]
struct Writes {
    first: Option<Instant>,
    last: Option<Instant>,
    read: Option<Instant>,
}

impl Attempt {
    pub fn finish(&self, meta: Option<&Connected>, n: &mut NetworkTiming, failed: bool) {
        let mut extensions = http::Extensions::new();
        if let Some(c) = meta {
            c.get_extras(&mut extensions);
        }
        let setup = if let Some(chosen) = extensions.get::<Meta>() {
            let reused = !Arc::ptr_eq(&chosen.owner, &self.failed);
            n.reused = Some(reused);
            n.peer = chosen.setup.peer;
            if let Some(io) = &chosen.io {
                let mut writes = lock(io);
                if let (Some(first), Some(last), Some(read)) =
                    (writes.first, writes.last, writes.read)
                    && first >= self.start
                    && read >= last
                {
                    let offset = |i: Instant| i.duration_since(self.start).as_micros() as u64;
                    n.send = Some(Span {
                        start: offset(first),
                        end: offset(last),
                    });
                    n.wait = Some(Span {
                        start: offset(last),
                        end: offset(read),
                    });
                }
                *writes = Writes::default();
            }
            (!reused).then(|| chosen.setup.as_ref().clone())
        } else if failed {
            lock(&self.failed).take()
        } else {
            None
        };
        if let Some(s) = setup {
            n.peer = s.peer;
            n.dns = s.dns;
            n.tcp = s.tcp;
            n.tls = s.tls;
            n.addresses = s.addresses;
            n.addresses_truncated = s.addresses_truncated;
            n.failure = s.failure;
            n.error = s.error;
        }
        if failed {
            n.failure.get_or_insert(Failure::Upstream);
        }
    }
}

pub struct Wire<T> {
    inner: T,
    meta: Meta,
}
impl<T: Connection> Connection for Wire<T> {
    fn connected(&self) -> Connected {
        self.inner.connected().extra(self.meta.clone())
    }
}
impl<T: Read + Unpin> Read for Wire<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.remaining();
        let result = Pin::new(&mut self.inner).poll_read(cx, buf);
        if buf.remaining() < before
            && let Some(io) = &self.meta.io
        {
            let mut w = lock(io);
            if w.first.is_some() {
                w.read.get_or_insert_with(Instant::now);
            }
        }
        result
    }
}
impl<T> Wire<T> {
    fn wrote(&self, began: Instant, result: &Poll<io::Result<usize>>) {
        if matches!(result,Poll::Ready(Ok(n)) if *n>0)
            && let Some(io) = &self.meta.io
        {
            let mut w = lock(io);
            w.first.get_or_insert(began);
            w.last = Some(Instant::now());
        }
    }
}
impl<T: Write + Unpin> Write for Wire<T> {
    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let now = Instant::now();
        let result = Pin::new(&mut self.inner).poll_write(cx, buf);
        self.wrote(now, &result);
        result
    }
    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let now = Instant::now();
        let result = Pin::new(&mut self.inner).poll_write_vectored(cx, bufs);
        self.wrote(now, &result);
        result
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn one_resolution_preserves_all_addresses_and_observes_failure() {
        let dial = Dial {
            owner: Attempt {
                start: Instant::now(),
                h2: false,
                failed: Default::default(),
            },
            data: Default::default(),
        };
        let mut calls = 0;
        let addrs = (1..=35)
            .map(|n| SocketAddr::from(([127, 0, 0, n], 0)))
            .collect::<Vec<_>>();
        let actual = observe_dns(Some(dial.clone()), Instant::now(), async {
            calls += 1;
            tokio::time::sleep(std::time::Duration::from_millis(6)).await;
            Ok(addrs.clone().into_iter())
        })
        .await
        .unwrap()
        .collect::<Vec<_>>();
        assert_eq!(actual, addrs);
        assert_eq!(calls, 1);
        {
            let data = lock(&dial.data);
            assert!(data.dns.unwrap().duration().unwrap() >= 5000);
            assert!(data.addresses_truncated && data.addresses.len() == 32);
        }
        let failed = Dial {
            owner: dial.owner,
            data: Default::default(),
        };
        let result = observe_dns(Some(failed.clone()), Instant::now(), async {
            calls += 1;
            Err::<std::iter::Empty<SocketAddr>, _>(io::Error::from(io::ErrorKind::NotFound))
        })
        .await;
        assert!(result.is_err());
        assert_eq!(calls, 2);
        let data = lock(&failed.data);
        assert_eq!(data.failure, Some(Failure::Dns));
        assert!(data.error.is_some() && data.tcp.is_none());
    }
}
