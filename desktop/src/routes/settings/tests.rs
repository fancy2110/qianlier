use super::{
    certificate::{Action, export},
    system::{Request, Snapshot},
};
use crate::{Locale, Workspace, WorkspaceEvent, mount};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Entity, TestAppContext, Window, component::Root, px, size,
    test::TestWindowExt,
};
use qianlier::{Backend, commands::ca::CaStatus, settings::DaoSettings};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const PUBLIC_PEM: &[u8] = include_bytes!("../../../../crates/proxy/src/certs/test_cert.pem");

fn status(trusted: bool) -> CaStatus {
    CaStatus {
        exists: true,
        trusted,
        platform_supported: true,
        path: "~/sample/root-ca.pem".into(),
    }
}

fn service(name: &str) -> Snapshot {
    Snapshot {
        services: vec!["Wi-Fi".into(), "Ethernet".into()],
        selected: Some(name.into()),
        conflict: name == "Wi-Fi",
        ready: Some(true),
        port: 8080,
        ..Default::default()
    }
}

struct Harness {
    runtime: tokio::runtime::Runtime,
    view: Entity<Workspace>,
    window: AnyWindowHandle,
    events: Rc<RefCell<Vec<WorkspaceEvent>>>,
}

impl Harness {
    fn new(cx: &mut TestAppContext, width: f32, height: f32) -> Self {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let backend = runtime.block_on(async { Arc::new(Backend::for_ui_tests()) });
        let settings = runtime.block_on(async { backend.state.settings.lock().await.clone() });
        cx.update(gpui_kit::init);
        let events = Rc::new(RefCell::new(vec![]));
        let recorded = events.clone();
        let mut view = None;
        let window = cx
            .open_window(size(px(width), px(height)), |w, cx| {
                let workspace = mount(backend, runtime.handle().clone(), settings, w, cx);
                cx.subscribe(&workspace, move |_, _, event: &WorkspaceEvent, _| {
                    recorded.borrow_mut().push(event.clone())
                })
                .detach();
                view = Some(workspace.clone());
                Root::new(workspace, w, cx)
            })
            .into();
        let app = Self {
            runtime,
            view: view.unwrap(),
            window,
            events,
        };
        app.click(cx, "Settings");
        app
    }
    fn inspect(&self, cx: &mut TestAppContext, f: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(self.window, |_, w, cx| {
            w.render_frame(cx);
            f(w, cx)
        })
        .unwrap();
        cx.run_until_parked();
    }
    fn click(&self, cx: &mut TestAppContext, id: &'static str) {
        self.inspect(cx, |w, cx| {
            assert!(w.find(id).visible(), "{id}");
            w.click(id, cx)
        });
    }
    fn wait(&self, cx: &mut TestAppContext, ready: impl Fn(&Workspace) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(6);
        loop {
            self.runtime.block_on(tokio::task::yield_now());
            cx.run_until_parked();
            if cx.update(|cx| ready(self.view.read(cx))) {
                return;
            }
            assert!(Instant::now() < deadline, "{:?}", self.events.borrow());
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn replace(&self, cx: &mut TestAppContext, id: &'static str, value: &str) {
        self.inspect(cx, |w, cx| {
            w.click(id, cx);
            assert_eq!(w.find(id).focused(), Some(true));
            w.press("secondary-a", cx);
            w.input(value, cx);
            assert_eq!(w.find(id).value(), Some(value));
        })
    }
}

#[gpui_kit::test]
fn invalid_ports_drafts_locale_and_theme(cx: &mut TestAppContext) {
    let app = Harness::new(cx, 880., 540.);
    app.replace(cx, "http_port", "65536");
    app.inspect(cx, |w, _| {
        assert_eq!(w.find("settings-save").disabled(), Some(true));
        assert_eq!(
            w.find("https_port").bounds().left(),
            w.find("http_port").bounds().left()
        );
        assert!(w.try_find("sni_consistency").is_none());
        assert!(w.try_find("upstream_servers").is_none());
    });
    app.click(cx, "locale");
    app.click(cx, "theme");
    app.click(cx, "settings-storage");
    app.click(cx, "capture_body");
    app.click(cx, "settings-proxy");
    app.inspect(cx, |w, _| {
        assert_eq!(w.find("http_port").value(), Some("65536"))
    });
    app.inspect(cx, |_, cx| {
        app.view.update(cx, |s, cx| {
            s.status = "Running".into();
            cx.emit(WorkspaceEvent::SettingsSaved {
                restart_required: true,
            });
        });
    });
    app.inspect(cx, |w, cx| {
        assert_eq!(w.find("mode-proxy").disabled(), Some(true));
        assert!(app.view.read(cx).restart_required);
        app.view.update(cx, |s, cx| {
            s.status = "Idle".into();
            cx.emit(WorkspaceEvent::ServiceChanged("Idle".into()));
        });
    });
    cx.update(|cx| assert!(!app.view.read(cx).restart_required));
    app.click(cx, "settings-reload");
    app.wait(cx, |_| true);
    app.inspect(cx, |w, _| {
        assert_eq!(w.find("http_port").value(), Some("8080"))
    });
}

// Run the real persistence path only in a private child HOME. No global
// environment mutation and no dependency on how the caller launched Cargo.
#[gpui_kit::test]
fn saves_merge_with_rules_and_survive_io_failure(cx: &mut TestAppContext) {
    let marker = "QIANLIER_TEST_SETTINGS_HOME";
    let Some(home) = std::env::var_os(marker) else {
        let dir = tempfile::tempdir().unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "routes::settings::tests::saves_merge_with_rules_and_survive_io_failure",
                "--nocapture",
            ])
            .env("HOME", dir.path())
            .env("CFFIXED_USER_HOME", dir.path())
            .env("XDG_CONFIG_HOME", dir.path())
            .env(marker, dir.path())
            .status()
            .unwrap();
        assert!(result.success());
        return;
    };
    let folder = DaoSettings::config_dir();
    assert!(folder.starts_with(&home));
    let app = Harness::new(cx, 1220., 790.);
    app.click(cx, "mode-proxy");
    app.wait(cx, |s| {
        s.settings.network_mode == qianlier::settings::NetworkMode::Proxy
    });
    assert_eq!(
        DaoSettings::load_from_file().network_mode,
        qianlier::settings::NetworkMode::Proxy
    );
    app.replace(cx, "http_port", "8443");
    app.click(cx, "settings-save");
    let notices = || {
        app.events
            .borrow()
            .iter()
            .filter(|e| matches!(e, WorkspaceEvent::Notice(_)))
            .count()
    };
    let saves = || {
        app.events
            .borrow()
            .iter()
            .filter(|e| matches!(e, WorkspaceEvent::SettingsSaved { .. }))
            .count()
    };
    app.wait(cx, |_| notices() == 1);
    assert_eq!(saves(), 0);
    app.replace(cx, "http_port", "18080");
    app.click(cx, "keepalive");
    app.click(cx, "settings-storage");
    app.click(cx, "full_persistence");
    app.replace(cx, "max_body_capture_size", "4096");
    app.inspect(cx, |w, cx| {
        app.view.update(cx, |s, cx| {
            s.patch_settings(w, cx, |settings| {
                settings.breakpoints_enabled = true;
                settings.upstream_servers = vec!["retained.invalid".into()];
                settings.max_clients = 72;
                Ok(())
            })
        })
    });
    app.wait(cx, |_| saves() == 1);
    let block = folder.join("dao_settings.json.tmp");
    std::fs::create_dir(&block).unwrap();
    app.click(cx, "settings-save");
    // The current-thread runtime has not polled the write yet.
    cx.update(|cx| {
        app.view.update(cx, |_, cx| {
            cx.emit(WorkspaceEvent::Notice("unrelated".into()))
        })
    });
    cx.run_until_parked();
    cx.update(|cx| {
        assert!(
            app.view
                .read(cx)
                .pages
                .settings
                .form
                .as_ref()
                .unwrap()
                .saving
        )
    });
    app.wait(cx, |_| notices() == 3);
    assert_eq!(saves(), 1);
    assert_eq!(DaoSettings::load_from_file().http_port, Some(8080));
    app.click(cx, "settings-proxy");
    app.inspect(cx, |w, _| {
        assert_eq!(w.find("http_port").value(), Some("18080"));
        assert_eq!(w.find("max_clients").value(), Some("72"));
    });
    std::fs::remove_dir(block).unwrap();
    app.click(cx, "settings-save");
    app.wait(cx, |_| saves() == 2);
    let saved = DaoSettings::load_from_file();
    assert_eq!(saved.http_port, Some(18080));
    assert!(saved.breakpoints_enabled && saved.full_persistence && !saved.keepalive);
    assert_eq!(saved.max_clients, 72);
    assert_eq!(saved.max_body_capture_size, 4096);
    assert_eq!(saved.upstream_servers, ["retained.invalid"]);
    app.inspect(cx, |w, _| {
        assert_eq!(w.find("settings-save").disabled(), Some(true))
    });
}

