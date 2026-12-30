use crate::{Workspace, mount};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Entity, TestAppContext, Window, component::Root, px, size,
    test::TestWindowExt,
};
use qianlier::{Backend, commands::tunnel, settings::DaoSettings};
use std::{env, net::SocketAddr, process::Command, sync::Arc, time::Duration};

pub(in crate::routes) struct Lab {
    pub(in crate::routes) owner: Arc<Backend>,
    pub(in crate::routes) view: Entity<Workspace>,
    window: AnyWindowHandle,
    runtime: tokio::runtime::Runtime,
}

impl Lab {
    pub(in crate::routes) fn new(cx: &mut TestAppContext, width: f32, height: f32) -> Self {
        Self::new_with_device_data_dir(cx, width, height, None, None)
    }

    fn new_with_device_data_dir(
        cx: &mut TestAppContext,
        width: f32,
        height: f32,
        device_data_dir: Option<qianlier::TestDeviceDataDir>,
        memory_gateway: Option<qianlier::TestGatewayIo>,
    ) -> Self {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let owner = runtime.block_on(async {
            Arc::new(match device_data_dir {
                Some(directory) if memory_gateway.is_some() => {
                    Backend::for_ui_tests_with_memory_gateway(
                        directory,
                        memory_gateway.expect("memory gateway fixture"),
                    )
                }
                Some(directory) => Backend::for_ui_tests_with_device_data_dir(directory),
                None => Backend::for_ui_tests(),
            })
        });
        cx.update(gpui_kit::init);
        let mut view = None;
        let window = cx
            .open_window(size(px(width), px(height)), |w, cx| {
                let v = mount(
                    owner.clone(),
                    runtime.handle().clone(),
                    DaoSettings::default(),
                    w,
                    cx,
                );
                view = Some(v.clone());
                Root::new(v, w, cx)
            })
            .into();
        Self {
            owner,
            view: view.unwrap(),
            window,
            runtime,
        }
    }
    pub(in crate::routes) fn window(
        &self,
        cx: &mut TestAppContext,
        f: impl FnOnce(&mut Window, &mut App),
    ) {
        cx.update_window(self.window, |_, w, cx| {
            w.render_frame(cx);
            f(w, cx)
        })
        .unwrap();
    }
    pub(in crate::routes) fn settle(&self, cx: &mut TestAppContext) {
        for _ in 0..8 {
            self.runtime.block_on(tokio::task::yield_now());
            cx.run_until_parked();
        }
    }
    pub(in crate::routes) fn click(&self, cx: &mut TestAppContext, id: &'static str) {
        self.window(cx, |w, cx| {
            assert!(w.find(id).visible(), "{id}");
            w.click(id, cx);
        });
        self.settle(cx);
    }
    fn input(&self, cx: &mut TestAppContext, id: &'static str, value: &str) {
        self.window(cx, |w, cx| {
            w.click(id, cx);
            w.press("secondary-a", cx);
            w.input(value, cx);
        });
        self.settle(cx);
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[gpui_kit::test]
fn gateway_pair_cancel_revoke_and_stop(cx: &mut TestAppContext) {
    // Never authorize a fixture in the developer's registry, even on a plain cargo test.
    const CHILD: &str = "QIANLIER_DEVICES_LAB";
    if let Some(root) = env::var_os(CHILD) {
        let path = std::path::PathBuf::from(root);
        assert_eq!(
            path.parent(),
            Some(env::temp_dir().canonicalize().unwrap().as_path())
        );
        assert_eq!(env::current_dir().unwrap(), path);
        for dir in [dirs::home_dir(), dirs::config_dir(), dirs::data_dir()] {
            assert!(dir.unwrap().starts_with(&path));
        }
        exercise(
            cx,
            qianlier::TestDeviceDataDir::create().expect("create owned device fixture directory"),
            qianlier::TestGatewayIo::default(),
        );
        std::fs::write("passed", []).unwrap();
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().canonicalize().unwrap();
    let result = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "routes::devices::tests::gateway_pair_cancel_revoke_and_stop",
            "--nocapture",
        ])
        .env(CHILD, &home)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".data"))
        .current_dir(&home)
        .output()
        .unwrap();
    assert!(
        result.status.success() && home.join("passed").exists(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[gpui_kit::test]
fn certificate_export_fixture_blocks_direct_call(cx: &mut TestAppContext) {
    let first = Lab::new(cx, 880., 540.);
    let second_runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let second = second_runtime.block_on(async { Backend::for_ui_tests() });
    let first_context = first
        .owner
        .fixture_context()
        .expect("first fixture context");
    let second_context = second.fixture_context().expect("second fixture context");
    let root = std::env::current_dir().unwrap();
    let existing = root.join("certificate-existing.sentinel");
    let absent = root.join("certificate-absent.sentinel");
    std::fs::write(&existing, b"keep-existing-sentinel").unwrap();
    assert_eq!(
        tunnel::export_device_certificate(&first.owner.state, b"synthetic certificate", &existing),
        Err(tunnel::ExportError::Blocked)
    );
    assert_eq!(first_context.device_certificate_export_blocked(), 1);
    assert_eq!(second_context.device_certificate_export_blocked(), 0);
    assert_eq!(first_context.certificate_export_io_counts(), [0, 0, 0]);
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep-existing-sentinel");
    assert_eq!(
        tunnel::export_device_certificate(&second.state, b"synthetic certificate", &absent),
        Err(tunnel::ExportError::Blocked)
    );
    assert_eq!(first_context.device_certificate_export_blocked(), 1);
    assert_eq!(second_context.device_certificate_export_blocked(), 1);
    assert_eq!(second_context.certificate_export_io_counts(), [0, 0, 0]);
    assert!(!absent.exists());
    std::fs::remove_file(existing).unwrap();
}

fn exercise(
    cx: &mut TestAppContext,
    device_data_dir: qianlier::TestDeviceDataDir,
    memory_gateway: qianlier::TestGatewayIo,
) {
    let path = device_data_dir.path().to_owned();
    let lab = Lab::new_with_device_data_dir(
        cx,
        880.,
        540.,
        Some(device_data_dir),
        Some(memory_gateway.clone()),
    );
    let first_context = lab.owner.fixture_context().expect("first fixture context");
    let second = lab.runtime.block_on(async { Backend::for_ui_tests() });
    let second_context = second.fixture_context().expect("second fixture context");
    let existing = std::env::current_dir()
        .unwrap()
        .join("certificate-existing.sentinel");
    let absent = std::env::current_dir()
        .unwrap()
        .join("certificate-absent.sentinel");
    std::fs::write(&existing, b"keep-existing-sentinel").unwrap();
    assert_eq!(
        tunnel::export_device_certificate(&lab.owner.state, b"synthetic certificate", &existing),
        Err(tunnel::ExportError::Blocked)
    );
    assert_eq!(first_context.device_certificate_export_blocked(), 1);
    assert_eq!(second_context.device_certificate_export_blocked(), 0);
    assert_eq!(first_context.certificate_export_io_counts(), [0, 0, 0]);
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep-existing-sentinel");
    assert_eq!(
        tunnel::export_device_certificate(&second.state, b"synthetic certificate", &absent),
        Err(tunnel::ExportError::Blocked)
    );
    assert_eq!(first_context.device_certificate_export_blocked(), 1);
    assert_eq!(second_context.device_certificate_export_blocked(), 1);
    assert_eq!(second_context.certificate_export_io_counts(), [0, 0, 0]);
    assert!(!absent.exists());
    std::fs::remove_file(existing).unwrap();
    lab.click(cx, "Devices");
    let gateway = &lab.owner.gateway;
    let sessions = gateway.session_manager();
    lab.window(cx, |w, _| {
        assert_eq!(w.find("gateway-host").value(), Some("127.0.0.1"))
    });
    let addr: SocketAddr = "127.0.0.1:19843".parse().unwrap();
    let occupied = memory_gateway.occupy(addr).unwrap();
    lab.input(cx, "gateway-port", "0");
    lab.click(cx, "gateway-start");
    cx.update(|cx| assert!(lab.view.read(cx).pages.devices.error.is_some()));
    lab.input(cx, "gateway-port", &addr.port().to_string());
    lab.click(cx, "gateway-start");
    assert_eq!(gateway.state().as_str(), "failed");
    assert_eq!(memory_gateway.bind_attempts(), 1);
    assert_eq!(memory_gateway.active_listeners(), 0);
    cx.update(|cx| {
        let state = &lab.view.read(cx).pages.devices;
        assert_eq!(lab.view.read(cx).route(), crate::Route::Devices);
        assert!(state.busy.is_none(), "gateway retry remained busy");
    });
    lab.click(cx, "notifications");
    lab.window(cx, |w, cx| {
        assert!(w.find("notifications-close").visible());
        w.click("notifications-close", cx);
    });
    cx.executor().advance_clock(Duration::from_millis(500));
    lab.settle(cx);
    cx.update(|cx| {
        let workspace = lab.view.read(cx);
        assert_eq!(workspace.route(), crate::Route::Devices);
        let fields = workspace
            .pages
            .devices
            .bind
            .as_ref()
            .expect("gateway bind fields remain mounted");
        assert_eq!(fields.port.read(cx).value(), addr.port().to_string());
    });
    for _ in 0..32 {
        let failed_snapshot = cx.update(|cx| {
            lab.view
                .read(cx)
                .pages
                .devices
                .snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.status.state == "failed")
        });
        if failed_snapshot {
            break;
        }
        lab.settle(cx);
    }
    assert!(
        cx.update(|cx| {
            lab.view
                .read(cx)
                .pages
                .devices
                .snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.status.state == "failed")
        }),
        "UI did not paint the failed gateway state before retry"
    );
    cx.update(|cx| {
        assert!(
            !lab.view.read(cx).pages.devices.refresh_failed,
            "device refresh is failed"
        );
    });
    drop(occupied);
    lab.window(cx, |w, _| {
        assert_ne!(w.find("gateway-start").disabled(), Some(true))
    });
    lab.click(cx, "gateway-start");
    assert_eq!(
        gateway.state().as_str(),
        "listening",
        "gateway start error: {:?}; listeners={}; bind={:?}",
        cx.update(|cx| lab.view.read(cx).pages.devices.error.clone()),
        memory_gateway.active_listeners(),
        gateway.bind_policy()
    );
    assert_eq!(gateway.bind_policy().to_socket_addr().unwrap(), addr);
    assert_eq!(memory_gateway.bind_attempts(), 2);
    let client = lab.runtime.block_on(memory_gateway.connect(addr)).unwrap();
    drop(client);
    lab.settle(cx);
    assert_eq!(memory_gateway.accepted_connections(), 1);
    lab.click(cx, "notifications");
    lab.window(cx, |w, cx| w.press("escape", cx));
    cx.executor().advance_clock(Duration::from_millis(500));
    lab.settle(cx);
    // Navigate before the Tokio worker can return the newly created lease.
    lab.window(cx, |w, cx| {
        w.click("pair-start", cx);
        w.click("Settings", cx);
    });
    lab.settle(cx);
    assert!(sessions.active_pairings().is_empty());
    lab.click(cx, "Devices");
    lab.click(cx, "pair-start");
    assert_eq!(sessions.active_pairings().len(), 1);
    lab.click(cx, "pair-cancel");
    assert!(sessions.active_pairings().is_empty());
    lab.click(cx, "pair-start");
    let code = sessions.active_pairings().pop().unwrap().code;
    lab.input(cx, "pair-id", "lab");
    lab.input(cx, "pair-name", "Lab");
    lab.input(
        cx,
        "pair-code",
        if code == "100000" { "100001" } else { "100000" },
    );
    lab.click(cx, "pair-confirm");
    assert!(sessions.authorized_devices().is_empty());
    lab.input(cx, "pair-code", &code);
    lab.click(cx, "pair-confirm");
    assert_eq!(sessions.authorized_devices().len(), 1);
    assert!(sessions.active_pairings().is_empty());
    lab.click(cx, "revoke-lab");
    lab.window(cx, |w, cx| w.press("escape", cx));
    cx.executor().advance_clock(Duration::from_millis(500));
    lab.settle(cx);
    assert_eq!(sessions.authorized_devices().len(), 1);
    let path = path.join("devices.json");
    let saved = path.with_extension("saved");
    std::fs::rename(&path, &saved).unwrap();
    std::fs::create_dir(&path).unwrap();
    lab.click(cx, "revoke-lab");
    lab.click(cx, "ok");
    cx.executor().advance_clock(Duration::from_millis(500));
    lab.settle(cx);
    assert!(sessions.authorized_devices().is_empty());
    assert!(sessions.has_unsaved_devices());
    cx.update(|cx| {
        let state = &lab.view.read(cx).pages.devices;
        let error = state.error.as_deref().unwrap();
        assert!(error.contains("Could not save") || error.contains("保存失败"));
    });
    lab.click(cx, "Settings");
    lab.click(cx, "Devices");
    lab.click(cx, "notifications");
    lab.window(cx, |w, cx| {
        assert!(w.find("notifications-close").visible());
        w.click("notifications-close", cx);
    });
    cx.executor().advance_clock(Duration::from_millis(500));
    lab.settle(cx);
    lab.click(cx, "devices-retry-save");
    assert!(sessions.has_unsaved_devices());
    std::fs::remove_dir(&path).unwrap();
    std::fs::rename(&saved, &path).unwrap();
    lab.click(cx, "devices-retry-save");
    assert!(!sessions.has_unsaved_devices());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "[]");
    lab.window(cx, |w, _| {
        assert!(w.try_find("devices-retry-save").is_none())
    });
    cx.update(|cx| assert!(lab.view.read(cx).pages.devices.error.is_none()));
    lab.click(cx, "pair-start");
    let other = sessions.start_pairing().unwrap();
    lab.click(cx, "Settings");
    assert_eq!(sessions.active_pairings().len(), 1);
    assert!(sessions.cancel_pairing(&other.code, other.expires_at));
    cx.update(|cx| assert!(lab.view.read(cx).pages.devices.timer.is_none()));
    lab.click(cx, "Devices");
    let grant = sessions.start_pairing().unwrap();
    lab.runtime
        .block_on(tunnel::confirm_tunnel_pairing(
            tunnel::ConfirmPairingInput {
                code: grant.code,
                device_id: "second".into(),
                device_name: "Lab".into(),
                public_key_hex: None,
            },
            &sessions,
        ))
        .unwrap();
    assert!(!lab.owner.revision.has_changed().unwrap());
    cx.executor().advance_clock(Duration::from_secs(1));
    lab.settle(cx);
    lab.window(cx, |w, _| assert!(w.find("revoke-second").visible()));
    lab.click(cx, "gateway-stop");
    lab.click(cx, "cancel");
    cx.executor().advance_clock(Duration::from_millis(500));
    lab.settle(cx);
    assert_eq!(gateway.state().as_str(), "listening");
    lab.click(cx, "gateway-stop");
    lab.window(cx, |w, cx| w.press("escape", cx));
    cx.executor().advance_clock(Duration::from_millis(500));
    lab.settle(cx);
    assert_eq!(gateway.state().as_str(), "listening");
    lab.click(cx, "gateway-stop");
    lab.click(cx, "ok");
    assert_eq!(gateway.state().as_str(), "idle");
    assert_eq!(sessions.authorized_devices().len(), 1);
    assert_eq!(memory_gateway.active_listeners(), 0);
    let context = lab.owner.fixture_context().expect("isolated UI fixture");
    assert_eq!(context.device_io_counts(), [0, 0, 0]);
    assert!(context.device_certificate_counts()[0] > 0);
    assert_eq!(context.device_certificate_counts()[1..], [0, 0]);
    assert_eq!(lab.owner.listener_bind_hits(), 0);
    assert!(context.counts().0.iter().all(|count| *count == 0));
}

