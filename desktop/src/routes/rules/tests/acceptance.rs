//! One production Workspace and Service in a private process. Only the fixture
//! owner, isolated ports and the disk reload between proxy runs are test setup.
mod transport;

use super::{
    super::loopback::{reply, request},
    drain, patch_settings,
};
use crate::{Workspace, WorkspaceEvent};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, ElementId, Entity, TestAppContext, Window,
    component::Root,
    px, size,
    test::{ElementSnapshot, TestQueryExt, TestWindowExt},
};
use proxy::breakpoint::{BreakpointDecision, BreakpointHit, BreakpointMessage, BreakpointPhase};
use qianlier::{
    Backend, commands::proxy::breakpoint_respond, service::tunnel::BindPolicy,
    settings::DaoSettings,
};
use std::{
    cell::RefCell,
    future::Future,
    net::SocketAddr,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{net::TcpListener, runtime::Runtime, time::timeout};

fn isolated() -> Option<PathBuf> {
    const MARKER: &str = "QIANLIER_ACCEPT_RULES_HOME";
    if let Some(home) = std::env::var_os(MARKER) {
        let home = PathBuf::from(home);
        assert!(DaoSettings::config_dir().starts_with(&home));
        assert!(proxy::ca::RootCa::ca_dir_path().starts_with(&home));
        assert!(!settings_file().exists());
        return Some(home);
    }
    let dir = tempfile::tempdir().unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap());
    for key in [
        MARKER,
        "HOME",
        "CFFIXED_USER_HOME",
        "APPDATA",
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
        "XDG_RUNTIME_DIR",
    ] {
        child.env(key, dir.path());
    }
    // Route child diagnostics through libtest so they cannot split the parent's result line.
    let output = child
        .current_dir(dir.path())
        .args([
            "--exact",
            "routes::rules::tests::acceptance::saved_rules_on_live_service",
            "--nocapture",
        ])
        .output()
        .expect("run isolated saved rules test");
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        println!("[child stdout] {line}");
    }
    for line in String::from_utf8_lossy(&output.stderr).lines() {
        eprintln!("[child stderr] {line}");
    }
    assert!(
        output.status.success(),
        "isolated saved rules test exited with {}",
        output.status
    );
    assert!(
        dir.path().join("complete").is_file(),
        "isolated saved rules test did not complete"
    );
    None
}

fn settings_file() -> PathBuf {
    DaoSettings::config_dir().join("dao_settings.json")
}

struct Harness {
    rt: Runtime,
    owner: Arc<Backend>,
    view: Entity<Workspace>,
    window: AnyWindowHandle,
    ids: Rc<RefCell<Vec<String>>>,
    origin: TcpListener,
    http: SocketAddr,
    https: SocketAddr,
    gateway: SocketAddr,
    memory_gateway: qianlier::TestGatewayIo,
}

impl Harness {
    fn new(cx: &mut TestAppContext) -> Self {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (owner, origin, http, https, gateway, memory_gateway, initial) = rt.block_on(async {
            let memory_gateway = qianlier::TestGatewayIo::default();
            let owner = Arc::new(
                Backend::for_ui_tests_with_loopback_proxy_and_memory_gateway(
                    qianlier::TestDeviceDataDir::create().unwrap(),
                    memory_gateway.clone(),
                ),
            );
            let reserve = || TcpListener::bind("127.0.0.1:0");
            let origin = reserve().await.unwrap();
            let plain = reserve().await.unwrap();
            let secure = reserve().await.unwrap();
            let http = plain.local_addr().unwrap();
            let https = secure.local_addr().unwrap();
            let gateway = reserve().await.unwrap().local_addr().unwrap();
            // Select a private ephemeral port, then leave the gateway idle
            // so Service::connect has to start it automatically each time.
            owner
                .gateway
                .start_with_policy(BindPolicy {
                    host: gateway.ip().to_string(),
                    port: gateway.port(),
                })
                .await
                .unwrap();
            owner.gateway.stop().await;
            patch_settings(&owner.state, |cfg| {
                cfg.http_port = Some(http.port());
                cfg.https_port = Some(https.port());
                cfg.storage_enabled = false;
                Ok(())
            })
            .await
            .unwrap();
            let initial = owner.state.settings.lock().await.clone();
            (owner, origin, http, https, gateway, memory_gateway, initial)
        });
        cx.update(gpui_kit::init);
        let ids = Rc::new(RefCell::new(Vec::new()));
        let seen = ids.clone();
        let mut view = None;
        let window = cx
            .open_window(size(px(1300.), px(1120.)), |w, cx| {
                let workspace = crate::mount(owner.clone(), rt.handle().clone(), initial, w, cx);
                cx.subscribe(&workspace, move |_, _, event: &WorkspaceEvent, _| {
                    if let WorkspaceEvent::Breakpoint { id } = event {
                        assert!(!seen.borrow().contains(id));
                        seen.borrow_mut().push(id.clone());
                    }
                })
                .detach();
                view = Some(workspace.clone());
                Root::new(workspace, w, cx)
            })
            .into();
        Self {
            rt,
            owner,
            view: view.unwrap(),
            window,
            ids,
            origin,
            http,
            https,
            gateway,
            memory_gateway,
        }
    }