#[gpui_kit::test]
fn checks_do_not_install_and_cancellation_preserves_trust(cx: &mut TestAppContext) {
    let app = Harness::new(cx, 880., 540.);
    let log = Arc::new(Mutex::new(vec![]));
    let requests = log.clone();
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("root-ca.pem");
    std::fs::write(&source, PUBLIC_PEM).unwrap();
    cx.update(|cx| {
        app.view.update(cx, |s, _| {
            s.pages.settings.certificate.source = Some(source);
            s.pages.settings.certificate.fake = Some(Arc::new(move |action| {
                requests.lock().unwrap().push(action);
                if action == Action::Install {
                    Err("Keychain denied".into())
                } else {
                    Ok(status(false))
                }
            }));
        })
    });
    app.click(cx, "settings-ca");
    app.wait(cx, |s| s.pages.settings.certificate.status.is_some());
    app.click(cx, "ca-install");
    app.click(cx, "cancel");
    assert_eq!(*log.lock().unwrap(), [Action::Check]);
    app.click(cx, "ca-install");
    app.click(cx, "ok");
    app.wait(cx, |s| s.pages.settings.certificate.error.is_some());
    assert_eq!(*log.lock().unwrap(), [Action::Check, Action::Install]);
    assert!(
        app.events
            .borrow()
            .contains(&WorkspaceEvent::Notice("Keychain denied".into()))
    );
}