#[gpui_kit::test]
fn stale_results_cannot_restore_old_devices_or_certificate(cx: &mut TestAppContext) {
    use super::{Snapshot, State};
    use tunnel::{Certificate, TunnelDeviceDto, TunnelGatewayStatusDto};
    let lab = Lab::new(cx, 1220., 790.);
    lab.click(cx, "Devices");
    let data = |port| Snapshot {
        status: TunnelGatewayStatusDto {
            unsaved_devices: false,
            state: "listening".into(),
            host: "0.0.0.0".into(),
            port: 19843,
            error: None,
            devices: vec![TunnelDeviceDto {
                device_id: format!("device-{port}"),
                paired_at: "first".into(),
                session_count: 0,
                device_name: "Lab".into(),
                connected: false,
                bytes_received: 0,
                bytes_sent: 0,
                active_streams: 0,
            }],
        },
        lan: vec!["192.0.2.10".parse().unwrap()],
        proxy: None,
        certificate: Certificate::Ready {
            pem: Arc::from(&b"sample"[..]),
            url: Some(format!("http://192.0.2.10:{port}/cert")),
        },
    };
    let mut absent = data(1);
    assert!(absent.endpoint().is_some());
    absent.lan = Vec::new();
    assert!(absent.endpoint().is_none());
    absent.status.host = "127.0.0.1".into();
    assert!(absent.endpoint().is_none());
    lab.window(cx, |w, cx| {
        lab.view.update(cx, |s, cx| {
            let old = s.pages.devices.request;
            State::receive(s, old, Ok(data(8080)), w, cx);
            assert!(s.pages.devices.cert_image.is_some());
            s.settings.http_port = Some(8090);
            let first = s.pages.devices.cert_image.clone();
            State::receive(s, old, Ok(data(8080)), w, cx);
            assert!(s.pages.devices.cert_image == first);
            s.pages.devices.invalidate();
            s.pages.devices.clear_certificate(w, cx);
            State::receive(s, old, Ok(data(8080)), w, cx);
            assert!(s.pages.devices.cert_image.is_none());
            State::receive(s, s.pages.devices.request, Ok(data(8090)), w, cx);
            State::receive(s, old, Ok(data(8080)), w, cx);
            assert!(s.pages.devices.cert_image.is_some() && s.pages.devices.cert_image != first);
            let snap = s.pages.devices.snapshot.as_ref().unwrap();
            let Certificate::Ready {
                url: Some(link), ..
            } = &snap.certificate
            else {
                panic!("missing certificate link");
            };
            assert!(link.ends_with(":8090/cert"));
            assert_eq!(snap.status.devices[0].device_id, "device-8090");
        });
    });
    lab.click(cx, "Settings");
    cx.update(|cx| assert!(lab.view.read(cx).pages.devices.snapshot.is_none()));
}

