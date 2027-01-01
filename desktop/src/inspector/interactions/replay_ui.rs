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

pub(super) fn replace(app: &Harness, cx: &mut TestAppContext, id: &'static str, text: &str) {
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
    cx.update_window(app.window, |_, w, cx| {
        use gpui_kit::component::WindowExt;
        w.clear_notifications(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.background_executor
        .advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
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
        assert!(w.try_find("run").is_none());
        assert!(w.try_find("system-proxy").is_none());
        assert!(w.try_find("github").is_none());
        assert!(w.find("locale").visible());
        assert!(w.find("theme").visible());
        assert!(w.find("notifications").visible());
    })
    .unwrap();
    app.click(cx, "replay-credentials");
    replace(&app, cx, "replay-method", "PUT");
    app.click(cx, "replay-original");
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("取消");
    app.wait(cx, |s| !s.ins.sending);
    assert!(received.lock().unwrap().is_empty());
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("replay-original").focused(), Some(true));
        assert_eq!(w.find("replay-method").value(), Some("PUT"));
        assert_eq!(w.find("replay-credentials").checked(), Some(true));
        w.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    app.click(cx, "replay");
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("replay-method").value(), Some("PUT"));
    })
    .unwrap();
    replace(&app, cx, "replay-method", "BAD METHOD");
    app.click(cx, "replay-edited");
    replace(&app, cx, "replay-method", "PATCH");
    replace(&app, cx, "replay-url", "file:///invalid");
    app.click(cx, "replay-edited");
    replace(&app, cx, "replay-url", &format!("http://{addr}/edited"));
    app.click(cx, "replay-mode");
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
    app.click(cx, "replay-tab-body");
    app.click(cx, "replay-credentials");
    replace(&app, cx, "replay-body", "edited");
    app.click(cx, "replay-edited");
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("取消");
    app.wait(cx, |s| !s.ins.sending);
    assert!(received.lock().unwrap().is_empty());
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("replay-edited").focused(), Some(true));
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("继续");
    app.wait(cx, |s| {
        s.ins.rows.len() == 2 && !s.ins.sending && s.ins.selected == root
    });
    app.click(cx, "replay-cancel");
    app.click(cx, "replay-next");
    app.wait(cx, |s| s.ins.selected != root && s.ins.record.is_some());
    app.click(cx, "replay-compare");
    app.wait(cx, |s| s.ins.difference.is_some());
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
    app.wait(cx, |s| s.ins.rows.len() == 3 && !s.ins.sending);
    app.click(cx, "replay-cancel");
    app.click(cx, "replay-next");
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
    app.wait(cx, |s| s.ins.library.results.counts.contains_key(&0));
    app.click(cx, "filter-Method-PATCH");
    app.click(cx, "apply-once");
    app.wait(cx, |s| s.ins.matched == 2);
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
    let return_label = cx.update(|cx| {
        app.view
            .read(cx)
            .locale()
            .text("Back to replay", "返回重放")
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let back = w.find("replay-return");
        assert!(back.visible());
        assert_eq!(back.label(), Some(return_label));
        assert_eq!(back.bounds().size.width, px(32.));
        assert_eq!(back.bounds().size.height, px(32.));
        w.hover("replay-return", cx);
    })
    .unwrap();
    app.click(cx, "replay-return");
    app.wait(cx, |s| {
        s.ins.selected == second && s.ins.record.is_some() && s.ins.return_to.is_none()
    });
    app.click(cx, "replay-root");
    app.wait(cx, |s| {
        s.ins.selected == root && s.ins.record.is_some() && s.ins.return_to.is_some()
    });
    app.dispatch(cx, DesktopCommand::ClearSearch);
    app.wait(cx, |s| s.ins.matched == 2 && s.ins.selected == root);
    app.click(cx, "reset-filters");
    app.wait(cx, |s| s.ins.rows.len() == 3 && s.ins.selected == root);
    app.click(cx, "replay");
    app.click(cx, "replay-original");
    app.wait(cx, |s| s.ins.rows.len() == 4 && !s.ins.sending);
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
            !s.ins.sending && s.ins.selected == id && s.ins.rows.len() == 2 * (ix + 1)
        });
        let data = received.lock().unwrap();
        assert_eq!(data.len(), ix + 1);
        let wire = &data[ix];
        assert!(!wire.contains("invalid-marker") && !wire.contains("transfer-encoding"));
        if !expected.is_empty() {
            assert!(wire.contains(&format!("content-length: {}\r\n", expected.len())));
        }
        app.click(cx, "replay-cancel");
        {
            let records = store.blocking_lock();
            let child = records.hot_records()[0].as_proxy().unwrap();
            let body = child.response.as_ref().unwrap().body.as_ref().unwrap();
            assert!(crate::body::bytes(body).unwrap() == expected);
        }
        eprintln!("case={case} requests=1 echoed_bytes={}", expected.len());
    }
    echo.abort();
    assert_eq!(app.owner.gateway.state().as_str(), "idle");
}