#[gpui_kit::test]
fn toolbar_navigation_only_reads_system_proxy(cx: &mut TestAppContext) {
    let app = Harness::new(cx, 880., 540.);
    app.click(cx, "Proxy");
    let requests = Arc::new(Mutex::new(vec![]));
    let log = requests.clone();
    app.inspect(cx, |w, cx| {
        app.view.update(cx, |s, cx| {
            s.pages.settings.system.fake = Some(Arc::new(move |request| {
                log.lock().unwrap().push(request);
                Ok(service("Wi-Fi"))
            }));
            s.open_system_proxy(w, cx);
        });
    });
    app.wait(cx, |s| s.pages.settings.system.snapshot.is_some());
    app.inspect(cx, |w, _| assert!(w.find("system-refresh").visible()));
    assert!(matches!(
        requests.lock().unwrap().as_slice(),
        [Request::Read(None)]
    ));
}

#[gpui_kit::test]
fn selected_service_conflicts_and_recovery_failure(cx: &mut TestAppContext) {
    let app = Harness::new(cx, 1220., 790.);
    let log = Arc::new(Mutex::new(vec![]));
    let requests = log.clone();
    cx.update(|cx| {
        app.view.update(cx, |s, _| {
            s.pages.settings.system.fake = Some(Arc::new(move |request| {
                requests.lock().unwrap().push(request.clone());
                match request {
                    Request::Read(name) => Ok(service(name.as_deref().unwrap_or("Wi-Fi"))),
                    Request::Enable(name, 8080) => Ok(Snapshot {
                        managed: Some(name.clone()),
                        ..service(&name)
                    }),
                    Request::Restore => Err("External change".into()),
                    _ => panic!("unexpected endpoint"),
                }
            }));
        })
    });
    app.click(cx, "settings-system");
    app.wait(cx, |s| s.pages.settings.system.snapshot.is_some());
    app.click(cx, "service-Wi-Fi");
    app.wait(cx, |_| log.lock().unwrap().len() == 2);
    app.inspect(cx, |w, _| {
        assert_eq!(w.find("system-enable").disabled(), Some(true))
    });
    app.click(cx, "service-Ethernet");
    app.wait(cx, |s| {
        s.pages
            .settings
            .system
            .snapshot
            .as_ref()
            .is_some_and(|v| v.allows("Ethernet", 8080))
    });
    app.inspect(cx, |w, _| {
        assert_eq!(w.find("system-enable").disabled(), Some(true))
    });
    cx.update(|cx| {
        app.view.update(cx, |s, cx| {
            s.status = "Running".into();
            s.settings.network_mode = qianlier::settings::NetworkMode::Capture;
            cx.notify();
        })
    });
    app.inspect(cx, |w, _| {
        assert_eq!(w.find("system-enable").disabled(), Some(true))
    });
    cx.update(|cx| {
        app.view.update(cx, |s, cx| {
            s.settings.network_mode = qianlier::settings::NetworkMode::Proxy;
            s.settings.http_port = Some(19090);
            cx.notify();
        })
    });
    app.click(cx, "system-enable");
    app.wait(cx, |s| {
        s.pages
            .settings
            .system
            .snapshot
            .as_ref()
            .unwrap()
            .managed
            .is_some()
    });
    cx.update(|cx| {
        app.view.update(cx, |s, cx| {
            s.status = "Idle".into();
            cx.notify();
        })
    });
    app.click(cx, "system-restore");
    app.wait(cx, |s| s.pages.settings.system.error.is_some());
    app.inspect(cx, |w, _| assert!(w.find("system-error").visible()));
    assert_eq!(
        *log.lock().unwrap(),
        [
            Request::Read(None),
            Request::Read(Some("Wi-Fi".into())),
            Request::Read(Some("Ethernet".into())),
            Request::Enable("Ethernet".into(), 8080),
            Request::Restore
        ]
    );
}