    fn ui(&self, cx: &mut TestAppContext, action: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(self.window, |_, w, cx| {
            w.render_frame(cx);
            action(w, cx)
        })
        .unwrap();
        cx.run_until_parked();
    }

    #[track_caller]
    fn wait(&self, cx: &TestAppContext, ready: impl Fn(&Workspace) -> bool) {
        drain(&self.rt, cx, &self.view, ready)
    }

    #[track_caller]
    fn run<T>(&self, future: impl Future<Output = T>) -> T {
        self.rt
            .block_on(async { timeout(Duration::from_secs(5), future).await })
            .expect("loopback timed out")
    }

    fn wait_for_control(&self, cx: &mut TestAppContext, id: String) {
        let start = Instant::now();
        loop {
            self.rt.block_on(tokio::task::yield_now());
            let mut ready = false;
            self.ui(cx, |w, _| ready = w.try_find(id.clone()).is_some());
            if ready {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "missing {id}");
        }
    }

    fn addr(&self) -> SocketAddr {
        self.origin.local_addr().unwrap()
    }

    fn listeners(&self, running: bool) {
        #[cfg(target_os = "macos")]
        {
            let pid = std::process::id().to_string();
            let result = Command::new("/usr/sbin/lsof")
                .args(["-nP", "-a", "-p", &pid, "-iTCP", "-sTCP:LISTEN", "-Fn"])
                .output()
                .unwrap();
            assert!(result.status.success());
            let mut actual: Vec<_> = String::from_utf8(result.stdout)
                .unwrap()
                .lines()
                .filter_map(|s| s.strip_prefix('n'))
                .map(|s| s.parse::<SocketAddr>().unwrap())
                .collect();
            let mut expected = vec![self.addr()];
            if running {
                expected.extend([self.http, self.https]);
            }
            actual.sort();
            expected.sort();
            println!("lsof pid={pid} running={running} listeners={actual:?}");
            assert_eq!(actual, expected);
        }
        if !running {
            for addr in [self.http, self.https] {
                assert!(
                    std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(250))
                        .is_err()
                );
            }
            assert_eq!(self.memory_gateway.active_listeners(), 0);
        }
    }

    fn launch(&self, cx: &mut TestAppContext) -> DaoSettings {
        let disk = DaoSettings::load_from_file();
        assert_eq!(disk.http_port, Some(self.http.port()));
        assert_eq!(disk.https_port, Some(self.https.port()));
        assert_eq!(
            self.owner.gateway.bind_policy().to_socket_addr().unwrap(),
            self.gateway
        );
        assert!(
            [self.http, self.https, self.gateway, self.addr()]
                .iter()
                .all(|addr| addr.ip().is_loopback())
        );
        assert_eq!(self.owner.gateway.state().as_str(), "idle");
        // A fixture must never call Backend::open (system proxy recovery).
        // Give the existing owner only the deserialized file for this start.
        *self.owner.state.settings.blocking_lock() = disk.clone();
        self.ui(cx, |w, cx| {
            w.click("Proxy", cx);
            w.click("run", cx);
        });
        self.wait(cx, |s| s.status() == "Running");
        assert_eq!(self.owner.gateway.state().as_str(), "listening");
        assert_eq!(self.memory_gateway.active_listeners(), 1);
        self.listeners(true);
        disk
    }

    fn stop(&self, cx: &mut TestAppContext) {
        // Settings notifications can cover the title bar while the test clock is parked.
        self.ui(cx, |w, cx| {
            use gpui_kit::component::WindowExt;
            w.clear_notifications(cx);
        });
        cx.executor().advance_clock(Duration::from_millis(500));
        self.ui(cx, |w, cx| {
            w.click("Proxy", cx);
            w.click("run", cx);
        });
        self.wait(cx, |s| s.status() == "Idle" && !s.restart_required);
        assert_eq!(self.owner.gateway.state().as_str(), "idle");
        assert_eq!(self.memory_gateway.active_listeners(), 0);
        self.listeners(false);
    }
}