#[gpui_kit::test]
fn minimum_window_keeps_replay_actions_visible_and_tabbable(cx: &mut TestAppContext) {
    let app = Harness::sized(cx, 880., 540.);
    let record = proxy::mock::create_mock_traffic_records().remove(0);
    let id = record.id.clone();
    app.owner
        .state
        .traffic_store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| !s.ins.rows.is_empty());
    app.click(cx, id);
    app.wait(cx, |s| s.ins.record.is_some());
    for _ in 0..2 {
        app.dispatch(cx, DesktopCommand::ReplaySelected);
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.find("replay-method").focused(), Some(true));
            for id in ["replay-cancel", "replay-original", "replay-edited"] {
                let action = w.find(id);
                assert!(
                    action.visible() && action.bounds().bottom() <= px(540.),
                    "{id} {:?}",
                    action.bounds()
                );
                assert!(action.bounds().left() >= px(0.) && action.bounds().right() <= px(880.));
            }
        })
        .unwrap();
        let mut reached = Vec::new();
        for _ in 0..60 {
            cx.update_window(app.window, |_, w, cx| {
                w.press("tab", cx);
                for id in ["replay-cancel", "replay-original", "replay-edited"] {
                    if w.find(id).focused() == Some(true) && !reached.contains(&id) {
                        reached.push(id);
                    }
                }
            })
            .unwrap();
            cx.run_until_parked();
            if reached.len() == 3 {
                break;
            }
        }
        cx.update_window(app.window, |_, w, cx| {
            assert_eq!(reached.len(), 3, "{reached:?}");
            w.press("shift-tab", cx);
            w.press("escape", cx);
        })
        .unwrap();
        cx.run_until_parked();
        app.click(cx, "locale");
    }
}

#[gpui_kit::test]
fn discarded_selection_cannot_resume_or_authorize_a_replay(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    let listener = app
        .runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let received = Arc::new(Mutex::new(Vec::new()));
    let server = app.runtime.spawn(echo(listener, received.clone()));
    for id in ["source-a", "source-b"] {
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        record.id = id.into();
        record.request.method = "GET".into();
        record.request.uri = format!("http://{addr}/{id}");
        record.request.host = Some(addr.to_string());
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
    }
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    app.click(cx, "source-a");
    app.wait(cx, |s| s.ins.record.is_some());
    app.click(cx, "replay");
    replace(
        &app,
        cx,
        "replay-url",
        &format!("http://{addr}/draft?token=synthetic"),
    );
    app.click(cx, "replay-credentials");
    app.click(cx, "replay-edited");
    assert!(cx.has_pending_prompt());
    let (question, detail) = cx.pending_prompt().unwrap();
    assert!(question.contains(&addr.to_string()));
    assert!(!question.contains("draft") && !question.contains("synthetic") && detail.is_empty());
    // Simulate selection invalidation while AppKit still owns the pending answer.
    cx.update_window(app.window, |_, w, cx| {
        app.view
            .update(cx, |s, cx| s.select_detail("source-b".into(), w, cx))
    })
    .unwrap();
    app.wait(cx, |s| {
        s.ins.selected == "source-b" && s.ins.record.is_some()
    });
    cx.simulate_prompt_answer("继续");
    app.wait(cx, |s| !s.ins.sending);
    assert!(received.lock().unwrap().is_empty());
    for id in ["source-b", "source-a"] {
        app.click(cx, id);
        app.wait(cx, |s| s.ins.selected == id && s.ins.record.is_some());
        app.click(cx, "replay");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.find("replay-credentials").checked(), Some(false));
            assert_eq!(
                w.find("replay-url").value(),
                Some(format!("http://{addr}/{id}").as_str())
            );
            w.press("escape", cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    assert!(received.lock().unwrap().is_empty());
    server.abort();
}

fn replay_fixture(app: &Harness, cx: &mut TestAppContext, addr: std::net::SocketAddr) {
    for id in ["a", "b"] {
        let mut r = proxy::mock::create_mock_traffic_records().remove(0);
        r.id = id.into();
        r.request.method = "POST".into();
        r.request.uri = format!("http://{addr}/q?x=%2f&&x=b&flag&token=synthetic&a=&");
        r.request.host = Some(addr.to_string());
        r.request.headers = std::collections::HashMap::from([
            ("X-Test".into(), vec!["one".into(), "two".into()]),
            ("Content-Type".into(), vec!["application/json".into()]),
        ]);
        r.request.body = Some(proxy::BodyRecord::new_text("{}".into(), false));
        r.request.content_length = Some(2);
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(r)));
    }
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    app.click(cx, "a");
    app.wait(cx, |s| s.ins.record.is_some());
    app.dispatch(cx, DesktopCommand::ReplaySelected);
    cx.run_until_parked();
}