fn certificate_snapshot(url: Option<String>, port: u16) -> super::Snapshot {
    use qianlier::commands::tunnel::{Certificate, TunnelGatewayStatusDto};
    super::Snapshot {
        status: TunnelGatewayStatusDto {
            unsaved_devices: false,
            state: "listening".into(),
            host: "0.0.0.0".into(),
            port,
            error: None,
            devices: Vec::new(),
        },
        lan: vec!["192.0.2.10".parse().unwrap()],
        proxy: None,
        certificate: Certificate::Ready {
            pem: Arc::from(&b"sample"[..]),
            url,
        },
    }
}

fn mode_snapshot(
    lan: &[&str],
    proxy: Option<tunnel::RegularProxyEndpoint>,
    url: Option<String>,
    port: u16,
) -> super::Snapshot {
    use qianlier::commands::tunnel::{Certificate, TunnelGatewayStatusDto};
    super::Snapshot {
        status: TunnelGatewayStatusDto {
            unsaved_devices: false,
            state: "listening".into(),
            host: "0.0.0.0".into(),
            port,
            error: None,
            devices: Vec::new(),
        },
        lan: lan.iter().map(|ip| ip.parse().unwrap()).collect(),
        proxy,
        certificate: Certificate::Ready {
            pem: Arc::from(&b"sample"[..]),
            url,
        },
    }
}

