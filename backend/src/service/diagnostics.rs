//! Explicit diagnostics. No proxy policy, traffic-store or settings access.
use reqwest::{Client, Url};
use std::{net::IpAddr, time::Duration};
use tokio::{
    sync::watch,
    task::JoinSet,
    time::{Instant, sleep_until, timeout},
};

#[derive(Clone, Debug, PartialEq)]
pub enum LookupError {
    Invalid,
    Timeout,
    Failed(String),
}
#[derive(Clone, Debug)]
pub struct Lookup {
    pub elapsed: Duration,
    pub result: Result<Vec<IpAddr>, LookupError>,
}

/// The UI and the resolver share the same boundary. Do not normalize spaces.
pub fn valid_lookup_host(host: &str) -> bool {
    let name = host.strip_suffix('.').unwrap_or(host);
    !(name.len() > 253
        || name.parse::<IpAddr>().is_ok()
        || name.split('.').any(|s| {
            s.is_empty()
                || s.len() > 63
                || s.starts_with('-')
                || s.ends_with('-')
                || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }))
}

pub async fn lookup(host: String) -> Lookup {
    resolve(host, Duration::from_secs(5), |host| async move {
        tokio::net::lookup_host((host, 0))
            .await
            .map(|iter| iter.map(|a| a.ip()).collect())
    })
    .await
}

async fn resolve<F: Future<Output = std::io::Result<Vec<IpAddr>>>>(
    host: String,
    limit: Duration,
    resolver: impl FnOnce(String) -> F,
) -> Lookup {
    let start = Instant::now();
    let result = if !valid_lookup_host(&host) {
        Err(LookupError::Invalid)
    } else {
        match timeout(limit, resolver(host)).await {
            Ok(Ok(mut v)) => {
                v.sort_unstable();
                v.dedup();
                v.truncate(64);
                Ok(v)
            }

            Ok(Err(e)) => Err(LookupError::Failed(e.to_string())),
            Err(_) => Err(LookupError::Timeout),
        }
    };
    Lookup {
        elapsed: start.elapsed(),
        result,
    }
}

/// The exact canonical URL shown at confirmation is the only possible target.
/// IP literals avoid resolver rebinding. No redirects, proxies, userinfo,
/// request bodies, captured headers, query strings or cookies.
#[derive(Clone, Debug)]
pub struct Target(Url);
impl Target {
    pub fn parse(raw: &str) -> Option<Self> {
        if raw.len() > 1024
            || raw.contains(['@', '?', '#', '\\'])
            || raw.chars().any(char::is_whitespace)
        {
            return None;
        }
        let url = Url::parse(raw).ok()?;
        if !matches!(url.scheme(), "http" | "https") || url.port_or_known_default()? == 0 {
            return None;
        }
        let ip = url
            .host_str()?
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .ok()?;
        let allowed = ip.is_loopback()
            || match ip {
                IpAddr::V4(v) => v.is_private(),
                IpAddr::V6(v) => v.is_unique_local(),
            };
        allowed.then_some(Self(url))
    }
    pub fn address(&self) -> &str {
        self.0.as_str()
    }
}

#[derive(Default, Clone, Debug)]
pub struct Level {
    pub rate: usize,
    pub started: usize,
    pub completed: usize,
    pub errors: usize,
    pub timeouts: usize,
    pub elapsed: Duration,
    pub latency_us: Vec<u64>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Running,
    Done,
    Stopped,
    Deadline,
    Protected,
    Error,
}
#[derive(Default, Clone, Debug)]
pub struct Report {
    pub levels: Vec<Level>,
    pub state: State,
}