fn press(app: &Harness, cx: &mut TestAppContext, key: &str) {
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        w.press(key, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn linked_query_header_rows_undo_and_drafts_follow_stable_source(cx: &mut TestAppContext) {
    let app = Harness::sized(cx, 880., 540.);
    let listener = app
        .runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let received = Arc::new(Mutex::new(Vec::new()));
    let server = app.runtime.spawn(echo(listener, received.clone()));
    replay_fixture(&app, cx, addr);
    app.click(cx, "replay-credentials");
    replace(&app, cx, "replay-method", "PATCH");
    replace(&app, cx, "header-value-2", "three");
    app.click(cx, "replay-tab-params");
    replace(&app, cx, "param-value-2", "c&d");
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(
            w.find("replay-url").value(),
            Some(format!("http://{addr}/q?x=%2f&&x=c%26d&flag&token=synthetic&a=&").as_str())
        );
        assert_eq!(w.find("replay-credentials").checked(), Some(false));
    })
    .unwrap();
    app.click(cx, "replay-tab-body");
    let payload = r#"{"字":"好"}"#;
    replace(&app, cx, "replay-body", payload);
    app.click(cx, "replay-encoding");
    app.click(cx, "replay-encoding");
    app.click(cx, "replay-format");
    press(&app, cx, "secondary-z");
    press(&app, cx, "secondary-s");
    assert!(!cx.did_prompt_for_new_path());
    app.click(cx, "replay-credentials");
    app.click(cx, "replay-edited");
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("取消");
    app.wait(cx, |s| !s.ins.sending);
    assert!(received.lock().unwrap().is_empty());
    press(&app, cx, "escape");
    for (id, method) in [("b", "POST"), ("a", "PATCH")] {
        app.click(cx, id);
        app.wait(cx, |s| s.ins.record.is_some() && s.ins.selected == id);
        app.dispatch(cx, DesktopCommand::ReplaySelected);
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.find("replay-method").value(), Some(method));
            assert_eq!(w.find("replay-credentials").checked(), Some(false));
        })
        .unwrap();
        if id == "b" {
            app.click(cx, "replay-cancel");
        }
    }
    app.click(cx, "replay-body");
    press(&app, cx, "secondary-enter");
    app.wait(cx, |s| !s.ins.sending && s.ins.rows.len() == 3);
    {
        let requests = received.lock().unwrap();
        assert_eq!(requests.len(), 1);
        let request = &requests[0];
        assert!(request.starts_with("patch /q?x=%2f&&x=c%26d&flag&a=& http/1.1"));
        assert!(request.contains("x-test: one\r\nx-test: three\r\n"));
        assert!(request.ends_with(payload));
        assert!(request.contains(&format!("content-length: {}\r\n", payload.len())));
        eprintln!(
            "cancel=0 confirmed_without_credentials=1 utf8_bytes={} ordered_headers=2",
            payload.len()
        );
    }
    app.click(cx, "replay-original");
    app.wait(cx, |s| !s.ins.sending && s.ins.rows.len() == 4);
    let requests = received.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[1].starts_with("post /q?x=%2f&&x=b&flag&a=& ") && requests[1].ends_with("{}"));
    drop(requests);
    app.click(cx, "replay-older");
    app.wait(cx, |s| !s.ins.sending);
    app.click(cx, "replay-cancel");
    app.owner
        .state
        .traffic_store
        .blocking_lock()
        .clear()
        .expect("clear test store");
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.drafts.is_empty() && s.ins.selected.is_empty());
    server.abort();
}