fn qr_matches(image: Option<&Arc<super::RenderImage>>, text: &str) -> bool {
    let expected = super::qr::encode(text).unwrap();
    image.is_some_and(|image| image.as_bytes(0) == expected.as_bytes(0))
}

fn show_snapshot(lab: &Lab, cx: &mut TestAppContext, snapshot: super::Snapshot) {
    lab.window(cx, |w, cx| {
        lab.view.update(cx, |s, cx| {
            let old = s.pages.devices.request;
            super::State::receive(s, old, Ok(snapshot), w, cx);
            s.pages.devices.request = old.wrapping_add(1);
            s.pages.devices.timer = None;
        });
    });
}

#[gpui_kit::test]
fn certificate_link_copy_feedback_and_default_qr(cx: &mut TestAppContext) {
    let lab = Lab::new(cx, 1220., 790.);
    lab.click(cx, "Devices");
    let url = "http://192.0.2.10:8080/cert".to_string();
    show_snapshot(&lab, cx, certificate_snapshot(Some(url.clone()), 8080));
    let qr_label = cx.update(|cx| {
        lab.view
            .read(cx)
            .locale()
            .text("Certificate download QR code", "证书下载码")
    });
    let copy_label = cx.update(|cx| lab.view.read(cx).locale().text("Copy link", "复制链接"));
    let copied_label = cx.update(|cx| lab.view.read(cx).locale().text("Copied", "已复制"));
    lab.window(cx, |w, _| {
        assert!(w.find("cert-url").visible());
        assert_eq!(w.find("cert-url").value(), Some(url.as_str()));
        assert!(w.find("cert-copy").visible());
        assert_eq!(w.find("cert-copy").label(), Some(copy_label));
        assert!(w.find(qr_label).visible());
        assert!(w.try_find("cert-toggle").is_none());
    });
    lab.click(cx, "cert-copy");
    lab.window(cx, |w, cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some(url.as_str())
        );
        assert!(w.find("cert-copy").visible());
        assert_eq!(w.find("cert-copy").label(), Some(copied_label));
    });
    cx.update(|cx| assert!(lab.view.read(cx).pages.devices.cert_copied));
    cx.background_executor
        .advance_clock(Duration::from_millis(1600));
    cx.executor().advance_clock(Duration::from_millis(1600));
    lab.settle(cx);
    cx.update(|cx| assert!(!lab.view.read(cx).pages.devices.cert_copied));
    lab.window(cx, |w, _| {
        assert_eq!(w.find("cert-copy").label(), Some(copy_label));
    });
}

