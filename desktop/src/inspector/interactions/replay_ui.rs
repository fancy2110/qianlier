// Shares the inspector's in-memory Workspace harness. No service is started.
use super::*;
use std::sync::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn echo(listener: tokio::net::TcpListener, received: Arc<Mutex<Vec<String>>>) {
    loop {
        let (mut stream, peer) = listener.accept().await.unwrap();
        assert!(peer.ip().is_loopback());
        let mut data = Vec::new();
        loop {
            let mut buf = [0; 1024];
            let n = stream.read(&mut buf).await.unwrap();
            assert!(n > 0 && data.len() < 16384);
            data.extend_from_slice(&buf[..n]);
            if let Some(i) = data.windows(4).position(|p| p == b"\r\n\r\n") {
                let len = String::from_utf8_lossy(&data[..i])
                    .to_ascii_lowercase()
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: ")?.parse::<usize>().ok())
                    .unwrap_or_default();
                if data.len() >= i + 4 + len {
                    let body = &data[i + 4..];
                    received
                        .lock()
                        .unwrap()
                        .push(String::from_utf8_lossy(&data).to_ascii_lowercase());
                    let headers = format!(
                        "HTTP/1.1 201 Created\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    stream.write_all(headers.as_bytes()).await.unwrap();
                    stream.write_all(body).await.unwrap();
                    break;
                }
            }
        }
    }
}

fn replace(app: &Harness, cx: &mut TestAppContext, id: &'static str, text: &str) {
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        w.click(id, cx);
        w.press("secondary-a", cx);
        w.input(text, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn edit_echo_replay_child_and_navigate_differences(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    assert_eq!(app.owner.gateway.state().as_str(), "idle");
    let listener = app
        .runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let received = Arc::new(Mutex::new(Vec::new()));
    let echo = app.runtime.spawn(echo(listener, received.clone()));
    let mut fixture = proxy::mock::create_mock_traffic_records().remove(0);
    let root = fixture.id.clone();
    fixture.timing.total_duration_ms = Some(30);
    fixture.request.method = "WS".into();
    fixture.request.uri = format!("http://{addr}/source?%74oken=invalid-marker&q=a%20b");
    fixture.request.host = Some(addr.to_string());
    fixture.request.headers = [
        ("Host", "wrong.invalid"),
        ("Content-Length", "999"),
        ("Transfer-Encoding", "chunked"),
        ("Authorization", "Bearer invalid-marker"),
        ("Cookie", "invalid-marker"),
        ("Connection", "upgrade"),
        ("Upgrade", "websocket"),
        ("Content-Type", "text/plain"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), vec![v.to_owned()]))
    .collect();
    fixture.request.body = Some(proxy::BodyRecord::new_text("old".into(), false));
    let store = &app.owner.state.traffic_store;
    store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(fixture)));
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 1);
    app.click(cx, root.clone());
    app.wait(cx, |s| s.ins.record.is_some());
    app.choose(cx, "request-more", "复制 cURL…");
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("取消");
    cx.run_until_parked();
    assert!(cx.read_from_clipboard().is_none());
    app.choose(cx, "request-more", "复制 cURL…");
    cx.simulate_prompt_answer("复制");
    cx.run_until_parked();
    let copied = cx.read_from_clipboard().unwrap().text().unwrap();
    assert!(copied.contains("old") && !copied.contains("invalid-marker"));
    app.dispatch(cx, DesktopCommand::ReplaySelected);
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("replay-method").focused(), Some(true));
        w.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(app.window, |_, w, cx| {
        use gpui_kit::component::WindowExt;
        assert!(!w.has_active_dialog(cx));
    })
    .unwrap();
    app.click(cx, "replay");
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("replay-method").value(), Some("GET"));
        assert_eq!(w.find("replay-credentials").checked(), Some(false));
        assert!(w.find("replay-edited").visible());
    })
    .unwrap();
    app.click(cx, "replay-credentials");
    app.click(cx, "replay-original");
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("取消");
    app.wait(cx, |s| !s.ins.sending);
    app.click(cx, "replay");
    replace(&app, cx, "replay-method", "BAD METHOD");
    app.click(cx, "replay-edited");
    replace(&app, cx, "replay-method", "PATCH");
    replace(&app, cx, "replay-url", "file:///invalid");
    app.click(cx, "replay-edited");
    replace(&app, cx, "replay-url", &format!("http://{addr}/edited"));
    replace(&app, cx, "replay-headers", "{");
    app.click(cx, "replay-edited");
    app.wait(cx, |s| !s.ins.sending);
    assert!(received.lock().unwrap().is_empty());
    assert_eq!(store.blocking_lock().len(), 1);
    replace(
        &app,
        cx,
        "replay-headers",
        r#"{"Authorization":"Bearer invalid-marker","X-Test":["one","two"],"Content-Type":"text/plain","Host":"wrong.invalid","Content-Length":"999","Transfer-Encoding":"chunked"}"#,
    );
    app.click(cx, "replay-mode");
    replace(&app, cx, "replay-body", "edited");
    app.click(cx, "replay-credentials");
    app.click(cx, "replay-edited");
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("继续");
    app.wait(cx, |s| s.ins.rows.len() == 2 && s.ins.difference.is_some());
    let first = cx.update(|cx| app.view.read(cx).ins.selected.clone());
    {
        let data = received.lock().unwrap();
        assert_eq!(data.len(), 1);
        let wire = &data[0];
        assert!(wire.starts_with("patch /edited http/1.1"));
        assert!(wire.contains("authorization: bearer invalid-marker"));
        assert!(wire.contains("x-test: one") && wire.contains("x-test: two"));
        assert!(wire.contains(&format!("host: {addr}\r\n")));
        assert!(wire.contains("content-length: 6\r\n") && wire.ends_with("edited"));
        assert!(!wire.contains("transfer-encoding") && !wire.contains("wrong.invalid"));
    }
    app.click(cx, "diff-timing");
    app.wait(cx, |s| s.ins.tab == 3);
    app.click(cx, "diff-url");
    app.wait(cx, |s| s.ins.tab == 0 && s.ins.selected == first);
    // Overview keeps the method and URL on the selected session row.
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let row = w.find(first.clone());
        assert_eq!(row.selected(), Some(true));
        assert!(
            row.label()
                .unwrap()
                .contains(&format!("PATCH 201 http://{addr}/edited"))
        );
    })
    .unwrap();
    app.click(cx, "diff-response-body");
    app.wait(cx, |s| {
        s.ins.tab == 2 && s.ins.lines.iter().any(|line| line == "edited")
    });
    app.click(cx, "diff-body");
    app.wait(cx, |s| {
        s.ins.tab == 1 && s.ins.lines.iter().any(|line| line == "edited")
    });
    app.click(cx, "replay");
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("replay-credentials").checked(), Some(false));
    })
    .unwrap();
    app.click(cx, "replay-original");
    app.wait(cx, |s| {
        s.ins.rows.len() == 3 && s.ins.difference.is_some() && s.ins.selected != first
    });
    let second = cx.update(|cx| app.view.read(cx).ins.selected.clone());
    for id in [&first, &second] {
        let record = store.blocking_lock().get_by_id(id).unwrap();
        let child = record.as_proxy().unwrap();
        assert_eq!(child.metadata.replay_of.as_ref(), Some(&root));
        assert_eq!(child.response.as_ref().unwrap().status_code, 201);
        assert_eq!(
            crate::body::bytes(child.response.as_ref().unwrap().body.as_ref().unwrap()).unwrap(),
            b"edited"
        );
    }
    // Both descendants match PATCH. Navigation must still find the hidden WS root.
    app.click(cx, "filters");
    app.click(cx, "advanced");
    app.click(cx, "methods");
    app.wait(cx, |s| s.ins.choices.iter().any(|v| v.0 == "PATCH"));
    app.click(cx, "filter-Method-PATCH");
    app.wait(cx, |s| s.ins.matched == 2);
    app.click(cx, "filters");
    replace(&app, cx, "traffic-query", "hide-this-thread");
    app.wait(cx, |s| s.ins.rows.is_empty());
    app.click(cx, "replay-prev");
    app.wait(cx, |s| {
        s.ins.selected == first && s.ins.difference.is_some()
    });
    app.click(cx, "replay-next");
    app.wait(cx, |s| {
        s.ins.selected == second && s.ins.difference.is_some()
    });
    app.click(cx, "replay-root");
    app.wait(cx, |s| s.ins.selected == root && s.ins.record.is_some());
    app.dispatch(cx, DesktopCommand::ClearSearch);
    app.wait(cx, |s| s.ins.matched == 2 && s.ins.selected == root);
    app.click(cx, "filters");
    app.click(cx, "advanced");
    app.click(cx, "reset-filters");
    app.wait(cx, |s| s.ins.rows.len() == 3 && s.ins.selected == root);
    app.click(cx, "filters");
    app.click(cx, "replay");
    app.click(cx, "replay-original");
    app.wait(cx, |s| s.ins.rows.len() == 4 && s.ins.difference.is_some());
    let data = received.lock().unwrap();
    assert_eq!(data.len(), 3);
    assert!(data[1].starts_with("patch /edited ") && data[1].ends_with("edited"));
    assert!(data[2].starts_with("get /source?q=a%20b "));
    assert!(!data[2].contains("upgrade"));
    assert!(!data[1..].iter().any(|v| v.contains("invalid-marker")));
    assert_eq!(app.owner.gateway.state().as_str(), "idle");
    echo.abort();
}

