use super::{Device, Locale, SYSTEM_EXTENSION_DEVICE, details, packet};
use crate::{DesktopCommand, mount};
use gpui_kit::{
    AppContext, Context, Render, TestAppContext, Window, component::Root, prelude::IntoElement, px,
    size, test::TestWindowExt,
};
use qianlier::{
    Backend,
    model::traffic::{PacketField, ProtocolLayer, RawTraffic, TrafficRecord, TrafficStore},
    settings::DaoSettings,
};
use std::sync::Arc;

fn device(name: &str) -> Device {
    Device {
        name: name.into(),
        description: String::new(),
        active: false,
        available: None,
    }
}

#[gpui_kit::test]
fn capture_controls_separate_filters_and_reject_active_service(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let backend = runtime.block_on(async { Arc::new(Backend::for_ui_tests()) });
    cx.update(gpui_kit::init);
    let mut workspace = None;
    let window = cx.open_window(size(px(880.), px(540.)), |w, cx| {
        let view = mount(
            backend.clone(),
            runtime.handle().clone(),
            DaoSettings::default(),
            w,
            cx,
        );
        // Hold enumeration in flight and supply its result locally. No pcap
        // interface is opened and no macOS preference is queried.
        view.update(cx, |s, _| s.pages.capture.loading = true);
        workspace = Some(view.clone());
        Root::new(view, w, cx)
    });
    let view = workspace.unwrap();
    cx.update_window(window.into(), |_, w, cx| {
        w.render_frame(cx);
        w.click("Capture", cx);
        assert_eq!(w.find("capture-interface").disabled(), Some(true));
        assert_eq!(w.find("capture-run").disabled(), Some(true));
        // The title-bar run control is the global proxy toggle, not capture.
        assert_ne!(w.find("run").disabled(), Some(true));
        w.click("capture-run", cx);
        view.update(cx, |s, cx| {
            assert!(!s.pages.capture.starting.get());
            s.pages.capture.loaded(Ok(vec![]), w, cx);
            assert!(!s.can_toggle(cx));
            assert!(s.can_toggle_proxy());
            assert!(!s.pages.capture.starting.get());
        });
        w.render_frame(cx);
        assert_eq!(w.find("capture-run").disabled(), Some(true));
        w.click("capture-run", cx);
        view.update(cx, |s, _| {
            assert!(!s.pages.capture.starting.get());
            assert!(s.proxy_pending.is_none());
        });
        let picker = w.find("capture-interface").bounds();
        let bpf = w.find("capture-bpf").bounds();
        assert!(picker.right() < bpf.left());
        assert_eq!(picker.center().y, bpf.center().y);
        assert!(bpf.bottom() < w.find("traffic-query").bounds().top());
        view.update(cx, |s, cx| {
            s.pages.capture.loaded(
                Ok(vec![device("test0"), device(SYSTEM_EXTENSION_DEVICE)]),
                w,
                cx,
            );
            cx.notify();
        });
    })
    .unwrap();
    cx.update_window(window.into(), |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("capture-bpf").visible());
        assert_eq!(w.find("capture-run").disabled(), Some(true));
        assert_ne!(w.find("run").disabled(), Some(true));
        w.click("capture-bpf", cx);
        w.input("  tcp port 80  ", cx);
        w.click("traffic-query", cx);
        w.input("example", cx);
        w.click("capture-promiscuous", cx);
        w.within("capture-interface").click("input", cx);
        assert_eq!(w.find("capture-interface").expanded(), Some(true));
        w.press("down", cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window.into(), |_, w, cx| {
        w.render_frame(cx);
        let state = view.read(cx);
        assert_eq!(state.query.read(cx).value(), "example");
        let controls = state.pages.capture.controls.as_ref().unwrap();
        let request = controls.options(cx).unwrap();
        assert_eq!(request.device, "test0");
        assert_eq!(request.filter.as_deref(), Some("tcp port 80"));
        assert_eq!(request.promiscuous, Some(false));
        assert!(state.pages.capture.can_start(cx));
        assert_ne!(w.find("capture-run").disabled(), Some(true));
        assert_ne!(w.find("run").disabled(), Some(true));
        // A second window won the race to start a service.
        backend.state.service.blocking_lock().is_active = true;
        w.click("capture-run", cx);
        assert_eq!(w.find("capture-run").disabled(), Some(true));
        view.update(cx, |s, cx| {
            assert!(!s.can_toggle(cx));
            assert!(!s.can_toggle_proxy());
            s.dispatch(DesktopCommand::Start, w, cx);
            assert!(s.proxy_pending.is_none());
        });
        assert_eq!(w.find("capture-promiscuous").disabled(), Some(true));
        w.click("capture-promiscuous", cx);
    })
    .unwrap();
    for _ in 0..5 {
        runtime.block_on(tokio::task::yield_now());
        cx.run_until_parked();
    }
    cx.update_window(window.into(), |_, w, cx| {
        w.render_frame(cx);
        let page = &view.read(cx).pages.capture;
        assert!(page.error.is_some() && !page.starting.get());
        assert!(!page.controls.as_ref().unwrap().promiscuous);
        w.within("capture-interface").click("input", cx);
        assert_eq!(w.find("capture-interface").expanded(), Some(true));
        w.press("down", cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window.into(), |_, w, cx| {
        w.render_frame(cx);
        let page = &view.read(cx).pages.capture;
        let options = page.controls.as_ref().unwrap().options(cx).unwrap();
        assert_eq!(options.device, SYSTEM_EXTENSION_DEVICE);
        assert_eq!((options.filter, options.promiscuous), (None, None));
        assert!(w.try_find("capture-bpf").is_none());
        assert!(w.try_find("capture-promiscuous").is_none());
        assert_eq!(w.find("traffic-query").value(), Some("example"));
        view.update(cx, |s, cx| {
            assert!(s.pages.capture.can_start(cx));
            // Exercise the actual preflight with the fake active service.
            // Do not dispatch to any real capture device.
            s.toggle_capture(w, cx);
            assert!(s.pages.capture.starting.get());
        });
    })
    .unwrap();
    for _ in 0..5 {
        runtime.block_on(tokio::task::yield_now());
        cx.run_until_parked();
    }
    cx.update_window(window.into(), |_, w, cx| {
        view.update(cx, |s, cx| {
            let page = &mut s.pages.capture;
            assert!(page.error.is_some() && !page.starting.get());
            let unavailable: Device = serde_json::from_value(serde_json::json!({
                "name": SYSTEM_EXTENSION_DEVICE, "active": false, "available": false
            }))
            .unwrap();
            page.loaded(Ok(vec![unavailable.clone(), device("test0")]), w, cx);
            assert!(!page.can_start(cx));
            assert!(page.controls.as_ref().unwrap().selected(cx).is_none());
            assert!(s.can_toggle_proxy());
            s.toggle_capture(w, cx);
            assert!(!s.pages.capture.starting.get());
            s.pages.capture.loaded(Ok(vec![unavailable]), w, cx);
            assert!(!s.can_toggle(cx));
            for phase in ["Starting", "Stopping"] {
                s.status = phase.into();
                assert!(!s.can_toggle(cx));
            }
            s.status = "Running".into();
            assert!(s.can_toggle(cx));
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find("capture-interface").disabled(), Some(true));
        assert!(w.find("capture-extension-unavailable").visible());
        assert!(w.find("capture-no-interfaces").visible());
        assert_ne!(w.find("capture-run").disabled(), Some(true));
        w.click("capture-run", cx);
    })
    .unwrap();
    for _ in 0..5 {
        runtime.block_on(tokio::task::yield_now());
        cx.run_until_parked();
    }
    assert!(!backend.state.service.blocking_lock().is_active);
}

#[gpui_kit::test]
fn capture_title_run_controls_proxy_not_capture(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let backend = runtime.block_on(async { Arc::new(Backend::for_ui_tests()) });
    cx.update(gpui_kit::init);
    let mut workspace = None;
    let window = cx.open_window(size(px(880.), px(540.)), |w, cx| {
        let view = mount(
            backend.clone(),
            runtime.handle().clone(),
            DaoSettings::default(),
            w,
            cx,
        );
        view.update(cx, |s, cx| {
            s.pages.capture.loading = true;
            s.chinese = false;
            cx.notify();
        });
        workspace = Some(view.clone());
        Root::new(view, w, cx)
    });
    let view = workspace.unwrap();
    cx.update_window(window.into(), |_, w, cx| {
        w.render_frame(cx);
        w.click("Capture", cx);
        view.update(cx, |s, cx| {
            s.pages.capture.loaded(
                Ok(vec![device("test0"), device(SYSTEM_EXTENSION_DEVICE)]),
                w,
                cx,
            );
            cx.notify();
        });
        w.render_frame(cx);
        w.within("capture-interface").click("input", cx);
        w.press("down", cx);
        w.press("enter", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(window.into(), |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).pages.capture.can_start(cx));
        assert_eq!(w.find("run").label(), Some("Start proxy"));
        assert_eq!(w.find("capture-run").label(), Some("Start capture"));
        // A second service is active, so starting capture would fail and set
        // the capture error. The title-bar run control must start the proxy.
        backend.state.service.blocking_lock().is_active = true;
        w.click("run", cx);
        view.update(cx, |s, cx| {
            assert_eq!(s.proxy_pending, Some(crate::RunAction::Start));
            assert!(!s.pages.capture.starting.get());
            assert!(s.pages.capture.error.is_none());
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find("run").label(), Some("Starting…"));
    })
    .unwrap();
    for _ in 0..5 {
        runtime.block_on(tokio::task::yield_now());
        cx.run_until_parked();
    }
    cx.update_window(window.into(), |_, w, cx| {
        use gpui_kit::component::WindowExt;
        w.clear_notifications(cx);
        w.render_frame(cx);
        let page = &view.read(cx).pages.capture;
        assert!(!page.starting.get());
        assert!(page.error.is_none());
        assert!(view.read(cx).proxy_pending.is_none());
        view.update(cx, |s, cx| {
            s.status = "Running".into();
            s.running = Some(crate::events::Running {
                mode: qianlier::settings::NetworkMode::Proxy,
                ports: Some((58035, 58036)),
            });
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find("run").label(), Some("Stop proxy"));
        assert_eq!(w.find("capture-run").label(), Some("Stop capture"));
        assert_ne!(w.find("run").disabled(), Some(true));
        w.click("run", cx);
        view.update(cx, |s, cx| {
            assert!(matches!(
                s.proxy_pending,
                None | Some(crate::RunAction::Stop)
            ));
            assert!(!s.pages.capture.starting.get());
            assert!(s.pages.capture.error.is_none());
            cx.notify();
        });
    })
    .unwrap();
    for _ in 0..5 {
        runtime.block_on(tokio::task::yield_now());
        cx.run_until_parked();
    }
    cx.update_window(window.into(), |_, w, cx| {
        w.render_frame(cx);
        let page = &view.read(cx).pages.capture;
        assert!(!page.starting.get());
        assert!(page.error.is_none());
        assert!(
            !backend.state.service.blocking_lock().is_active,
            "status={} pending={:?} writing={} blocked={}",
            view.read(cx).status,
            view.read(cx).proxy_pending,
            view.read(cx).system_writing(),
            view.read(cx).stop_blocked(),
        );
    })
    .unwrap();
}

fn sample(bytes: &[u8]) -> RawTraffic {
    RawTraffic {
        timestamp: 42,
        source: "local".into(),
        destination: "example.test".into(),
        protocol: "UDP".into(),
        size: 16,
        captured_length: bytes.len() as u64,
        metadata: [("capture_source".into(), "network_extension".into())].into(),
        raw_bytes: bytes.to_vec(),
        truncated: true,
        layers: vec![
            ProtocolLayer {
                name: "IP".into(),
                summary: "v4".into(),
                offset: 0,
                length: 6,
                fields: vec![PacketField {
                    name: "Version".into(),
                    value: "4".into(),
                    offset: 0,
                    length: 1,
                }],
            },
            ProtocolLayer {
                name: "UDP".into(),
                summary: "Datagram".into(),
                offset: 6,
                length: 8,
                fields: vec![
                    PacketField {
                        name: "Port".into(),
                        value: "80".into(),
                        offset: 7,
                        length: 2,
                    },
                    PacketField {
                        name: "Tail".into(),
                        value: "…".into(),
                        offset: 9,
                        length: usize::MAX,
                    },
                    PacketField {
                        name: "Missing".into(),
                        value: "…".into(),
                        offset: usize::MAX,
                        length: 2,
                    },
                ],
            },
        ],
    }
}

// Supply accepted Inspector results to the production renderer. The shared
// Inspector tests independently exercise stale response rejection and reset.
struct DetailHost {
    record: Arc<TrafficRecord>,
    request: u64,
}
impl Render for DetailHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        details(self.record.clone(), 0, self.request, Locale::En)
    }
}

#[gpui_kit::test]
fn same_ms_aba_tree_hex_ascii_truncation_and_clipboard(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut store = TrafficStore::new_in(dir.path(), false, false);
    for bytes in [b"0123456789", b"ABCDEFGHIJ"] {
        store.add_traffic_record(TrafficRecord::Capture(sample(bytes)));
    }
    let rows = store.list_records();
    let (a, b) = (&rows[1].id, &rows[0].id);
    assert_ne!(a, b);
    let get = |id: &str| Arc::new(store.get_by_id(id).unwrap());
    let mut host = None;
    cx.update(gpui_kit::init);
    let window = cx.open_window(size(px(384.), px(510.)), |w, cx| {
        let view = cx.new(|_| DetailHost {
            record: get(a),
            request: 1,
        });
        host = Some(view.clone());
        Root::new(view, w, cx)
    });
    let view = host.unwrap();
    cx.update_window(window.into(), |_, w, cx| {
        w.render_frame(cx);
        w.click("field-1-0", cx);
        for ix in 0..10usize {
            for side in ["hex", "ascii"] {
                let cell = w.find((side, ix));
                assert!(cell.visible());
                assert_eq!(cell.checked() == Some(true), (7..9).contains(&ix));
            }
        }
        assert!(w.try_find(("hex", 10usize)).is_none());
        w.click("layer-1", cx);
        assert!(w.try_find("field-1-0").is_none());
        w.click(("ascii", 8usize), cx);
        assert_eq!(w.find("field-1-0").checked(), Some(true));
        assert_eq!(w.find(("hex", 7usize)).checked(), Some(true));
        w.click(("hex", 9usize), cx);
        assert_eq!(w.find("field-1-1").checked(), Some(true));
        assert_eq!(w.find(("ascii", 9usize)).checked(), Some(true));
        w.click("field-1-2", cx);
        assert_ne!(w.find(("ascii", 9usize)).checked(), Some(true));
        w.click("field-0-0", cx);
        w.click("copy-hex", cx);
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().unwrap(),
            "30 31 32 33 34 35 36 37 38 39"
        );
        w.render_frame(cx);
        assert_eq!(w.find(("hex", 0usize)).checked(), Some(true));
    })
    .unwrap();
    for (request, id, byte) in [(2, b, "41"), (3, a, "30")] {
        cx.update_window(window.into(), |_, w, cx| {
            view.update(cx, |v, cx| {
                v.request = request;
                v.record = get(id);
                cx.notify();
            });
            w.render_frame(cx);
            let first = w.find(("hex", 0usize));
            assert_ne!(first.checked(), Some(true));
            assert!(first.label().unwrap().ends_with(byte));
            w.click(("hex", 0usize), cx);
        })
        .unwrap();
    }
    cx.update_window(window.into(), |_, w, cx| {
        let mut raw = sample(&[0xff; 16384]);
        raw.size = 65535;
        raw.layers[1].fields[0].offset = 16382;
        view.update(cx, |v, cx| {
            v.request = 4;
            v.record = Arc::new(TrafficRecord::Capture(raw));
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find(("hex", 16383usize)).is_none());
        w.click("field-1-0", cx);
        assert_eq!(w.find(("hex", 16383usize)).checked(), Some(true));
        assert!(w.find(("ascii", 16382usize)).visible());
        assert!(w.try_find(("hex", 0usize)).is_none());
        for side in ["hex", "ascii"] {
            let last = w.find((side, 16383usize));
            assert!(last.visible());
            assert_eq!(last.label(), Some(format!("{side} 3FFF · FF").as_str()));
        }
        w.click("field-1-2", cx);
        assert_ne!(w.find(("hex", 16382usize)).checked(), Some(true));
        w.click(("ascii", 16383usize), cx);
        assert_eq!(w.find("field-1-0").checked(), Some(true));
        assert_eq!(w.find(("hex", 16382usize)).checked(), Some(true));
    })
    .unwrap();
    for (request, bytes) in [(5, vec![0xff; 65535]), (6, vec![])] {
        cx.update_window(window.into(), |_, w, cx| {
            let mut raw = sample(&bytes);
            raw.layers.clear();
            raw.protocol = "Unknown".into();
            view.update(cx, |v, cx| {
                v.request = request;
                v.record = Arc::new(TrafficRecord::Capture(raw));
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("layer-0").is_none());
            assert!(w.try_find(("hex", 65534usize)).is_none());
            if bytes.is_empty() {
                assert!(w.try_find("copy-hex").is_none());
                assert!(w.try_find(("hex", 0usize)).is_none());
            } else {
                w.click(("ascii", 1usize), cx);
                assert_eq!(w.find(("hex", 1usize)).checked(), Some(true));
                assert_ne!(w.find(("hex", 0usize)).checked(), Some(true));
            }
        })
        .unwrap();
    }
}

#[test]
fn summary_includes_origin_and_lengths_without_expanding_payload() {
    let summary = packet(&sample(&[0, 1, 2, 3, 4]));
    assert!(summary.contains("5 / 16 B"));
    assert!(summary.contains("system-extension"));
    assert!(!summary.contains("00 01 02"));
}

#[gpui_kit::test]
fn decoder_split_columns_keyboard_and_last_partial_line(cx: &mut TestAppContext) {
    use gpui_kit::point;
    cx.update(gpui_kit::init);
    for (width, height, columns) in [(1166., 258., 16usize), (826., 155., 8), (426., 96., 4)] {
        let window = cx.open_window(size(px(width), px(height)), |w, cx| {
            let mut raw = sample(&[0xaa; 65535]);
            raw.size = 65535;
            raw.layers[1].fields[1].offset = 65534;
            let host = cx.new(|_| DetailHost {
                record: Arc::new(TrafficRecord::Capture(raw)),
                request: 1,
            });
            Root::new(host, w, cx)
        });
        cx.update_window(window.into(), |_, w, cx| {
            w.render_frame(cx);
            w.render_frame(cx);
            let heading = w.find("packet-heading").bounds();
            let tree = w.find("packet-tree-pane").bounds();
            let bytes = w.find("packet-byte-pane").bounds();
            assert_eq!(heading.size.height, px(32.));
            assert_eq!(tree.right(), bytes.left());
            assert_eq!(heading.bottom(), tree.top());
            assert_eq!(bytes.bottom(), px(height));
            assert!((tree.size.width - px(width * 0.54)).abs() <= px(1.));
            for kind in ["hex", "ascii"] {
                let a = w.find((kind, 0usize)).bounds();
                let b = w.find((kind, columns - 1)).bounds();
                let c = w.find((kind, columns)).bounds();
                assert_eq!(a.top(), b.top());
                assert_eq!(a.left(), c.left());
                assert!(b.right() <= bytes.right());
                assert_eq!(c.top(), a.bottom());
            }
            w.click(("hex", 0usize), cx);
            w.press("end", cx);
            let last = w.find(("ascii", 65534usize));
            assert!(last.visible() && last.bounds().bottom() <= bytes.bottom());
            assert_eq!(last.checked(), Some(true));
            assert!(w.try_find(("hex", 65535usize)).is_none());
            assert_eq!(w.find("field-1-1").checked(), Some(true));
            w.press("home", cx);
            assert_eq!(w.find(("hex", 0usize)).checked(), Some(true));
            assert_eq!(w.find("field-0-0").checked(), Some(true));
            w.click("field-0-0", cx);
            w.press("left", cx);
            w.press("left", cx);
            assert!(w.try_find("field-0-0").is_none());
            w.press("right", cx);
            w.press("down", cx);
            assert_eq!(w.find("field-0-0").checked(), Some(true));
            if columns == 16 {
                w.click(("hex", 0usize), cx);
                w.press("end", cx);
                let from = point(tree.right(), tree.center().y);
                w.drag(from, point(from.x + px(110.), from.y), cx);
                w.render_frame(cx);
                let moved = w.find("packet-byte-pane").bounds();
                assert!(moved.left() > bytes.left() + px(60.), "{moved:?}");
                assert!(w.find(("hex", 65534usize)).visible());
                w.click(("ascii", 65534usize), cx);
                w.press("home", cx);
                assert_eq!(
                    w.find(("hex", 8usize)).bounds().left(),
                    w.find(("hex", 0usize)).bounds().left()
                );
                assert_eq!(w.find(("ascii", 0usize)).checked(), Some(true));
            }
        })
        .unwrap();
    }
}