#[gpui_kit::test]
fn pairing_certificate_view_shows_qr_and_link_without_losing_pairing(cx: &mut TestAppContext) {
    use super::{Lease, Pairing};
    use gpui_kit::component::input::InputState;
    let lab = Lab::new(cx, 880., 540.);
    lab.click(cx, "Devices");
    let first = "http://192.0.2.10:8080/cert".to_string();
    show_snapshot(&lab, cx, certificate_snapshot(Some(first.clone()), 8080));
    let qr_label = cx.update(|cx| {
        lab.view
            .read(cx)
            .locale()
            .text("Certificate download QR code", "证书下载码")
    });
    cx.update(|cx| {
        let state = &lab.view.read(cx).pages.devices;
        assert!(qr_matches(state.cert_image.as_ref(), &first));
    });
    lab.window(cx, |w, _| assert!(w.find(qr_label).visible()));
    let second = "http://192.0.2.10:8090/cert".to_string();
    show_snapshot(&lab, cx, certificate_snapshot(Some(second.clone()), 8090));
    cx.update(|cx| {
        let state = &lab.view.read(cx).pages.devices;
        assert!(state.cert_image.is_some());
        assert!(!qr_matches(state.cert_image.as_ref(), &first));
        assert!(qr_matches(state.cert_image.as_ref(), &second));
    });

    let session = lab.owner.gateway.session_manager().start_pairing().unwrap();
    let code = session.code.clone();
    let deadline = session.expires_at;
    lab.window(cx, |w, cx| {
        lab.view.update(cx, |s, cx| {
            s.pages.devices.pair = Some(Pairing {
                lease: Lease {
                    backend: lab.owner.clone(),
                    code: code.clone(),
                    deadline,
                },
                id: cx.new(|cx| InputState::new(w, cx)),
                name: cx.new(|cx| InputState::new(w, cx)),
                code: cx.new(|cx| InputState::new(w, cx)),
                image: None,
                validation: None,
                show_certificate: false,
                switch_focus: cx.focus_handle().tab_stop(true),
            });
            cx.notify();
        });
    });
    lab.window(cx, |w, _| {
        assert!(w.try_find("pair-id").is_some() || w.try_find("pair-start").is_some());
        assert!(w.find("cert-url").visible());
        assert!(w.find("cert-copy").visible());
        assert!(w.find("cert-toggle").visible());
        assert!(w.try_find(qr_label).is_none());
    });
    lab.click(cx, "cert-toggle");
    let back_label = cx.update(|cx| {
        lab.view
            .read(cx)
            .locale()
            .text("Back to pairing", "返回配对")
    });
    lab.window(cx, |w, cx| {
        let back = w.find("cert-back");
        assert!(back.visible());
        assert_eq!(back.label(), Some(back_label));
        assert_eq!(back.bounds().size.width, gpui_kit::px(32.));
        assert_eq!(back.bounds().size.height, gpui_kit::px(32.));
        w.hover("cert-back", cx);
        assert!(w.find("cert-url").visible());
        assert_eq!(w.find("cert-url").value(), Some(second.as_str()));
        assert!(w.find("cert-copy").visible());
        assert!(w.find(qr_label).visible());
        assert!(w.try_find("cert-toggle").is_none());
        assert!(w.try_find("pair-id").is_none());
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            None
        );
    });
    lab.click(cx, "cert-copy");
    lab.window(cx, |_, cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some(second.as_str())
        );
    });
    cx.update(|cx| {
        let state = &lab.view.read(cx).pages.devices;
        let pair = state.pair.as_ref().unwrap();
        assert!(pair.show_certificate);
        assert!(pair.lease.active());
        assert!(state.cert_copied);
    });
    lab.window(cx, |w, cx| w.press("escape", cx));
    lab.settle(cx);
    cx.update(|cx| {
        let state = &lab.view.read(cx).pages.devices;
        assert!(state.pair.as_ref().is_some_and(|p| !p.show_certificate));
        assert!(state.pair.as_ref().is_some_and(|p| p.lease.active()));
        assert!(state.cert_copied);
        assert_eq!(
            lab.owner
                .gateway
                .session_manager()
                .active_pairings()
                .iter()
                .filter(|p| p.code == code && p.expires_at == deadline)
                .count(),
            1
        );
    });
    lab.window(cx, |w, _| {
        assert!(w.find("pair-id").visible());
        assert!(w.find("cert-url").visible());
        assert!(w.try_find("cert-back").is_none());
    });
    lab.click(cx, "cert-toggle");
    lab.click(cx, "cert-back");
    lab.window(cx, |w, _| {
        assert!(w.find("pair-id").visible());
        assert!(w.try_find("cert-back").is_none());
    });
}