pub struct Run {
    cancel: tokio_util::sync::CancellationToken,
}
impl Run {
    pub fn stop(&self) {
        self.cancel.cancel();
    }
}
impl Drop for Run {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn start(
    rt: &tokio::runtime::Handle,
    target: Target,
    steps: bool,
) -> (Run, watch::Receiver<Report>) {
    let (tx, rx) = watch::channel(Report::default());
    let run = Run {
        cancel: Default::default(),
    };
    let token = run.cancel.clone();
    rt.spawn(async move {
        let mut report = Report::default();
        let state = drive(
            target,
            steps,
            &mut report,
            &tx,
            token,
            Duration::from_secs(3),
        )
        .await;
        report.state = state;
        tx.send_replace(report);
    });
    (run, rx)
}
async fn get(client: Client, url: Url, limit: Duration) -> (u64, bool, bool) {
    let start = Instant::now();
    let result = timeout(limit, async {
        let mut res = client.get(url).send().await.map_err(|_| ())?;
        if !res.status().is_success() {
            return Err(());
        }
        let mut bytes = 0;
        while let Some(chunk) = res.chunk().await.map_err(|_| ())? {
            bytes += chunk.len();
            if bytes > 2 * 1024 * 1024 {
                return Err(());
            }
        }
        Ok(())
    })
    .await;
    (
        start.elapsed().as_micros() as u64,
        !matches!(result, Ok(Ok(()))),
        result.is_err(),
    )
}

async fn drive(
    target: Target,
    steps: bool,
    report: &mut Report,
    tx: &watch::Sender<Report>,
    cancel: tokio_util::sync::CancellationToken,
    limit: Duration,
) -> State {
    let Ok(client) = Client::builder()
        .no_proxy()
        // This client retries HTTP/2 REFUSED_STREAM and GOAWAY internally.
        // Keep the explicit pacing and request budget authoritative.
        .http1_only()
        .redirect_policy(reqwest::redirect::Policy::none())
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .referer(false)
        .build()
    else {
        return State::Error;
    };
    let mut jobs: JoinSet<(u64, bool, bool)> = JoinSet::new();
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut next = Instant::now();
    let mut state = State::Done;
    let mut began = None;
    'levels: for rate in [1, 2, 4].into_iter().take(if steps { 3 } else { 1 }) {
        report.levels.push(Level {
            rate,
            ..Default::default()
        });
        let i = report.levels.len() - 1;
        began = None;
        let count = rate * 4;
        loop {
            let row = &report.levels[i];
            let issue = row.started < count && jobs.len() < rate;
            let drained = row.completed == count;
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    state = State::Stopped;
                    break 'levels;
                }
                _ = tx.closed() => {
                    state = State::Stopped;
                    break 'levels;
                }
                _ = sleep_until(deadline) => {
                    state = State::Deadline;
                    break 'levels;
                }
                _ = sleep_until(next), if drained => {
                    // Include the final pacing interval in the throughput window.
                    report.levels[i].elapsed = began.map_or(Duration::ZERO, |t: Instant| t.elapsed());
                    tx.send_replace(report.clone());
                    break;
                }
                result = jobs.join_next(), if !jobs.is_empty() => {
                    let Some(Ok((elapsed, error, timed_out))) = result else {
                        state = State::Error;
                        break 'levels;
                    };
                    let row = &mut report.levels[i];
                    row.completed += 1;
                    row.errors += usize::from(error);
                    row.timeouts += usize::from(timed_out);
                    if !error {
                        row.latency_us.push(elapsed);
                        row.latency_us.sort_unstable();
                    }
                }
                _ = sleep_until(next), if issue => {
                    let now = Instant::now();
                    began.get_or_insert(now);
                    // No burst to recover missed ticks, including across levels.
                    next = now + Duration::from_millis(1000 / rate as u64);
                    report.levels[i].started += 1;
                    jobs.spawn(get(client.clone(), target.0.clone(), limit));
                }
            }
            let row = &mut report.levels[i];
            row.elapsed = began.map_or(Duration::ZERO, |t| t.elapsed());
            let protect = row.completed >= 3 && row.errors * 3 >= row.completed;