#[test]
fn public_export_rechecks_the_displayed_certificate_and_never_overwrites() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("root-ca.pem");
    let target = tmp.path().join("public.pem");
    let save = |expected: &[u8]| export(&source, &target, expected, Locale::En);
    assert!(save(PUBLIC_PEM).is_err());
    assert!(!source.exists());
    let private = b"-----BEGIN PRIVATE KEY-----\nYWJj\n-----END PRIVATE KEY-----\n";
    for invalid in [
        private.as_slice().to_vec(),
        [PUBLIC_PEM, private].concat(),
        [PUBLIC_PEM, PUBLIC_PEM].concat(),
        b"-----BEGIN CERTIFICATE-----\nYWJj\n-----END CERTIFICATE-----\n".to_vec(),
        b"invalid".to_vec(),
    ] {
        std::fs::write(&source, &invalid).unwrap();
        assert!(save(&invalid).is_err());
        assert!(!target.exists());
    }
    std::fs::write(&source, PUBLIC_PEM).unwrap();
    let expected = proxy::ca::read_public_cert(&source).unwrap();
    assert!(save(b"an earlier certificate").is_err());
    assert!(!target.exists());
    #[cfg(unix)]
    {
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&source, &link).unwrap();
        assert!(export(&link, &target, &expected, Locale::En).is_err());
        assert!(!target.exists());
    }
    #[cfg(unix)]
    {
        let alias = tmp.path().join("alias");
        std::fs::hard_link(&source, &alias).unwrap();
        assert!(save(&expected).is_err());
        std::fs::remove_file(alias).unwrap();
        assert!(!target.exists());
    }
    save(&expected).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), expected);
    assert!(save(&expected).is_err());
}

#[gpui_kit::test]
fn replacing_a_displayed_pem_blocks_export_and_trust(cx: &mut TestAppContext) {
    let app = Harness::new(cx, 880., 540.);
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("root-ca.pem");
    let target = dir.path().join("saved.pem");
    std::fs::write(&source, PUBLIC_PEM).unwrap();
    cx.update(|cx| {
        app.view.update(cx, |s, _| {
            s.pages.settings.certificate.source = Some(source.clone());
            s.pages.settings.certificate.fake = Some(Arc::new(|action| {
                assert_eq!(action, Action::Check);
                Ok(status(false))
            }));
        })
    });
    app.click(cx, "settings-ca");
    app.wait(cx, |s| s.pages.settings.certificate.status.is_some());
    app.click(cx, "ca-export");
    cx.simulate_new_path_selection(|_| None);
    app.wait(cx, |s| !s.pages.settings.certificate.busy);
    app.click(cx, "ca-export");
    std::fs::write(&source, b"invalid replacement").unwrap();
    cx.simulate_new_path_selection(|_| Some(target.clone()));
    app.wait(cx, |s| s.pages.settings.certificate.error.is_some());
    assert!(!target.exists());
    app.inspect(cx, |w, _| {
        assert_eq!(w.find("ca-export").disabled(), Some(true))
    });
    std::fs::write(&source, PUBLIC_PEM).unwrap();
    app.click(cx, "ca-check");
    app.wait(cx, |s| s.pages.settings.certificate.status.is_some());
    app.click(cx, "ca-install");
    std::fs::remove_file(&source).unwrap();
    app.click(cx, "ok");
    app.wait(cx, |s| s.pages.settings.certificate.error.is_some());
    assert!(!source.exists());
}