fn fill(w: &mut Window, cx: &mut App, id: &'static str, text: &str) {
    w.click(id, cx);
    w.input(text, cx);
    assert_eq!(w.find(id).value(), Some(text));
}

fn named_scope(field: &ElementSnapshot, key: &str) -> ElementId {
    field
        .path()
        .iter()
        .find(|id| matches!(id, ElementId::NamedInteger(name, _) if name.as_ref() == key))
        .unwrap()
        .clone()
}

fn save_breakpoints(app: &Harness, cx: &mut TestAppContext) {
    app.ui(cx, |w, cx| {
        w.click("Breakpoints", cx);
        w.click("bp-global", cx);
    });
    app.wait(cx, |s| s.settings.breakpoints_enabled);
    for (index, (path, phase, method)) in [
        ("/req", "Request", "get"),
        ("/res", "Response", "GET"),
        ("/both", "Both", "GET"),
        ("/skip", "Both", "POST"),
    ]
    .into_iter()
    .enumerate()
    {
        app.ui(cx, |w, cx| {
            w.click("new-Breakpoint", cx);
            fill(w, cx, "rule-name", phase);
            fill(w, cx, "rule-method", method);
            fill(w, cx, "rule-pattern", path);
            w.click(format!("phase-{phase}"), cx);
            w.click("save-rule", cx);
        });
        app.wait(cx, |s| {
            s.settings.breakpoint_rules.len() == index + 1
                && s.pages.rules.breakpoints.editor.is_none()
        });
    }
}

fn save_policies(app: &Harness, cx: &mut TestAppContext, home: &Path) {
    app.ui(cx, |w, cx| {
        w.click("Settings", cx);
        w.click("max_clients", cx);
        w.press("secondary-a", cx);
        w.input("73", cx);
        w.click("Rewrite", cx);
        w.click("new-Rewrite", cx);
        fill(w, cx, "rule-name", "seven");
        fill(w, cx, "rule-pattern", "/rewrite");
        let target = format!("http://{}/edited?remove=1", app.addr());
        for (action, key, value) in [
            ("SetHeader", "X-Test", "yes"),
            ("RemoveHeader", "X-Delete", ""),
            ("SetUrl", "", target.as_str()),
            ("SetBody", "", "edit"),
            ("SetStatus", "", "202"),
            ("SetQuery", "new", "2"),
            ("RemoveQuery", "remove", ""),
        ] {
            w.click(format!("add-{action}"), cx);
            for (name, text) in [("action-key", key), ("action-value", value)] {
                if text.is_empty() {
                    continue;
                }
                let field = if action == "SetBody" {
                    w.find_all_by_label("Set body")
                        .into_iter()
                        .find(|e| e.value().is_some())
                        .unwrap()
                } else {
                    w.find_all(name).pop().unwrap()
                };
                let path = field.path();
                let mut scope = w.within(named_scope(&field, "rewrite-action"));
                let id = path.last().unwrap().clone();
                scope.click(id.clone(), cx);
                scope.input(text, cx);
                assert_eq!(scope.find(id).value(), Some(text));
            }
        }
        w.click("save-rule", cx);
    });
    app.wait(cx, |s| {
        s.settings.rewrite_rules.len() == 1 && s.pages.rules.policies.editor.is_none()
    });
    let first = DaoSettings::load_from_file();
    assert_eq!(first.rewrite_rules[0].actions.len(), 7);
    app.ui(cx, |w, cx| {
        w.click("Settings", cx);
        assert_eq!(w.find("max_clients").value(), Some("73"));
        w.click("settings-save", cx);
    });
    app.wait(cx, |s| s.settings.max_clients == 73);
    assert_eq!(
        DaoSettings::load_from_file().rewrite_rules,
        first.rewrite_rules
    );
    let file = home.join("sample.txt");
    std::fs::write(&file, "local-file").unwrap();
    let remote = format!("http://127.0.0.2:{}/target", app.addr().port());
    app.ui(cx, |w, cx| w.click("Rewrite", cx));
    for (index, (kind, pattern, target)) in [
        ("Local", "/file", file.to_str().unwrap()),
        ("Remote", "/map", remote.as_str()),
        ("Dns", "127.0.0.2", "127.0.0.1"),
    ]
    .into_iter()
    .enumerate()
    {
        app.ui(cx, |w, cx| {
            w.click(format!("filter-Rules({kind})"), cx);
            w.click(format!("new-{kind}"), cx);
            fill(w, cx, "rule-name", kind);
            fill(w, cx, "rule-pattern", pattern);
            fill(w, cx, "rule-target", target);
            w.click("save-rule", cx);
        });
        app.wait(cx, |s| {
            s.settings.map_rules.len() + s.settings.dns_spoof_rules.len() == index + 1
                && s.pages.rules.policies.editor.is_none()
        });
    }
    app.ui(cx, |w, cx| {
        w.click("filter-Network", cx);
        w.click("3G", cx);
        w.click("throttle", cx);
        w.click("no-cache", cx);
    });
    app.wait(cx, |s| {
        s.settings.throttle_enabled
            && s.settings.throttle_profile == "3G"
            && s.settings.no_cache_enabled
            && s.restart_required
    });
    app.ui(cx, |w, _| assert!(w.find("rules-restart").visible()));
}