#[gpui_kit::test]
fn replay_failure_retry_reconfirms_and_cancellation_rejects_late_result(cx: &mut TestAppContext) {
    let app = Harness::sized(cx, 880., 540.);
    let listener = app
        .runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap();
    replay_fixture(&app, cx, addr);
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    use std::sync::atomic::Ordering::SeqCst;
    let accepts = count.clone();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let job = app.runtime.spawn(async move {
        for i in 0..3 {
            let (mut stream, peer) = listener.accept().await.unwrap();
            assert!(peer.ip().is_loopback());
            let mut data = [0; 4096];
            assert!(stream.read(&mut data).await.unwrap() > 0);
            accepts.fetch_add(1, SeqCst);
            if i <= 1 {
                assert!(data.starts_with(b"PATCH "));
            }
            if i == 0 {
                continue;
            }
            if i == 2 {
                let _ = rx.await;
                let _ = stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                    .await;
                break;
            }
            tokio::time::sleep(Duration::from_millis(18)).await;
            stream.write_all(
                b"HTTP/1.1 201 Created\r\nServer-Timing: backend;dur=7.1\r\nContent-Length: 2\r\nConnection: close\r\n\r\na",
            ).await.unwrap();
            // Keep ample margin over the 23ms download assertion so scheduler
            // stalls between writing headers and observing them cannot shrink
            // the measured body transfer below the threshold.
            tokio::time::sleep(Duration::from_millis(100)).await;
            stream.write_all(b"b").await.unwrap();
        }
    });
    replace(&app, cx, "replay-method", "PATCH");
    app.click(cx, "replay-credentials");
    app.click(cx, "replay-edited");
    cx.simulate_prompt_answer("继续");
    app.wait(cx, |s| !s.ins.sending);
    assert_eq!(count.load(SeqCst), 1);
    cx.update_window(app.window, |_, w, cx| {
        assert!(w.notifications(cx).is_empty())
    })
    .unwrap();
    cx.background_executor
        .advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("replay-retry").focused(), Some(true));
        assert_eq!(w.find("replay-method").value(), Some("PATCH"));
    })
    .unwrap();
    press(&app, cx, "enter");
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("取消");
    app.wait(cx, |s| !s.ins.sending);
    assert_eq!(count.load(SeqCst), 1);
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("replay-retry").focused(), Some(true));
    })
    .unwrap();
    replace(&app, cx, "replay-method", "PUT");
    app.click(cx, "replay-credentials");
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let retry = w.find("replay-retry");
        let name = retry.label().unwrap();
        assert!(name.contains("PATCH") && name.contains(&format!("http://{addr}")));
        assert!(!name.contains("PUT"));
        assert_eq!(w.find("replay-credentials").checked(), Some(false));
    })
    .unwrap();
    app.click(cx, "replay-retry");
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("继续");
    cx.run_until_parked();
    // Drive the runtime continuously until the replay record is stored. Polling
    // through Harness::wait only runs one yield_now per 2ms UI poll, which adds
    // enough observation lag to mask the upstream body delay.
    app.runtime.block_on(async {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
        loop {
            let recorded = app
                .owner
                .state
                .traffic_store
                .lock()
                .await
                .hot_records()
                .iter()
                .filter_map(|r| r.as_proxy())
                .any(|r| r.metadata.replay_of.is_some());
            if recorded {
                break;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out waiting for retry replay record"
            );
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    });
    app.wait(cx, |s| s.ins.rows.len() == 3 && !s.ins.sending);
    {
        let store = app.owner.state.traffic_store.blocking_lock();
        let child = store
            .hot_records()
            .iter()
            .filter_map(|r| r.as_proxy())
            .find(|r| r.metadata.replay_of.is_some())
            .unwrap();
        let n = child.timing.network.as_ref().unwrap();
        let head = n.headers.unwrap();
        let download = n.download.unwrap();
        assert!(head.end >= 15_000 && download.duration().unwrap() >= 23_000);
        assert_eq!((head.end, download.end), (download.start, n.total));
        assert_eq!(child.timing.total_duration_ms, Some(n.total / 1000));
        assert_eq!(
            child.timing.response_time,
            Some(child.timing.start_time + head.end / 1000)
        );
        assert_eq!(n.server, vec![("backend".into(), 7.1)]);
        assert!(n.download_bytes.is_none() && n.wait.is_none() && n.dns.is_none());
        assert_eq!(
            child.response.as_ref().unwrap().body.as_ref().unwrap().size,
            2
        );
        eprintln!(
            "retry headers={}us, EOF={}us, observed body=2, upstream transfer unknown",
            head.end, n.total
        );
    }
    assert_eq!(count.load(SeqCst), 2);
    // The draft remains unchecked after retrying the frozen credentialed request.
    app.click(cx, "replay-edited");
    app.wait(cx, |s| s.ins.sending && count.load(SeqCst) == 3);
    app.click(cx, "replay-stop");
    app.wait(cx, |s| !s.ins.sending);
    tx.send(()).unwrap();
    app.runtime.block_on(job).unwrap();
    cx.run_until_parked();
    assert_eq!(app.owner.state.traffic_store.blocking_lock().len(), 3);
    eprintln!("failure=1 retry_cancel=0 retry_confirm=1 cancelled_inflight=1 late_records=0");
}