#[gpui_kit::test]
fn devices_show_lan_addresses_and_both_connection_modes(cx: &mut TestAppContext) {
    use tunnel::RegularProxyEndpoint;
    let lab = Lab::new(cx, 1220., 790.);
    lab.click(cx, "Devices");
    let url = "http://192.168.3.209:8080/cert".to_string();
    show_snapshot(
        &lab,
        cx,
        mode_snapshot(
            &["192.168.3.209", "10.0.0.5"],
            Some(RegularProxyEndpoint {
                http_port: 8080,
                https_port: 8443,
            }),
            Some(url.clone()),
            19843,
        ),
    );
    let labels = cx.update(|cx| {
        let locale = lab.view.read(cx).locale();
        [
            locale.text("Regular proxy", "普通代理"),
            locale.text("VPN proxy", "VPN 代理"),
            locale.text("Running", "运行中"),
            locale.text("Copy proxy address", "复制代理地址"),
            locale.text("Copied", "已复制"),
            locale.text(
                "Choose Pair device to authorize one.",
                "选择「配对设备」开始授权。",
            ),
            locale.text("Copy link", "复制链接"),
        ]
    });
    lab.window(cx, |w, _| {
        assert_eq!(w.find("gateway-endpoint").value(), Some("0.0.0.0:19843"));
        assert_eq!(
            w.find("gateway-lan-192.168.3.209").value(),
            Some("192.168.3.209")
        );
        assert_eq!(w.find("gateway-lan-10.0.0.5").value(), Some("10.0.0.5"));
        assert_eq!(w.find("regular-proxy-title").value(), Some(labels[0]));
        assert_eq!(w.find("vpn-proxy-title").value(), Some(labels[1]));
        assert_eq!(w.find("proxy-state").label(), Some(labels[2]));
        assert_eq!(
            w.find("proxy-address-192.168.3.209").value(),
            Some("192.168.3.209:8080")
        );
        assert_eq!(
            w.find("proxy-address-10.0.0.5").value(),
            Some("10.0.0.5:8080")
        );
        assert_eq!(w.find("proxy-cert-url").value(), Some(url.as_str()));
        assert_eq!(w.find("proxy-cert-copy").label(), Some(labels[6]));
        assert_eq!(w.find("proxy-copy-192.168.3.209").label(), Some(labels[3]));
        assert_eq!(w.find("vpn-empty-hint").value(), Some(labels[5]));
        assert!(w.try_find("proxy-unavailable").is_none());
        assert!(w.try_find("proxy-no-lan").is_none());
    });
    lab.window(cx, |w, cx| {
        assert!(w.find("proxy-copy-192.168.3.209").visible());
        w.click("proxy-copy-192.168.3.209", cx);
    });
    lab.settle(cx);
    lab.window(cx, |w, cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("192.168.3.209:8080")
        );
        assert_eq!(w.find("proxy-copy-192.168.3.209").label(), Some(labels[4]));
        assert_eq!(w.find("proxy-copy-10.0.0.5").label(), Some(labels[3]));
    });
    cx.update(|cx| {
        assert_eq!(
            lab.view.read(cx).pages.devices.proxy_copied.as_deref(),
            Some("192.168.3.209:8080")
        );
    });
    cx.background_executor
        .advance_clock(Duration::from_millis(1600));
    cx.executor().advance_clock(Duration::from_millis(1600));
    lab.settle(cx);
    cx.update(|cx| assert!(lab.view.read(cx).pages.devices.proxy_copied.is_none()));
    lab.window(cx, |w, _| {
        assert_eq!(w.find("proxy-copy-192.168.3.209").label(), Some(labels[3]));
    });
}

#[gpui_kit::test]
fn regular_proxy_unavailable_when_not_running(cx: &mut TestAppContext) {
    let lab = Lab::new(cx, 1220., 790.);
    lab.click(cx, "Devices");
    show_snapshot(
        &lab,
        cx,
        mode_snapshot(&["192.168.3.209"], None, None, 19843),
    );
    let labels = cx.update(|cx| {
        let locale = lab.view.read(cx).locale();
        [
            locale.text("Not running", "未运行"),
            locale.text(
                "Start the proxy from the title bar to share this address on the LAN.",
                "请在顶部工具栏启动代理后，通过局域网连接。",
            ),
            locale.text("VPN proxy", "VPN 代理"),
            locale.text(
                "Choose Pair device to authorize one.",
                "选择「配对设备」开始授权。",
            ),
        ]
    });
    lab.window(cx, |w, _| {
        assert_eq!(
            w.find("gateway-lan-192.168.3.209").value(),
            Some("192.168.3.209")
        );
        assert_eq!(w.find("proxy-state").label(), Some(labels[0]));
        assert_eq!(w.find("proxy-unavailable").value(), Some(labels[1]));
        assert_eq!(w.find("vpn-proxy-title").value(), Some(labels[2]));
        assert_eq!(w.find("vpn-empty-hint").value(), Some(labels[3]));
        assert!(w.try_find("proxy-address-192.168.3.209").is_none());
        assert!(w.try_find("proxy-copy-192.168.3.209").is_none());
        assert!(w.try_find("proxy-cert-url").is_none());
        assert!(w.try_find("proxy-no-lan").is_none());
    });
}