fn scripts(app: &Harness, cx: &mut TestAppContext) {
    let before = std::fs::read(settings_file()).unwrap();
    let settings = app.owner.state.settings.blocking_lock().clone();
    let revision = *app.owner.revision.borrow();
    app.ui(cx, |w, cx| {
        w.click("Scripts", cx);
        w.click("legacy-scripts", cx);
    });
    for (id, sample) in [
        ("graphql", "redacted"),
        ("pricing", "ctx.mock"),
        ("auth", "secrets.token"),
    ] {
        app.ui(cx, |w, cx| {
            w.click(id, cx);
            let code = w.find_by_label("Example code");
            let field = code.path().last().unwrap().clone();
            assert!(code.value().unwrap().contains(sample));
            w.click(field.clone(), cx);
            w.press("secondary-a", cx);
            w.input("modify", cx);
            w.press("backspace", cx);
            assert_eq!(w.find(field).value(), code.value());
            for button in ["save-rule", "save"] {
                assert!(w.try_find(button).is_none());
            }
            // The title bar keeps the global proxy control; the editor adds no run button.
            assert_eq!(w.find_all("run").len(), 1);
        });
        app.run(async {
            assert!(
                timeout(Duration::from_millis(100), app.origin.accept())
                    .await
                    .is_err()
            )
        });
        cx.run_until_parked();
        assert_eq!(std::fs::read(settings_file()).unwrap(), before);
        assert_eq!(*app.owner.state.settings.blocking_lock(), settings);
        assert_eq!(*app.owner.revision.borrow(), revision);
        println!("R3 {id} readonly, unchanged file/settings/revision, origin accepts=0");
    }
}

impl Harness {
    fn transfer(&self, path: &str) -> (String, String) {
        self.run(async { tokio::join!(reply(&self.origin), request(self.http, self.addr(), path)) })
    }

    fn decide(
        &self,
        cx: &mut TestAppContext,
        hit: &BreakpointHit,
        page: &'static str,
        button: &'static str,
    ) {
        self.ui(cx, |w, cx| {
            w.click(page, cx);
            assert_eq!(w.find_all("Forward").len(), 1);
            assert!(w.find(button).visible());
            let field = w
                .elements()
                .into_iter()
                .find(|e| {
                    let message = e
                        .value()
                        .and_then(|v| serde_json::from_str::<BreakpointMessage>(v).ok());
                    message.as_ref() == Some(&hit.message)
                })
                .expect("queue head must show the real paused message");
            if button == "Replace and forward" {
                let mut edited = hit.message.clone();
                if hit.phase == BreakpointPhase::Request {
                    edited.url.push_str("?edited=yes");
                    edited.body = Some("edit".into());
                } else {
                    edited.status = Some(201);
                    edited.body = Some("sent".into());
                }
                let id = named_scope(&field, "input");
                w.click(id.clone(), cx);
                w.press("secondary-a", cx);
                w.input(&serde_json::to_string(&edited).unwrap(), cx);
                let actual = w.find(id);
                assert_eq!(
                    serde_json::from_str::<BreakpointMessage>(actual.value().unwrap()).unwrap(),
                    edited
                );
            }
            w.click(button, cx);
            if button == "Abort" {
                assert!(w.find("confirm-abort").visible());
                w.click("confirm-abort", cx);
            }
        });
        println!(
            "R1 page={page} rule={} id={} phase={:?} decision={button}",
            hit.rule_id, hit.id, hit.phase
        );
    }

