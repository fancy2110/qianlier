//! End-to-end HTTP fixtures use a private runtime, never the host's system
//! proxy, tunnel service, CA or traffic database.
use proxy::{
    ProxyConfig, ProxyOptions, ProxyPolicyConfig, ProxyRuntime,
    breakpoint::{
        BreakpointCoordinator, BreakpointDecision as Decision, BreakpointPhase as Phase,
        BreakpointRule,
    },
};
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

async fn start(policy: ProxyPolicyConfig) -> (ProxyRuntime, SocketAddr) {
    let addr = TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap()
        .local_addr()
        .unwrap();
    let config = ProxyConfig::builder()
        .listen_sockets(vec![addr])
        .http_port(addr.port())
        .disable_https_port()
        .capture_body(true)
        .build();
    let runtime = ProxyRuntime::new(
        ProxyOptions::new(config)
            .with_storage(false)
            .with_policy(policy),
        None,
    )
    .await
    .unwrap();
    let _receivers = runtime.run().await.unwrap();
    (runtime, addr)
}

pub(super) async fn request(proxy: SocketAddr, origin: SocketAddr, path: &str) -> String {
    let mut stream = TcpStream::connect(proxy).await.unwrap();
    let raw = format!(
        "GET http://{origin}{path} HTTP/1.1\r\nHost: {origin}\r\nConnection: close\r\nIf-None-Match: old\r\nX-Delete: old\r\nContent-Length: 4\r\n\r\nseed"
    );
    stream.write_all(raw.as_bytes()).await.unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    response
}

pub(super) async fn reply(origin: &TcpListener) -> String {
    let (mut socket, _) = origin.accept().await.unwrap();
    let mut raw = Vec::new();
    while !raw.ends_with(b"\r\n\r\n") {
        raw.push(socket.read_u8().await.unwrap());
    }
    let mut body = [0; 4];
    socket.read_exact(&mut body).await.unwrap();
    raw.extend_from_slice(&body);
    socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nX-Delete: old\r\nConnection: close\r\n\r\nreal").await.unwrap();
    String::from_utf8(raw).unwrap().to_ascii_lowercase()
}

#[tokio::test]
async fn breakpoint_both_phases_one_shot_abort_timeout_and_shutdown() {
    let real_deadline = std::env::var_os("QIANLIER_VERIFY_REAL_TIMEOUT").is_some();
    timeout(
        Duration::from_secs(if real_deadline { 75 } else { 10 }),
        async {
            let origin = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = origin.local_addr().unwrap();
            let mut rule = BreakpointRule::new("inspect".into(), "/pause".into(), Phase::Both);
            rule.method = Some("get".into());
            let id = rule.id.clone();
            let (runtime, proxy) = start(ProxyPolicyConfig {
                breakpoint_rules: vec![rule],
                ..Default::default()
            })
            .await;
            let mut hits = runtime.subscribe_breakpoints();
            for replace in [false, true] {
                let client = tokio::spawn(request(proxy, addr, "/pause"));
                let req = hits.recv().await.unwrap();
                assert_eq!((&req.rule_id, req.phase), (&id, Phase::Request));
                let decision = if replace {
                    let mut message = req.message.clone();
                    message.url.push_str("?edited=yes");
                    message.body = Some("edit".into());
                    Decision::ReplaceAndForward { message }
                } else {
                    Decision::Forward
                };
                runtime.respond_breakpoint(&req.id, decision).unwrap();
                assert!(
                    runtime
                        .respond_breakpoint(&req.id, Decision::Abort)
                        .is_err()
                );
                let raw = reply(&origin).await;
                assert!(
                    raw.starts_with(if replace {
                        "get /pause?edited=yes "
                    } else {
                        "get /pause "
                    }),
                    "{raw}"
                );
                assert!(raw.ends_with(if replace { "edit" } else { "seed" }));
                let res = hits.recv().await.unwrap();
                assert_eq!((&res.rule_id, res.phase), (&id, Phase::Response));
                assert_ne!(req.id, res.id);
                assert_eq!(res.message.body.as_deref(), Some("real"));
                let decision = if replace {
                    let mut message = res.message;
                    message.status = Some(201);
                    message.body = Some("sent".into());
                    Decision::ReplaceAndForward { message }
                } else {
                    Decision::Forward
                };
                runtime.respond_breakpoint(&res.id, decision).unwrap();
                let response = client.await.unwrap();
                assert!(response.starts_with(if replace {
                    "HTTP/1.1 201"
                } else {
                    "HTTP/1.1 200"
                }));
                assert!(response.ends_with(if replace { "sent" } else { "real" }));
            }
            let client = tokio::spawn(request(proxy, addr, "/pause"));
            let hit = hits.recv().await.unwrap();
            runtime
                .respond_breakpoint(&hit.id, Decision::Abort)
                .unwrap();
            assert!(client.await.unwrap().starts_with("HTTP/1.1 403"));
            assert!(
                timeout(Duration::from_millis(30), origin.accept())
                    .await
                    .is_err()
            );

            // Exercise the same coordinator timeout with a short deadline.
            let coordinator = BreakpointCoordinator::new(Duration::from_millis(20));
            let mut events = coordinator.subscribe();
            let (decision, expired) = tokio::join!(coordinator.pause(hit), events.recv());
            assert_eq!(decision, Decision::Abort);
            assert!(
                coordinator
                    .respond(&expired.unwrap().id, Decision::Forward)
                    .is_err()
            );

            let client = tokio::spawn(request(proxy, addr, "/pause"));
            let client = if real_deadline {
                let timed = hits.recv().await.unwrap();
                let start = Instant::now();
                assert!(client.await.unwrap().starts_with("HTTP/1.1 403"));
                assert!(start.elapsed() >= Duration::from_secs(59));
                assert!(
                    runtime
                        .respond_breakpoint(&timed.id, Decision::Forward)
                        .is_err()
                );
                assert!(
                    timeout(Duration::from_millis(30), origin.accept())
                        .await
                        .is_err()
                );
                tokio::spawn(request(proxy, addr, "/pause"))
            } else {
                client
            };
            let pending = hits.recv().await.unwrap();
            runtime.shutdown();
            assert!(
                runtime
                    .respond_breakpoint(&pending.id, Decision::Forward)
                    .is_err()
            );
            let result = client.await.unwrap();
            assert!(result.is_empty() || result.starts_with("HTTP/1.1 403"));
        },
    )
    .await
    .expect("breakpoint or client remained pending");
}