#[gpui_kit::test]
fn late_results_after_resend_switch_and_close_never_publish(cx: &mut TestAppContext) {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    let app = Harness::sized(cx, 880., 540.);
    let listener = app
        .runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let accepted = count.clone();
    let (release, mut pending) = tokio::sync::mpsc::channel::<()>(3);
    let job = app.runtime.spawn(async move {
        let mut held = Vec::new();
        for ix in 0..4 {
            let (mut stream, peer) = listener.accept().await.unwrap();
            assert!(peer.ip().is_loopback());
            let mut buf = [0; 4096];
            assert!(stream.read(&mut buf).await.unwrap() > 0);
            accepted.fetch_add(1, SeqCst);
            if ix == 1 {
                stream
                    .write_all(
                        b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    )
                    .await
                    .unwrap();
            } else {
                held.push(stream);
            }
            if ix > 0 {
                pending.recv().await.unwrap();
                let mut old = held.remove(0);
                let _ = old
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
            }
        }
    });
    replay_fixture(&app, cx, addr);
    app.click(cx, "replay-edited");
    app.wait(cx, |s| s.ins.sending && count.load(SeqCst) == 1);
    app.click(cx, "replay-stop");
    app.click(cx, "replay-edited");
    app.wait(cx, |s| !s.ins.sending && s.ins.rows.len() == 3);
    release.try_send(()).unwrap();
    app.click(cx, "replay-original");
    app.wait(cx, |s| s.ins.sending && count.load(SeqCst) == 3);
    cx.update_window(app.window, |_, w, cx| {
        app.view
            .update(cx, |s, cx| s.select_detail("b".into(), w, cx))
    })
    .unwrap();
    release.try_send(()).unwrap();
    app.wait(cx, |s| {
        s.ins.selected == "b" && s.ins.record.is_some() && !s.ins.sending
    });
    app.dispatch(cx, DesktopCommand::ReplaySelected);
    app.click(cx, "replay-original");
    app.wait(cx, |s| s.ins.sending && count.load(SeqCst) == 4);
    cx.update_window(app.window, |_, w, _| w.remove_window())
        .unwrap();
    cx.run_until_parked();
    release.try_send(()).unwrap();
    app.runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(3), job)
            .await
            .unwrap()
            .unwrap();
        tokio::time::sleep(Duration::from_millis(30)).await;
    });
    cx.run_until_parked();
    assert_eq!(app.owner.state.traffic_store.blocking_lock().len(), 3);
    eprintln!(
        "accepted=4 resend_published=1 late_after_cancel=0 late_after_switch=0 late_after_close=0"
    );
}