    fn stale(&self, hit: &BreakpointHit) {
        let error = self
            .run(breakpoint_respond(
                &self.owner.state,
                hit.id.clone(),
                BreakpointDecision::Abort,
            ))
            .unwrap_err();
        assert!(
            error.contains(&hit.id) && error.contains("stale"),
            "{error}"
        );
    }
}

fn verify_breakpoints(app: &Harness, cx: &mut TestAppContext, cfg: &DaoSettings) {
    use BreakpointPhase::{Request, Response};
    let mut events = app
        .owner
        .state
        .service
        .blocking_lock()
        .subscribe_breakpoints();
    let mut next = |cx: &TestAppContext, index: usize, phase| {
        let hit = app.run(events.recv()).unwrap();
        let rule = &cfg.breakpoint_rules[index];
        assert_eq!(hit.rule_id, rule.id);
        assert_eq!(hit.phase, phase);
        assert!(hit.message.url.contains(&rule.url_pattern));
        app.wait(cx, |_| app.ids.borrow().last() == Some(&hit.id));
        hit
    };
    let send = |path| app.rt.spawn(request(app.http, app.addr(), path));
    let first = send("/req");
    let req = next(cx, 0, Request);
    let second = send("/res");
    let raw = app.run(reply(&app.origin));
    assert!(raw.starts_with("get /res ") && raw.ends_with("seed"));
    let res = next(cx, 1, Response);
    assert_eq!(res.message.body.as_deref(), Some("real"));
    assert_eq!(&*app.ids.borrow(), &[req.id.clone(), res.id.clone()]);
    app.decide(cx, &req, "Rewrite", "Forward");
    let raw = app.run(reply(&app.origin));
    assert!(raw.starts_with("get /req ") && raw.ends_with("seed"));
    let response = app.run(first).unwrap();
    assert!(response.starts_with("HTTP/1.1 200") && response.ends_with("real"));
    app.stale(&req);
    assert!(!second.is_finished());
    app.decide(cx, &res, "Scripts", "Abort");
    let response = app.run(second).unwrap();
    assert!(
        response.starts_with("HTTP/1.1 502")
            && response.ends_with("Response aborted by breakpoint")
    );
    app.stale(&res);
    println!(
        "R1 FIFO request seed -> 200 real, response real -> 502 abort; duplicate decisions rejected"
    );
    let both = send("/both");
    let req = next(cx, 2, Request);
    app.decide(cx, &req, "Breakpoints", "Replace and forward");
    let raw = app.run(reply(&app.origin));
    assert!(
        raw.starts_with("get /both?edited=yes ") && raw.ends_with("edit"),
        "{raw}"
    );
    let res = next(cx, 2, Response);
    assert_eq!(res.message.body.as_deref(), Some("real"));
    app.decide(cx, &res, "Rewrite", "Replace and forward");
    let response = app.run(both).unwrap();
    assert!(response.starts_with("HTTP/1.1 201") && response.ends_with("sent"));
    println!("R1 Both origin /both?edited=yes edit, client 201 sent");
    let aborted = send("/req");
    let hit = next(cx, 0, Request);
    app.decide(cx, &hit, "Scripts", "Abort");
    assert!(app.run(aborted).unwrap().starts_with("HTTP/1.1 403"));
    app.run(async {
        assert!(
            timeout(Duration::from_millis(100), app.origin.accept())
                .await
                .is_err()
        )
    });
    assert!(app.transfer("/skip").1.ends_with("real"));
    assert_eq!(app.ids.borrow().len(), 5);
    app.ui(cx, |w, _| assert!(w.try_find("Forward").is_none()));
    println!("R1 request 403 origin accepts=0; GET bypassed POST rule");
    let manual = send("/js/req");
    let hit = next(cx, 0, Request);
    app.ui(cx, |w, cx| w.click("choose-script", cx));
    app.ui(cx, |w, cx| {
        w.press("down", cx);
        w.press("enter", cx);
    });
    app.ui(cx, |w, cx| w.click("send-script", cx));
    let raw = app.run(reply(&app.origin));
    assert!(
        raw.starts_with("get /js/req?page=2 ") && raw.matches("x-debug: local").count() == 1,
        "{raw}"
    );
    assert!(app.run(manual).unwrap().ends_with("real"));
    app.stale(&hit);
    assert!(events.try_recv().is_err());
    app.wait(cx, |s| s.pending_breakpoint_count() == 0);
}