#[tokio::test]
async fn seven_actions_maps_dns_no_cache_and_throttle() {
    use proxy::RewriteAction::*;
    timeout(Duration::from_secs(10), async {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sample.txt");
        std::fs::write(&file, "local-file").unwrap();
        let origin = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = origin.local_addr().unwrap();
        let mut rule = proxy::RewriteRule::new("all".into(), "/rewrite".into());
        rule.actions = vec![
            SetHeader {
                name: "X-Test".into(),
                value: "yes".into(),
            },
            RemoveHeader {
                name: "X-Delete".into(),
            },
            SetUrl {
                url: format!("http://{addr}/edited?remove=1"),
            },
            SetBody {
                body: "edit".into(),
            },
            SetStatus { code: 202 },
            SetQuery {
                key: "new".into(),
                value: "2".into(),
            },
            RemoveQuery {
                key: "remove".into(),
            },
        ];
        let mut disabled = rule.clone();
        disabled.enabled = false;
        disabled.url_pattern = "/map".into();
        let (runtime, proxy) = start(ProxyPolicyConfig {
            rewrite_rules: vec![rule, disabled],
            map_local_rules: vec![proxy::MapLocalRule::new(
                "local".into(),
                "/file".into(),
                file.to_str().unwrap().into(),
            )],
            map_remote_rules: vec![proxy::MapRemoteRule::new(
                "remote".into(),
                "/map".into(),
                format!("http://127.0.0.2:{}/target", addr.port()),
            )],
            dns_spoof_rules: vec![proxy::dns_spoof::DnsSpoofRule::new(
                "local".into(),
                "127.0.0.2".into(),
                "127.0.0.1".into(),
            )],
            throttle_enabled: true,
            throttle_profile: "3G".into(),
            no_cache_enabled: true,
            ..Default::default()
        })
        .await;
        assert!(request(proxy, addr, "/file").await.ends_with("local-file"));
        for path in ["/rewrite", "/map"] {
            let start = Instant::now();
            let client = tokio::spawn(request(proxy, addr, path));
            let raw = reply(&origin).await;
            let response = client.await.unwrap().to_ascii_lowercase();
            assert!(start.elapsed() >= Duration::from_millis(145));
            assert!(!raw.contains("if-none-match"));
            assert!(raw.contains("cache-control: no-cache"));
            if path == "/rewrite" {
                assert!(raw.starts_with("get /edited?new=2 "), "{raw}");
                for data in [&raw, &response] {
                    assert!(data.contains("x-test: yes"));
                    assert!(!data.contains("x-delete"));
                    assert!(data.ends_with("edit"), "{data}");
                }
                assert!(response.starts_with("http/1.1 202"));
            } else {
                assert!(raw.starts_with("get /target "), "{raw}");
                assert!(raw.ends_with("seed"));
                assert!(response.ends_with("real"));
            }
        }
        runtime.shutdown();
    })
    .await
    .expect("loopback policy request timed out");
}