#[gpui_kit::test]
fn joint_copy_once_and_stale_selection_does_not_receive_clipboard(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt;
    let app = Harness::sized(cx, 1220., 790.);
    let original = format!("safe text {}\r\nEND", "联验".repeat(320));
    for id in ["copy-ok", "copy-binary"] {
        let mut r = proxy::mock::create_mock_traffic_records().remove(0);
        r.id = id.into();
        r.request.headers.clear();
        r.request.content_type = Some("text/plain".into());
        r.request.body = Some(if id == "copy-ok" {
            proxy::BodyRecord::new_text(original.clone(), false)
        } else {
            proxy::BodyRecord::new_base64(&[0, 255, 0], false)
        });
        r.request.content_length = Some(r.request.body.as_ref().unwrap().size as u64);
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(r)));
    }
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    for (ix, id) in ["copy-ok", "copy-binary", "copy-ok"]
        .into_iter()
        .enumerate()
    {
        app.click(cx, id);
        app.wait(cx, |s| s.ins.selected == id && s.ins.record.is_some());
        app.click(cx, "Request");
        app.wait(cx, |s| {
            s.ins.tab == 1 && (!s.ins.lines.is_empty() || s.ins.formatted.error.is_some())
        });
        cx.update(|cx| cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("before".into())));
        if ix == 0 {
            app.click(cx, "body-wrap");
            app.click(cx, "body-wrap");
            eprintln!(
                "copy after wrapping twice, original bytes={}",
                original.len()
            );
        }
        let total = app.events.borrow().len();
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            w.click("Copy body", cx);
            if ix == 2 {
                app.view
                    .update(cx, |s, cx| s.select_detail("copy-binary".into(), w, cx));
            }
        })
        .unwrap();
        let mut cards = 0;
        for _ in 0..50 {
            app.runtime.block_on(tokio::task::yield_now());
            cx.run_until_parked();
            cards = cx
                .update_window(app.window, |_, w, cx| {
                    w.render_frame(cx);
                    w.notifications(cx).len()
                })
                .unwrap();
            if cards > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        assert_eq!(cards, usize::from(ix != 2));
        let observed = app.events.borrow();
        let notices = observed[total..]
            .iter()
            .filter_map(|e| {
                if let WorkspaceEvent::Notice(message) = e {
                    Some(message)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(notices.len(), usize::from(ix == 1));
        assert!(notices.iter().all(|msg| !msg.contains("safe text")
            && !msg.contains("copy-binary")
            && !msg.contains("255")));
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some(if ix == 0 { original.as_str() } else { "before" })
        );
        eprintln!(
            "copy_case={ix} toast_count={cards} error_event_count={}",
            notices.len()
        );
        drop(observed);
        cx.update_window(app.window, |_, w, cx| w.clear_notifications(cx))
            .unwrap();
        cx.run_until_parked();
        cx.background_executor.advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn replay_table_focus_and_geometry_survive_appearance_switch(cx: &mut TestAppContext) {
    for (width, height) in [(880., 540.), (1024., 640.), (1220., 790.)] {
        let app = Harness::sized(cx, width, height);
        replay_fixture(&app, cx, "127.0.0.1:3000".parse().unwrap());
        app.click(cx, "header-key-1");
        press(&app, cx, "tab");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.find("header-value-1").focused(), Some(true));
            let method = w.find("replay-method").bounds();
            assert_eq!(method.size.height, px(37.));
            for id in ["replay-edited", "replay-url"] {
                let bounds = w.find(id).bounds();
                assert_eq!(
                    (bounds.top(), bounds.bottom()),
                    (method.top(), method.bottom())
                );
            }
            let cell = w.find("header-value-1").bounds();
            assert_eq!(
                w.find("header-value-2").bounds().top() - cell.top(),
                px(39.)
            );
            let value = w.find("header-value-1").value().unwrap().to_owned();
            w.click("theme", cx);
            w.render_frame(cx);
            let input = w.find("header-value-1");
            assert_eq!(input.focused(), Some(true));
            assert_eq!(input.value(), Some(value.as_str()));
            assert_eq!(input.bounds(), cell);
        })
        .unwrap();
    }
}