fn verify_policies(app: &Harness) {
    assert!(
        app.run(request(app.http, app.addr(), "/file"))
            .ends_with("local-file")
    );
    for path in ["/rewrite", "/map"] {
        let start = Instant::now();
        let (raw, response) = app.transfer(path);
        let elapsed = start.elapsed();
        let response = response.to_ascii_lowercase();
        assert!(elapsed >= Duration::from_millis(145));
        assert!(!raw.contains("if-none-match") && raw.contains("cache-control: no-cache"));
        if path == "/rewrite" {
            assert!(raw.starts_with("get /edited?new=2 "), "{raw}");
            for side in [&raw, &response] {
                assert!(
                    side.contains("x-test: yes")
                        && !side.contains("x-delete")
                        && side.ends_with("edit"),
                    "{side}"
                );
            }
            assert!(response.starts_with("http/1.1 202"));
        } else {
            assert!(raw.starts_with("get /target ") && raw.ends_with("seed"));
            assert!(response.starts_with("http/1.1 200") && response.ends_with("real"));
        }
        println!(
            "R2 local-file matched, {path} origin={} client={} no-cache elapsed={elapsed:?}",
            raw.lines().next().unwrap(),
            response.lines().next().unwrap()
        );
    }
}

fn disable_and_restart(app: &Harness, cx: &mut TestAppContext, saved: &DaoSettings) {
    app.ui(cx, |w, cx| {
        w.click("Scripts", cx);
        w.click(format!("script-edit-{}", saved.request_scripts[0].id), cx);
        w.click("script-auto", cx);
        w.click("script-save", cx);
    });
    app.wait(cx, |s| {
        !s.settings.request_scripts[0].automatic && s.restart_required
    });
    let id = &saved.rewrite_rules[0].id;
    let bytes = std::fs::read(settings_file()).unwrap();
    app.ui(cx, |w, cx| {
        w.click("Rewrite", cx);
        w.click("filter-Rules(Rewrite)", cx);
        w.click(format!("edit-Rewrite-{id}"), cx);
        w.click("rule-pattern", cx);
        w.press("secondary-a", cx);
        w.press("backspace", cx);
        w.click("save-rule", cx);
    });
    app.wait(cx, |s| s.pages.rules.policies.error.is_some());
    assert_eq!(std::fs::read(settings_file()).unwrap(), bytes);
    assert_eq!(
        app.owner.state.settings.blocking_lock().rewrite_rules,
        saved.rewrite_rules
    );
    app.ui(cx, |w, cx| {
        w.click("cancel-rule", cx);
        w.click(format!("toggle-Rewrite-{id}"), cx);
    });
    app.wait(cx, |s| {
        !s.settings.rewrite_rules[0].enabled && s.restart_required
    });
    app.ui(cx, |w, cx| {
        w.click("Breakpoints", cx);
        w.click("bp-global", cx);
    });
    app.wait(cx, |s| !s.settings.breakpoints_enabled);
    assert!(app.transfer("/rewrite").1.starts_with("HTTP/1.1 202"));

    let mut events = app
        .owner
        .state
        .service
        .blocking_lock()
        .subscribe_breakpoints();
    if std::env::var_os("QIANLIER_VERIFY_REAL_TIMEOUT").is_some() {
        let start = Instant::now();
        let unanswered = app.rt.spawn(request(app.http, app.addr(), "/req"));
        let expired = app.run(events.recv()).unwrap();
        app.wait(cx, |_| app.ids.borrow().last() == Some(&expired.id));
        app.ui(cx, |w, _| assert!(w.find("Forward").visible()));
        let response = app.rt.block_on(async {
            timeout(Duration::from_secs(70), unanswered)
                .await
                .unwrap()
                .unwrap()
        });
        assert!(start.elapsed() >= Duration::from_secs(59));
        assert!(response.starts_with("HTTP/1.1 403"));
        app.stale(&expired);
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        app.ui(cx, |w, _| assert!(w.try_find("Forward").is_none()));
        println!(
            "R1 deadline {:?} id={} client 403, late decision rejected",
            start.elapsed(),
            expired.id
        );
    }
    let pending = app.rt.spawn(request(app.http, app.addr(), "/req"));
    let hit = app.run(events.recv()).unwrap();
    app.wait(cx, |_| app.ids.borrow().last() == Some(&hit.id));
    app.stop(cx);
    let response = app.run(pending).unwrap();
    assert!(response.is_empty() || response.starts_with("HTTP/1.1 403"));
    app.ui(cx, |w, _| assert!(w.try_find("Forward").is_none()));
    let disk = app.launch(cx);
    assert!(!disk.breakpoints_enabled && !disk.rewrite_rules[0].enabled);
    assert_eq!(disk.breakpoint_rules, saved.breakpoint_rules);
    assert!(!disk.request_scripts[0].automatic);
    assert!(app.transfer("/js/users").0.starts_with("get /js/users "));
    for path in ["/req", "/rewrite"] {
        let (raw, response) = app.transfer(path);
        assert!(
            raw.starts_with(&format!("get {path} "))
                && raw.ends_with("seed")
                && raw.contains("x-delete: old")
        );
        assert!(response.starts_with("HTTP/1.1 200") && response.ends_with("real"));
    }
    assert!(events.try_recv().is_err());
    println!(
        "R1/R2 bad edit rejected, disabled snapshot took effect only after restart, shutdown cleared pending id={}",
        hit.id
    );
}