#[gpui_kit::test]
fn incomplete_upload_requires_replacement_but_empty_chunked_is_valid(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    let listener = app
        .runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let received = Arc::new(Mutex::new(Vec::new()));
    let echo = app.runtime.spawn(echo(listener, received.clone()));
    let store = &app.owner.state.traffic_store;
    for (ix, case) in [
        "legacy-length",
        "legacy-chunked",
        "omitted",
        "prefix",
        "binary-prefix",
        "empty",
    ]
    .into_iter()
    .enumerate()
    {
        let mut source = proxy::mock::create_mock_traffic_records().remove(0);
        let id = source.id.clone();
        let r = &mut source.request;
        r.uri = format!("http://{addr}/echo");
        r.method = "POST".into();
        r.content_type = Some("text/plain".into());
        r.content_length = None;
        r.headers = std::collections::HashMap::from([
            ("Content-Type".into(), vec!["text/plain".into()]),
            ("Authorization".into(), vec!["Bearer invalid-marker".into()]),
        ]);
        r.body = match case {
            "legacy-length" => {
                r.content_length = Some(16 * 1024 * 1024 + 4);
                None
            }
            "legacy-chunked" | "empty" => {
                r.headers
                    .insert("tRaNsFeR-EnCoDiNg".into(), vec!["chunked".into()]);
                (case == "empty").then(proxy::BodyRecord::empty)
            }
            "omitted" => Some(proxy::BodyRecord {
                truncated: true,
                ..proxy::BodyRecord::empty()
            }),
            "prefix" => Some(proxy::BodyRecord::new_text("prefix".into(), true)),
            "binary-prefix" => Some(proxy::BodyRecord::new_base64(&[0xff, 0x00], true)),
            _ => unreachable!(),
        };
        store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(source)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == id));
        app.click(cx, id.clone());
        app.wait(cx, |s| s.ins.selected == id && s.ins.record.is_some());
        if case != "empty" {
            cx.update(|cx| {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("keep me".into()))
            });
            app.choose(cx, "request-more", "复制 cURL…");
            assert!(!cx.has_pending_prompt());
            assert_eq!(
                cx.read_from_clipboard().unwrap().text().as_deref(),
                Some("keep me")
            );
        }
        app.click(cx, "replay");
        let (replacement, expected): (&str, &[u8]) = match case {
            "binary-prefix" => ("AFhZ/w==", &[0, b'X', b'Y', 0xff]),
            "empty" => ("", b""),
            _ => ("Mix-完整", "Mix-完整".as_bytes()),
        };
        if case == "empty" {
            app.click(cx, "replay-original");
        } else {
            app.click(cx, "replay-edited");
            app.wait(cx, |s| !s.ins.sending);
            assert_eq!(
                received.lock().unwrap().len(),
                ix,
                "unchanged request sent for {case}"
            );
            cx.update_window(app.window, |_, w, cx| {
                w.render_frame(cx);
                assert_eq!(w.find("replay-original").disabled(), Some(true));
                let warning = w.find("replay-body-warning");
                assert!(warning.visible());
                let expected = match case {
                    "omitted" => "未保存",
                    "prefix" | "binary-prefix" => "已截断",
                    _ => "无法确认",
                };
                assert!(warning.label().is_some_and(|text| text.contains(expected)));
            })
            .unwrap();
            if case == "prefix" {
                replace(&app, cx, "replay-body", "prefix");
                app.click(cx, "replay-edited");
                app.wait(cx, |s| !s.ins.sending);
                assert_eq!(received.lock().unwrap().len(), ix);
            }
            replace(&app, cx, "replay-body", replacement);
            app.click(cx, "replay-edited");
        }
        app.wait(cx, |s| {
            !s.ins.sending && s.ins.selected != id && s.ins.record.is_some()
        });
        let data = received.lock().unwrap();
        assert_eq!(data.len(), ix + 1);
        let wire = &data[ix];
        assert!(!wire.contains("invalid-marker") && !wire.contains("transfer-encoding"));
        if !expected.is_empty() {
            assert!(wire.contains(&format!("content-length: {}\r\n", expected.len())));
        }
        cx.update(|cx| {
            let view = app.view.read(cx);
            let child = view.ins.record.as_ref().unwrap().as_proxy().unwrap();
            let body = child.response.as_ref().unwrap().body.as_ref().unwrap();
            assert!(crate::body::bytes(body).unwrap() == expected);
        });
        eprintln!("case={case} requests=1 echoed_bytes={}", expected.len());
    }
    echo.abort();
    assert_eq!(app.owner.gateway.state().as_str(), "idle");
}
