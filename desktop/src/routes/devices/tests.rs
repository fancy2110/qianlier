use crate::{Workspace, mount};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Entity, TestAppContext, Window, component::Root, px, size,
    test::TestWindowExt,
};
use qianlier::{Backend, commands::tunnel, settings::DaoSettings};
use std::{env, net::TcpListener, process::Command, sync::Arc, time::Duration};

pub(in crate::routes) struct Lab {
    pub(in crate::routes) owner: Arc<Backend>,
    pub(in crate::routes) view: Entity<Workspace>,
    window: AnyWindowHandle,
    runtime: tokio::runtime::Runtime,
}

impl Lab {
    pub(in crate::routes) fn new(cx: &mut TestAppContext, width: f32, height: f32) -> Self {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let owner = runtime.block_on(async { Arc::new(Backend::for_ui_tests()) });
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
        exercise(cx);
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

fn exercise(cx: &mut TestAppContext) {
    let lab = Lab::new(cx, 880., 540.);
    lab.click(cx, "Devices");
    let gateway = &lab.owner.gateway;
    let sessions = gateway.session_manager();
    lab.window(cx, |w, _| {
        assert_eq!(w.find("gateway-host").value(), Some("127.0.0.1"))
    });
    let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = occupied.local_addr().unwrap();
    lab.input(cx, "gateway-port", "0");
    lab.click(cx, "gateway-start");
    cx.update(|cx| assert!(lab.view.read(cx).pages.devices.error.is_some()));
    lab.input(cx, "gateway-port", &addr.port().to_string());
    lab.click(cx, "gateway-start");
    assert_eq!(gateway.state().as_str(), "failed");
    lab.click(cx, "notifications");
    lab.window(cx, |w, cx| w.press("escape", cx));
    cx.executor().advance_clock(Duration::from_millis(500));
    lab.settle(cx);
    drop(occupied);
    lab.click(cx, "gateway-start");
    assert_eq!(gateway.state().as_str(), "listening");
    assert_eq!(gateway.bind_policy().to_socket_addr().unwrap(), addr);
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
    let path = qianlier::settings::config_dir().join("devices.json");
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
    lab.window(cx, |w, cx| w.press("escape", cx));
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
    assert!(TcpListener::bind(addr).is_ok());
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
        lan: Some("192.0.2.10".parse().unwrap()),
        certificate: Certificate::Ready {
            pem: Arc::from(&b"sample"[..]),
            url: Some(format!("http://192.0.2.10:{port}/cert")),
        },
    };
    let mut absent = data(1);
    assert!(absent.endpoint().is_some());
    absent.lan = None;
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