#[gpui_kit::test]
fn saved_rules_on_live_service(cx: &mut TestAppContext) {
    let Some(home) = isolated() else { return };
    // The real ProxyService thread wakes the Workspace broadcast subscriber.
    cx.executor().allow_parking();
    let app = Harness::new(cx);
    app.ui(cx, |w, cx| w.click("locale", cx));
    app.launch(cx);
    scripts(&app, cx);
    app.ui(cx, |w, cx| {
        w.click("legacy-scripts", cx);
        w.click("script-new", cx);
        w.click("script-scope", cx);
        w.press("secondary-a", cx);
        w.input(&format!("http://{}/js/*", app.addr()), cx);
        w.click("script-auto", cx);
        w.click("script-preview", cx);
    });
    app.wait(cx, |s| {
        s.pages
            .rules
            .scripts
            .editor
            .as_ref()
            .is_some_and(|d| d.preview.is_some())
    });
    assert!(
        app.owner
            .state
            .settings
            .blocking_lock()
            .request_scripts
            .is_empty()
    );
    app.ui(cx, |w, cx| {
        assert!(
            w.find_by_label("Before and after")
                .value()
                .unwrap()
                .contains("page=2")
        );
        w.click("script-save", cx);
        w.click("script-confirm", cx);
    });
    app.wait(cx, |s| {
        s.settings.request_scripts.len() == 1 && s.pages.rules.scripts.editor.is_none()
    });
    assert!(app.transfer("/js/users").0.starts_with("get /js/users "));
    save_breakpoints(&app, cx);
    save_policies(&app, cx, &home);
    for path in ["/both", "/rewrite"] {
        let (raw, resp) = app.transfer(path);
        assert!(
            raw.starts_with(&format!("get {path} "))
                && raw.ends_with("seed")
                && raw.contains("if-none-match: old")
        );
        assert!(resp.starts_with("HTTP/1.1 200") && resp.ends_with("real"));
    }
    println!("R1/R2 before restart: no pause, original URL, body, cache and 200 response");
    transport::ssl_host(&app, cx, true);
    let before = DaoSettings::load_from_file();
    transport::websocket(&app);
    app.stop(cx);
    let disk = app.launch(cx);
    assert_eq!(disk, before);
    assert_eq!(disk.max_clients, 73);
    assert!(disk.request_scripts[0].automatic);
    let raw = app.transfer("/js/users").0;
    assert!(
        raw.starts_with("get /js/users?page=2 ")
            && raw.contains("x-debug: local")
            && raw.ends_with("seed"),
        "{raw}"
    );
    verify_breakpoints(&app, cx, &disk);
    transport::binary_breakpoints(&app, cx);
    verify_policies(&app);
    transport::tls_attempt(&app);
    transport::ssl_host(&app, cx, false);
    transport::websocket(&app);
    disable_and_restart(&app, cx, &disk);
    app.stop(cx);
    std::fs::write(home.join("complete"), []).unwrap();
}
