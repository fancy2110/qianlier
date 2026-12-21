//! Observe the real CONNECT relay. Frame capture is an acceptance finding,
//! never seed the store or require a known defect to persist.
use super::Harness;
use gpui_kit::{TestAppContext, test::TestWindowExt};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

async fn head(socket: &mut TcpStream) -> String {
    let mut bytes = Vec::new();
    while !bytes.ends_with(b"\r\n\r\n") {
        bytes.push(socket.read_u8().await.unwrap());
        assert!(bytes.len() < 8192);
    }
    String::from_utf8(bytes).unwrap()
}

async fn connect(app: &Harness) -> TcpStream {
    let dest = app.addr();
    let mut client = TcpStream::connect(app.http).await.unwrap();
    client
        .write_all(format!("CONNECT {dest} HTTP/1.1\r\nHost: {dest}\r\n\r\n").as_bytes())
        .await
        .unwrap();
    assert!(head(&mut client).await.starts_with("HTTP/1.1 200"));
    client
}

pub(super) fn websocket(app: &Harness) {
    let peer = app.run(async {
        let mut client = connect(app).await;
        let peer = client.local_addr().unwrap().to_string();
        let (mut origin, _) = app.origin.accept().await.unwrap();
        let request = format!(
            concat!(
                "GET /socket HTTP/1.1\r\nHost: {}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n",
                "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
            ),
            app.addr()
        );
        client.write_all(request.as_bytes()).await.unwrap();
        assert!(head(&mut origin).await.contains("Upgrade: websocket"));
        let response = concat!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n",
            "Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\r\n"
        );
        origin.write_all(response.as_bytes()).await.unwrap();
        assert!(head(&mut client).await.starts_with("HTTP/1.1 101"));
        // RFC 6455 masked client text "Hello", binary 01 02, and close.
        for (out, back) in [
            (
                &b"\x81\x85\x37\xfa\x21\x3d\x7f\x9f\x4d\x51\x58"[..],
                &b"\x81\x02ok"[..],
            ),
            (
                &b"\x82\x82\x11\x22\x33\x44\x10\x20"[..],
                &b"\x82\x02\x03\x04"[..],
            ),
            (&b"\x88\x80\x21\x32\x43\x54"[..], &b"\x88\x00"[..]),
        ] {
            client.write_all(out).await.unwrap();
            let mut got = vec![0; out.len()];
            origin.read_exact(&mut got).await.unwrap();
            assert_eq!(got, out);
            origin.write_all(back).await.unwrap();
            got.resize(back.len(), 0);
            client.read_exact(&mut got).await.unwrap();
            assert_eq!(got, back);
        }
        drop((client, origin));
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        peer
    });
    let store = app.owner.state.traffic_store.blocking_lock();
    let rows: Vec<_> = store
        .hot_records()
        .iter()
        .filter_map(|r| r.as_proxy())
        .filter(|r| r.metadata.client_addr == peer)
        .collect();
    let connects = rows
        .iter()
        .filter(|r| r.request.method == "CONNECT")
        .count();
    assert!(connects > 0);
    let frames: usize = rows
        .iter()
        .map(|r| r.ws_frames.len().max(usize::from(r.ws_frame.is_some())))
        .sum();
    println!(
        "P7 peer={peer} CONNECT 200 upgrade 101 text/binary/close verified both ways, store after 250ms CONNECT={connects} ws_frames={frames}"
    );
}

pub(super) fn ssl_host(app: &Harness, cx: &mut TestAppContext, enabled: bool) {
    let id = app
        .owner
        .state
        .traffic_store
        .blocking_lock()
        .list_records()
        .into_iter()
        .find(|r| r.method.as_deref() == Some("GET"))
        .unwrap()
        .id;
    app.ui(cx, |w, cx| w.click("Proxy", cx));
    app.wait_for_control(cx, id.clone());
    app.ui(cx, |w, cx| w.click(id, cx));
    app.wait_for_control(cx, "request-more".into());
    app.ui(cx, |w, cx| {
        let label = if enabled {
            "Add SSL host"
        } else {
            "Remove SSL host"
        };
        crate::ui_tests::choose_menu_item(w, cx, "request-more", label);
    });
    app.wait(cx, |s| {
        s.settings
            .ssl_proxying_hosts
            .contains(&"127.0.0.1".to_string())
            == enabled
    });
    app.ui(cx, |w, _| {
        let message = w.find("ssl-feedback");
        let expected = if enabled {
            "Saved. Restart the proxy to inspect this host."
        } else {
            "Host removed. New connections will pass through."
        };
        assert_eq!(message.label(), Some(expected));
        println!("P7 host=127.0.0.1 {expected}");
    });
}