            tx.send_replace(report.clone());
            if protect {
                state = State::Protected;
                break 'levels;
            }
        }
    }
    if state != State::Done
        && let (Some(row), Some(start)) = (report.levels.last_mut(), began)
    {
        row.elapsed = start.elapsed();
    }
    jobs.shutdown().await;
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    #[tokio::test]
    async fn explicit_single_lookup_timeout_error_and_dual_stack() {
        let limit = Duration::from_millis(40);
        assert_eq!(
            resolve("empty.test".into(), limit, |_| async { Ok(vec![]) })
                .await
                .result,
            Ok(vec![])
        );
        for host in [
            "",
            " a.test",
            "a.test ",
            "host:80",
            "a,b",
            "a b",
            "http://a",
            "x@y",
            "127.0.0.1",
        ] {
            let r = resolve(host.into(), limit, |_| async {
                panic!("invalid input resolved")
            })
            .await;
            assert_eq!(r.result, Err(LookupError::Invalid));
        }
        let r = resolve("api.test".into(), limit, |h| async move {
            assert_eq!(h, "api.test");
            tokio::time::sleep(Duration::from_millis(5)).await;
            Ok(vec![
                "::1".parse().unwrap(),
                "127.0.0.1".parse().unwrap(),
                "::1".parse().unwrap(),
            ])
        })
        .await;
        assert!(r.elapsed >= Duration::from_millis(4));
        assert_eq!(r.result.unwrap().len(), 2);
        assert!(matches!(
            resolve("x.test".into(), limit, |_| async {
                Err(std::io::ErrorKind::NotFound.into())
            })
            .await
            .result,
            Err(LookupError::Failed(_))
        ));
        assert_eq!(
            resolve("x.test".into(), limit, |_| std::future::pending())
                .await
                .result,
            Err(LookupError::Timeout)
        );
    }
    #[test]
    fn restrict_target() {
        for raw in [
            "http://127.0.0.1",
            "http://[::1]:8000/",
            "https://10.0.0.2/api",
        ] {
            assert!(Target::parse(raw).is_some());
        }
        for raw in [
            "http://127.0.0.1/?secret",
            "http://user@127.0.0.1",
            "http://169.254.169.254",
            "https://example.org/",
            "file:///",
            "http://8.8.8.8",
        ] {
            assert!(Target::parse(raw).is_none());
        }
    }
    #[tokio::test]
    async fn paced_protection_timeout_stop_and_cleanup() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target =
            Target::parse(&format!("http://{}/read", listener.local_addr().unwrap())).unwrap();
        let server = tokio::spawn(async move {
            let mut last = None;
            for i in 0..4 {
                let (mut stream, _) = listener.accept().await.unwrap();
                if i < 3
                    && let Some(t) = last
                {
                    assert!(Instant::now() - t >= Duration::from_millis(900));
                }
                last = Some(Instant::now());
                let mut buf = [0; 2048];
                let len = stream.read(&mut buf).await.unwrap();
                let text = String::from_utf8_lossy(&buf[..len]).to_lowercase();
                assert!(
                    text.starts_with("get /read ")
                        && !text.contains("cookie")
                        && !text.contains("authorization")
                );
                if i == 0 {
                    stream
                        .write_all(
                            b"HTTP/1.1 302 Found\r\nLocation: /other\r\nContent-Length: 0\r\n\r\n",
                        )
                        .await
                        .unwrap();
                } else {
                    assert_eq!(
                        timeout(Duration::from_secs(1), stream.read(&mut buf))
                            .await
                            .unwrap()
                            .unwrap(),
                        0
                    );
                }
            }
        });
        let (tx, _rx) = watch::channel(Report::default());
        let mut report = Report::default();
        assert_eq!(
            drive(
                target.clone(),
                true,
                &mut report,
                &tx,
                Default::default(),
                Duration::from_millis(80)
            )
            .await,
            State::Protected
        );
        assert_eq!((report.levels[0].timeouts, report.levels[0].errors), (2, 3));
        let (run, mut rx) = start(&tokio::runtime::Handle::current(), target, false);
        rx.changed().await.unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        drop(run);
        rx.wait_for(|p| p.state == State::Stopped).await.unwrap();
        server.await.unwrap();
    }
}