#[gpui_kit::test]
fn regular_proxy_explains_missing_lan_address(cx: &mut TestAppContext) {
    use tunnel::RegularProxyEndpoint;
    let lab = Lab::new(cx, 1220., 790.);
    lab.click(cx, "Devices");
    show_snapshot(
        &lab,
        cx,
        mode_snapshot(
            &[],
            Some(RegularProxyEndpoint {
                http_port: 8080,
                https_port: 8443,
            }),
            None,
            19843,
        ),
    );
    let label = cx.update(|cx| {
        lab.view.read(cx).locale().text(
            "No LAN address detected. Connect this Mac to a network to share the proxy.",
            "未检测到局域网地址，请先将本机连接到网络。",
        )
    });
    lab.window(cx, |w, _| {
        assert_eq!(w.find("proxy-no-lan").value(), Some(label));
        assert!(w.try_find("proxy-address-192.168.3.209").is_none());
        assert!(w.try_find("proxy-cert-url").is_none());
        assert!(w.try_find("proxy-unavailable").is_none());
    });
}

const FOCUS_DEVICE_A: &str = "lab-same-name-device-a-0123456789abcdef0123456789abcdef";
const FOCUS_DEVICE_B: &str = "lab-same-name-device-b-fedcba9876543210fedcba9876543210";

fn focus_device_snapshot() -> super::Snapshot {
    use qianlier::commands::tunnel::{Certificate, TunnelDeviceDto, TunnelGatewayStatusDto};

    let device = |device_id: &str, connected: bool, session_count: usize, active_streams: u64| {
        TunnelDeviceDto {
            paired_at: "2026-12-30T00:00:00Z".into(),
            session_count,
            device_id: device_id.into(),
            device_name: "Same synthetic device".into(),
            connected,
            bytes_received: 0,
            bytes_sent: 0,
            active_streams,
        }
    };
    super::Snapshot {
        status: TunnelGatewayStatusDto {
            unsaved_devices: false,
            state: "listening".into(),
            host: "192.0.2.44".into(),
            port: 18443,
            error: None,
            devices: vec![
                device(FOCUS_DEVICE_A, false, 0, 0),
                device(FOCUS_DEVICE_B, true, 3, 8),
            ],
        },
        lan: Vec::new(),
        proxy: None,
        certificate: Certificate::Unavailable,
    }
}

#[derive(Clone, Debug, PartialEq)]
struct DeviceFocusFrame {
    scroll_viewport: gpui_kit::Bounds<gpui_kit::Pixels>,
    scroll_offset: gpui_kit::Point<gpui_kit::Pixels>,
    row_bounds: Option<gpui_kit::Bounds<gpui_kit::Pixels>>,
    identity_bounds: Option<gpui_kit::Bounds<gpui_kit::Pixels>>,
    revoke_bounds: Option<gpui_kit::Bounds<gpui_kit::Pixels>>,
    row_full: bool,
    identity_full: bool,
    revoke_full: bool,
    id_text_count: usize,
    id_text_bounds: Option<gpui_kit::Bounds<gpui_kit::Pixels>>,
    id_text_full: bool,
    revoke_focus: Option<Result<Option<bool>, String>>,
    dialog_closed: bool,
}

fn bounds_inside(
    clip: gpui_kit::Bounds<gpui_kit::Pixels>,
    target: gpui_kit::Bounds<gpui_kit::Pixels>,
) -> bool {
    target.left() >= clip.left()
        && target.top() >= clip.top()
        && target.right() <= clip.right()
        && target.bottom() <= clip.bottom()
}

fn focus_frame(lab: &Lab, w: &Window, cx: &App, device_id: &str) -> DeviceFocusFrame {
    let (scroll_viewport, scroll_offset) = {
        let view = lab.view.read(cx);
        let scroll = &view.pages.devices.scroll;
        (scroll.bounds(), scroll.offset())
    };
    let row = w.try_find(format!("device-row-{device_id}"));
    let identity = w.try_find(format!("identity-{device_id}"));
    let revoke = w.try_find(format!("revoke-{device_id}"));
    let row_bounds = row.as_ref().map(|element| element.bounds());
    let identity_bounds = identity.as_ref().map(|element| element.bounds());
    let revoke_bounds = revoke.as_ref().map(|element| element.bounds());
    let identity_key = gpui_kit::ElementId::from(format!("identity-{device_id}"));
    let id_texts: Vec<_> = gpui_kit::base::test_support::texts(w)
        .into_iter()
        .filter(|text| text.text() == device_id && text.path().contains(&identity_key))
        .collect();
    let id_text_bounds = id_texts.first().map(|text| text.bounds());
    let id_text_full = id_texts.len() == 1
        && id_texts[0].visible()
        && bounds_inside(scroll_viewport, id_texts[0].bounds());
    DeviceFocusFrame {
        scroll_viewport,
        scroll_offset,
        row_full: row.as_ref().is_some_and(|element| {
            element.visible() && bounds_inside(scroll_viewport, element.bounds())
        }),
        identity_full: identity.as_ref().is_some_and(|element| {
            element.visible() && bounds_inside(scroll_viewport, element.bounds())
        }),
        revoke_full: revoke.as_ref().is_some_and(|element| {
            element.visible() && bounds_inside(scroll_viewport, element.bounds())
        }),
        id_text_count: id_texts.len(),
        id_text_full,
        row_bounds,
        identity_bounds,
        revoke_bounds,
        id_text_bounds,
        revoke_focus: revoke.map(|element| element.try_focused()),
        dialog_closed: w.try_find("cancel").is_none() && w.try_find("ok").is_none(),
    }
}