#[gpui_kit::test]
fn missing_root_stays_absent_until_confirmed_and_rotation_requires_idle(cx: &mut TestAppContext) {
    let app = Harness::new(cx, 880., 540.);
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("root-ca.pem");
    let target = dir.path().join("exported.pem");
    let calls = Arc::new(Mutex::new(vec![]));
    let log = calls.clone();
    let fixture = source.clone();
    cx.update(|cx| {
        app.view.update(cx, |s, _| {
            let panel = &mut s.pages.settings.certificate;
            panel.source = Some(source.clone());
            panel.fake = Some(Arc::new(move |action| {
                log.lock().unwrap().push(action);
                if action == Action::Install {
                    std::fs::write(&fixture, PUBLIC_PEM).unwrap();
                }
                Ok(CaStatus {
                    exists: fixture.exists(),
                    ..status(action == Action::Install)
                })
            }));
        })
    });
    app.click(cx, "settings-ca");
    app.wait(cx, |s| s.pages.settings.certificate.status.is_some());
    app.inspect(cx, |w, _| {
        assert_eq!(w.find("ca-export").disabled(), Some(true))
    });
    app.click(cx, "ca-install");
    assert!(!source.exists());
    app.click(cx, "ok");
    app.wait(cx, |s| {
        s.pages
            .settings
            .certificate
            .status
            .as_ref()
            .is_some_and(|v| v.trusted)
    });
    app.click(cx, "ca-export");
    cx.simulate_new_path_selection(|_| Some(target.clone()));
    app.wait(cx, |s| !s.pages.settings.certificate.busy);
    assert_eq!(std::fs::read(target).unwrap(), PUBLIC_PEM);
    app.click(cx, "ca-remove");
    app.click(cx, "ok");
    app.wait(cx, |s| {
        s.pages
            .settings
            .certificate
            .status
            .as_ref()
            .is_some_and(|v| !v.trusted)
    });
    for service in ["Running", "Idle"] {
        cx.update(|cx| {
            app.view.update(cx, |s, cx| {
                s.status = service.into();
                cx.notify();
            })
        });
        if service == "Running" {
            app.inspect(cx, |w, _| {
                assert_eq!(w.find("ca-rotate").disabled(), Some(true))
            });
        }
    }
    app.click(cx, "ca-rotate");
    app.click(cx, "ok");
    app.wait(cx, |s| !s.pages.settings.certificate.busy);
    assert_eq!(
        *calls.lock().unwrap(),
        [
            Action::Check,
            Action::Install,
            Action::Remove,
            Action::Rotate
        ]
    );
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn title_proxy_uses_confirmed_snapshot_and_requires_permission(cx: &mut TestAppContext) {
    let app = Harness::new(cx, 880., 540.);
    let writes = Arc::new(Mutex::new(vec![]));
    let requests = writes.clone();
    cx.update(|cx| {
        app.view.update(cx, |s, cx| {
            s.chinese = false;
            let panel = &mut s.pages.settings.system;
            panel.fake = Some(Arc::new(move |request| {
                let mut state = service("Ethernet");
                if !matches!(request, Request::Read(_)) {
                    if let Request::Enable(name, 8080) = &request {
                        state.managed = Some(name.clone());
                    }
                    requests.lock().unwrap().push(request);
                }
                Ok(state)
            }));
            cx.notify();
        });
    });
    app.click(cx, "Proxy");
    app.wait(cx, |s| s.pages.settings.system.snapshot.is_some());
    cx.update(|cx| {
        app.view.update(cx, |s, cx| {
            s.status = "Running".into();
            s.running = Some(crate::events::Running {
                mode: qianlier::settings::NetworkMode::Proxy,
                ports: Some((8080, 8443)),
            });
            cx.notify();
        })
    });
    app.inspect(cx, |w, cx| {
        let button = w.find("system-proxy");
        assert_eq!(button.checked(), Some(false));
        assert!(button.label().unwrap().contains("Off"));
        w.focus(&app.view.read(cx).menu_focus.run.clone(), cx);
        w.press("shift-tab", cx);
        w.render_frame(cx);
        assert!(app.view.read(cx).menu_focus.system_proxy.is_focused(w));
        assert!(w.find("system-proxy-hint").visible());
        w.press("enter", cx);
    });
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    app.wait(cx, |s| !s.system_confirming());
    assert!(writes.lock().unwrap().is_empty());
    app.click(cx, "system-proxy");
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Enable");
    app.wait(cx, |s| {
        s.pages
            .settings
            .system
            .snapshot
            .as_ref()
            .unwrap()
            .managed
            .is_some()
    });
    app.inspect(cx, |w, cx| {
        let button = w.find("system-proxy");
        assert_eq!(button.checked(), Some(true));
        assert!(button.label().unwrap().contains("On · Restore"));
        w.press("tab", cx);
        w.render_frame(cx);
        assert!(w.find("run-hint").visible());
        assert!(w.try_find("system-proxy-hint").is_none());
    });
    app.click(cx, "system-proxy");
    app.wait(cx, |s| {
        s.pages
            .settings
            .system
            .snapshot
            .as_ref()
            .unwrap()
            .managed
            .is_none()
    });
    assert_eq!(
        *writes.lock().unwrap(),
        vec![Request::Enable("Ethernet".into(), 8080), Request::Restore]
    );
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn system_proxy_controls_stay_available_outside_proxy_route(cx: &mut TestAppContext) {
    let app = Harness::new(cx, 880., 540.);
    let writes = Arc::new(Mutex::new(vec![]));
    let requests = writes.clone();
    cx.update(|cx| {
        app.view.update(cx, |s, cx| {
            s.chinese = false;
            let panel = &mut s.pages.settings.system;
            panel.fake = Some(Arc::new(move |request| {
                let mut state = service("Ethernet");
                if !matches!(request, Request::Read(_)) {
                    if let Request::Enable(name, 8080) = &request {
                        state.managed = Some(name.clone());
                    }
                    requests.lock().unwrap().push(request);
                }
                Ok(state)
            }));
            cx.notify();
        });
    });
    app.click(cx, "Proxy");
    app.wait(cx, |s| s.pages.settings.system.snapshot.is_some());
    cx.update(|cx| {
        app.view.update(cx, |s, cx| {
            s.status = "Running".into();
            s.running = Some(crate::events::Running {
                mode: qianlier::settings::NetworkMode::Proxy,
                ports: Some((8080, 8443)),
            });
            cx.notify();
        })
    });
    app.click(cx, "Devices");
    app.inspect(cx, |w, cx| {
        assert_eq!(app.view.read(cx).route, crate::Route::Devices);
        assert_eq!(w.find("run").label(), Some("Stop proxy"));
        let button = w.find("system-proxy");
        assert!(button.visible());
        assert_eq!(button.checked(), Some(false));
        assert!(button.label().unwrap().contains("Off"));
        assert_ne!(button.disabled(), Some(true));
    });
    app.click(cx, "system-proxy");
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Enable");
    app.wait(cx, |s| {
        s.pages
            .settings
            .system
            .snapshot
            .as_ref()
            .unwrap()
            .managed
            .is_some()
    });
    app.inspect(cx, |w, cx| {
        assert_eq!(app.view.read(cx).route, crate::Route::Devices);
        assert_eq!(w.find("run").label(), Some("Stop proxy"));
        let button = w.find("system-proxy");
        assert_eq!(button.checked(), Some(true));
        assert!(button.label().unwrap().contains("On · Restore"));
        assert_ne!(button.disabled(), Some(true));
    });
    app.click(cx, "Settings");
    app.inspect(cx, |w, cx| {
        assert_eq!(app.view.read(cx).route, crate::Route::Settings);
        assert_eq!(w.find("run").label(), Some("Stop proxy"));
        let button = w.find("system-proxy");
        assert_eq!(button.checked(), Some(true));
        assert!(button.label().unwrap().contains("On · Restore"));
    });
    app.click(cx, "system-proxy");
    app.wait(cx, |s| {
        s.pages
            .settings
            .system
            .snapshot
            .as_ref()
            .unwrap()
            .managed
            .is_none()
    });
    assert_eq!(
        *writes.lock().unwrap(),
        vec![Request::Enable("Ethernet".into(), 8080), Request::Restore]
    );
}