pub(super) fn tls_attempt(app: &Harness) {
    assert!(proxy::ca::RootCa::default_cert_path().exists());
    app.run(async {
        // A non-TLS prefix or an IP without SNI must now go through untouched.
        // Keep exercising the original 525 / zero origin contract after a
        // matching DNS ClientHello, then reject the proxy leaf.
        use qianlier::commands::ssl_proxying::update_host;
        let state = &app.owner.state;
        assert!(
            update_host("localhost".into(), true, state)
                .await
                .unwrap()
                .decrypting
        );
        let dest = format!("localhost:{}", app.addr().port());
        let mut client = TcpStream::connect(app.http).await.unwrap();
        client
            .write_all(format!("CONNECT {dest} HTTP/1.1\r\nHost: {dest}\r\n\r\n").as_bytes())
            .await
            .unwrap();
        assert!(head(&mut client).await.starts_with("HTTP/1.1 200"));
        // TLS 1.2, ECDHE-ECDSA-AES128-GCM-SHA256, SNI localhost,
        // signature ecdsa_secp256r1_sha256 and group secp256r1.
        let mut hello = vec![22, 3, 1, 0, 0, 1, 0, 0, 0, 3, 3];
        hello.extend([1; 32]);
        hello.extend([
            0, 0, 2, 0xc0, 0x2b, 1, 0, 0, 34, 0, 0, 0, 14, 0, 12, 0, 0, 9,
        ]);
        hello.extend(b"localhost");
        hello.extend([0, 13, 0, 4, 0, 2, 4, 3, 0, 10, 0, 4, 0, 2, 0, 23]);
        hello[4] = (hello.len() - 5) as u8;
        hello[8] = (hello.len() - 9) as u8;
        client.write_all(&hello).await.unwrap();
        assert_eq!(client.read_u8().await.unwrap(), 22);
        client.write_all(&[21, 3, 3, 0, 2, 2, 46]).await.unwrap();
        client.shutdown().await.unwrap();
        loop {
            let store = app.owner.state.traffic_store.lock().await;
            if store
                .list_records()
                .iter()
                .any(|r| r.method.as_deref() == Some("CONNECT") && r.status_code == Some(525))
            {
                break;
            }
            drop(store);
            tokio::task::yield_now().await;
        }
        assert!(
            !update_host("localhost".into(), false, state)
                .await
                .unwrap()
                .decrypting
        );
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(100), app.origin.accept())
                .await
                .is_err()
        );
    });
    println!("P7 post-restart rejected certificate -> 525, origin accepts=0");
}

pub(super) fn binary_breakpoints(app: &Harness, cx: &mut TestAppContext) {
    use proxy::breakpoint::BreakpointPhase;
    let mut hits = app
        .owner
        .state
        .service
        .blocking_lock()
        .subscribe_breakpoints();
    const PAYLOAD: &[u8] = b"\x00\xff\x80\xf0\x9f\x01";
    for action in ["Forward", "Abort"] {
        let mut client = app.run(async {
            let dest = app.addr();
            let mut client = TcpStream::connect(app.http).await.unwrap();
            client.write_all(format!("GET http://{dest}/res HTTP/1.1\r\nHost: {dest}\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
            let (mut origin, peer) = app.origin.accept().await.unwrap();
            assert!(peer.ip().is_loopback());
            assert!(head(&mut origin).await.starts_with("GET /res "));
            let headers = format!("HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",PAYLOAD.len());
            origin.write_all(headers.as_bytes()).await.unwrap();
            origin.write_all(PAYLOAD).await.unwrap();
            client
        });
        let peer = client.local_addr().unwrap().to_string();
        let hit = app.run(hits.recv()).unwrap();
        assert_eq!(hit.phase, BreakpointPhase::Response);
        assert!(hit.message.body.is_none());
        app.wait(cx, |_| app.ids.borrow().last() == Some(&hit.id));
        app.ui(cx, |w, _| {
            assert_eq!(w.find("Replace and forward").disabled(), Some(true));
            assert!(w.find("response-readonly").visible());
            for button in ["Forward", "Abort"] {
                assert_ne!(w.find(button).disabled(), Some(true));
            }
        });
        let mut message = hit.message.clone();
        message.body = Some("invalid edit".into());
        let rejection = app
            .run(super::breakpoint_respond(
                &app.owner.state,
                hit.id.clone(),
                super::BreakpointDecision::ReplaceAndForward { message },
            ))
            .unwrap_err();
        assert!(rejection.contains("unavailable for editing"));
        assert!(
            matches!(client.try_read(&mut [0; 1]), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock)
        );
        app.decide(cx, &hit, "Breakpoints", action);
        let (headers, bytes) = app.run(async {
            let headers = head(&mut client).await;
            let mut bytes = Vec::new();
            client.read_to_end(&mut bytes).await.unwrap();
            (headers, bytes)
        });
        let (status, expected) = if action == "Forward" {
            (200, PAYLOAD)
        } else {
            (502, b"Response aborted by breakpoint".as_slice())
        };
        assert!(headers.starts_with(&format!("HTTP/1.1 {status} ")));
        assert_eq!(bytes, expected);
        app.wait(cx, |_| {
            let store = app.owner.state.traffic_store.blocking_lock();
            let Some(row) = store
                .hot_records()
                .iter()
                .filter_map(|r| r.as_proxy())
                .find(|r| r.metadata.client_addr == peer)
            else {
                return false;
            };
            let response = row.response.as_ref().unwrap();
            assert_eq!(response.status_code, status);
            let body = response.body.as_ref().unwrap();
            assert!(!body.truncated);
            assert_eq!(body.size, expected.len());
            assert_eq!(crate::body::bytes(body).unwrap(), expected);
            true
        });
        app.stale(&hit);
        println!(
            "R1 binary {action} status={status} client and stored payload match {} bytes",
            bytes.len()
        );
    }
}