fn assert_device_visible_frame(frame: &DeviceFocusFrame, device_id: &str) {
    assert!(
        frame.dialog_closed,
        "dialog still open for {device_id}: {frame:#?}"
    );
    assert!(
        frame.row_full,
        "device row is not fully inside the scroll viewport for {device_id}: {frame:#?}"
    );
    assert!(
        frame.identity_full,
        "device identity is not fully inside the scroll viewport for {device_id}: {frame:#?}"
    );
    assert!(
        frame.revoke_full,
        "revoke button is not fully inside the scroll viewport for {device_id}: {frame:#?}"
    );
    assert_eq!(
        frame.id_text_count, 1,
        "expected one painted full-ID text for {device_id}: {frame:#?}"
    );
    assert!(
        frame.id_text_full,
        "full-ID text is not visible inside the scroll viewport for {device_id}: {frame:#?}"
    );
}

fn assert_device_focus_frame(frame: &DeviceFocusFrame, device_id: &str) {
    assert_device_visible_frame(frame, device_id);
    assert_eq!(
        frame.revoke_focus,
        Some(Ok(Some(true))),
        "wrong focused revoke target for {device_id}: {frame:#?}"
    );
}

#[gpui_kit::test]
fn synthetic_same_name_device_tab_focus_reveals_and_escape_keeps_returned_focus_stable(
    cx: &mut TestAppContext,
) {
    let lab = Lab::new(cx, 880., 540.);
    let snapshot = focus_device_snapshot();

    // Do not navigate through the Devices panel: that calls Snapshot::load.
    // The memory-only Lab and this direct state setup only render the synthetic snapshot.
    lab.window(cx, |w, cx| {
        lab.view.update(cx, |s, cx| {
            assert_eq!(s.route(), crate::Route::Proxy);
            s.route = crate::Route::Devices;
            s.pages.devices.apply(snapshot, w, cx);
            cx.notify();
        });
        w.render_frame(cx);
    });

    lab.window(cx, |w, cx| {
        let initial_a = focus_frame(&lab, w, cx, FOCUS_DEVICE_A);
        let initial_b = focus_frame(&lab, w, cx, FOCUS_DEVICE_B);
        assert_device_visible_frame(&initial_a, FOCUS_DEVICE_A);
        let b_was_clipped = !initial_b.row_full
            || !initial_b.identity_full
            || !initial_b.revoke_full
            || !initial_b.id_text_full;
        let mut reached_a = false;
        for _ in 0..64 {
            if w
                .try_find(format!("revoke-{FOCUS_DEVICE_A}"))
                .is_some_and(|element| element.try_focused().ok().flatten() == Some(true))
            {
                reached_a = true;
                break;
            }
            w.press("tab", cx);
        }
        assert!(reached_a, "Tab did not reach the first synthetic revoke button");
        let focused_a = focus_frame(&lab, w, cx, FOCUS_DEVICE_A);
        assert_device_focus_frame(&focused_a, FOCUS_DEVICE_A);
        assert_eq!(focused_a.scroll_offset, initial_a.scroll_offset, "focusing an already-visible row moved the list");
        assert_eq!(focused_a.row_bounds, initial_a.row_bounds, "focusing an already-visible row changed its geometry");
        assert_eq!(focused_a.identity_bounds, initial_a.identity_bounds, "focusing an already-visible ID changed its geometry");
        assert_eq!(focused_a.revoke_bounds, initial_a.revoke_bounds, "focusing an already-visible button changed its geometry");
        assert_eq!(focused_a.id_text_bounds, initial_a.id_text_bounds, "focusing an already-visible ID text changed its geometry");

        w.press("tab", cx);
        let focused_b = focus_frame(&lab, w, cx, FOCUS_DEVICE_B);
        assert_device_focus_frame(&focused_b, FOCUS_DEVICE_B);
        assert!(
            !b_was_clipped || focused_b.scroll_offset != initial_b.scroll_offset,
            "Tab focused a clipped second-row target without moving its scroll viewport: before={initial_b:#?}, after={focused_b:#?}"
        );
        w.press("shift-tab", cx);
        let returned_a = focus_frame(&lab, w, cx, FOCUS_DEVICE_A);
        assert_device_focus_frame(&returned_a, FOCUS_DEVICE_A);
        w.press("tab", cx);
        let returned_b = focus_frame(&lab, w, cx, FOCUS_DEVICE_B);
        assert_device_focus_frame(&returned_b, FOCUS_DEVICE_B);

        // Enter opens only the synthetic confirmation dialog. Escape is the only
        // dialog action exercised; the destructive `ok` button is never activated.
        w.press("enter", cx);
        assert!(w.try_find("cancel").is_some());
        assert!(w.try_find("ok").is_some());
        w.press("escape", cx);

        let mut after_cancel = Vec::with_capacity(5);
        after_cancel.push(focus_frame(&lab, w, cx, FOCUS_DEVICE_B));
        for _ in 0..4 {
            w.render_frame(cx);
            after_cancel.push(focus_frame(&lab, w, cx, FOCUS_DEVICE_B));
        }
        let original_signature = &after_cancel[0];
        for (frame_index, signature) in after_cancel.iter().enumerate() {
            assert_device_focus_frame(signature, FOCUS_DEVICE_B);
            assert_eq!(signature, original_signature, "focus/scroll/geometry drift in post-Escape frame {frame_index}");
        }
    });

    // The UI uses only a for_ui_tests memory backend and never invokes revoke.
    assert!(
        lab.owner
            .gateway
            .session_manager()
            .authorized_devices()
            .is_empty()
    );
}
