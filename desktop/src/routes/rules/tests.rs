mod acceptance;

use super::{BreakpointPhase, Change, Kind, Locale, Rule};
use crate::{Workspace, WorkspaceEvent};
use gpui_kit::{
    AppContext, Entity, TestAppContext, component::Root, px, size, test::TestWindowExt,
};
use qianlier::{
    Backend,
    commands::settings::patch_settings,
    settings::{DaoSettings, RewriteAction},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

#[track_caller]
fn drain(
    runtime: &tokio::runtime::Runtime,
    cx: &TestAppContext,
    workspace: &Entity<Workspace>,
    done: impl Fn(&Workspace) -> bool,
) {
    let start = Instant::now();
    loop {
        runtime.block_on(tokio::task::yield_now());
        cx.run_until_parked();
        if cx.read(|cx| done(workspace.read(cx))) {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "workspace failed to settle"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[gpui_kit::test]
fn kit_scripts_are_readonly_and_restart_hint_tracks_events(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let backend = runtime.block_on(async { Arc::new(Backend::for_ui_tests()) });
    cx.update(gpui_kit::init);
    let mut view = None;
    let handle = cx.open_window(size(px(880.), px(540.)), |w, cx| {
        let workspace = crate::mount(
            backend.clone(),
            runtime.handle().clone(),
            DaoSettings::default(),
            w,
            cx,
        );
        view = Some(workspace.clone());
        Root::new(workspace, w, cx)
    });
    let workspace = view.unwrap();
    cx.update_window(handle.into(), |_, w, cx| {
        w.render_frame(cx);
        w.click("Scripts", cx);
        w.click("legacy-scripts", cx);
        for (id, sample) in [
            ("graphql", "redacted"),
            ("pricing", "ctx.mock"),
            ("auth", "secrets.token"),
        ] {
            w.click(id, cx);
            let code = workspace
                .read(cx)
                .pages
                .rules
                .scripts
                .code
                .as_ref()
                .unwrap()
                .clone();
            let field = ("input", code.entity_id());
            let original = code.read(cx).value();
            assert!(original.contains(sample));
            w.click(field, cx);
            w.input("modify", cx);
            assert_eq!(code.read(cx).value(), original);
            assert!(w.try_find("save-rule").is_none());
            // Only the global title-bar proxy control remains; the editor adds no run button.
            assert_eq!(w.find_all("run").len(), 1);
            assert!(w.find("run").visible());
        }
        w.click("Rewrite", cx);
        w.click("locale", cx);
    })
    .unwrap();
    for (event, visible) in [
        (
            WorkspaceEvent::SettingsSaved {
                restart_required: true,
            },
            true,
        ),
        (
            WorkspaceEvent::SettingsSaved {
                restart_required: false,
            },
            false,
        ),
        (
            WorkspaceEvent::SettingsSaved {
                restart_required: true,
            },
            true,
        ),
        (WorkspaceEvent::ServiceChanged("Idle".into()), false),
    ] {
        cx.update(|cx| workspace.update(cx, |_, cx| cx.emit(event)));
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.try_find("rules-restart").is_some(), visible);
            if visible {
                assert_eq!(
                    w.find("rules-restart").label(),
                    Some("Restart the proxy to apply saved changes.")
                );
            }
        })
        .unwrap();
    }
    assert!(!backend.revision.has_changed().unwrap());
}

// The production command writes to the user's settings directory. Spawn a
// fresh process so even parallel tests cannot observe a changed HOME or the
// config_dir OnceLock. Never mutate the test runner's environment.
#[gpui_kit::test]
fn kit_edits_rules_against_isolated_settings(cx: &mut TestAppContext) {
    const CHILD: &str = "QIANLIER_RULES_TEST_HOME";
    let Some(home) = std::env::var_os(CHILD) else {
        let dir = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "routes::rules::tests::kit_edits_rules_against_isolated_settings",
                "--nocapture",
            ])
            .env(CHILD, dir.path())
            .env("HOME", dir.path())
            .env("XDG_CONFIG_HOME", dir.path())
            .env("APPDATA", dir.path())
            .status()
            .unwrap();
        assert!(status.success());
        assert!(dir.path().join("completed").exists());
        return;
    };
    let home = std::path::PathBuf::from(home);
    assert!(DaoSettings::config_dir().starts_with(&home));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let backend = runtime.block_on(async { Arc::new(Backend::for_ui_tests()) });
    cx.update(gpui_kit::init);
    let mut view = None;
    let handle = cx.open_window(size(px(880.), px(650.)), |w, cx| {
        let workspace = crate::mount(
            backend.clone(),
            runtime.handle().clone(),
            DaoSettings::default(),
            w,
            cx,
        );
        view = Some(workspace.clone());
        Root::new(workspace, w, cx)
    });
    let workspace = view.unwrap();
    cx.update_window(handle.into(), |_, w, cx| {
        w.render_frame(cx);
        w.click("Breakpoints", cx);
        w.click("bp-global", cx);
    })
    .unwrap();
    drain(&runtime, cx, &workspace, |s| s.settings.breakpoints_enabled);
    cx.update_window(handle.into(), |_, w, cx| {
        w.render_frame(cx);
        w.click("new-Breakpoint", cx);
        w.click("rule-name", cx);
        w.input("断点", cx);
        w.click("rule-method", cx);
        w.input("post", cx);
        w.click("phase-Both", cx);
        w.click("save-rule", cx);
    })
    .unwrap();
    drain(&runtime, cx, &workspace, |s| {
        s.pages.rules.breakpoints.error.is_some()
    });
    assert!(DaoSettings::load_from_file().breakpoint_rules.is_empty());
    cx.update_window(handle.into(), |_, w, cx| {
        w.render_frame(cx);
        w.click("Scripts", cx);
        w.click("Breakpoints", cx);
        assert_eq!(w.find("rule-name").value(), Some("断点"));
        w.click("rule-pattern", cx);
        w.input("/api", cx);
        w.click("save-rule", cx);
    })
    .unwrap();
    runtime
        .block_on(patch_settings(&backend.state, |settings| {
            settings.max_clients = 73;
            Ok(())
        }))
        .unwrap();
    drain(&runtime, cx, &workspace, |s| {
        s.pages.rules.breakpoints.editor.is_none() && s.settings.breakpoint_rules.len() == 1
    });
    let persisted = DaoSettings::load_from_file();
    assert_eq!(persisted.max_clients, 73);
    let rule = &persisted.breakpoint_rules[0];
    assert_eq!(rule.method.as_deref(), Some("POST"));
    assert_eq!(rule.phase, BreakpointPhase::Both);
    let id = &rule.id;
    let edit = || format!("edit-Breakpoint-{id}");
    cx.update_window(handle.into(), |_, w, cx| {
        w.render_frame(cx);
        w.click(edit(), cx);
        w.click("phase-Response", cx);
        w.click("save-rule", cx);
    })
    .unwrap();
    drain(&runtime, cx, &workspace, |s| {
        s.pages.rules.breakpoints.editor.is_none()
            && s.settings.breakpoint_rules[0].phase == BreakpointPhase::Response
    });
    assert_eq!(&DaoSettings::load_from_file().breakpoint_rules[0].id, id);
    cx.update_window(handle.into(), |_, w, cx| {
        w.render_frame(cx);
        w.click(format!("toggle-Breakpoint-{id}"), cx);
    })
    .unwrap();
    drain(&runtime, cx, &workspace, |s| {
        !s.settings.breakpoint_rules[0].enabled
    });
    cx.update_window(handle.into(), |_, w, cx| {
        w.render_frame(cx);
        w.click(edit(), cx);
        w.click("delete-rule", cx);
        w.click("confirm-delete", cx);
    })
    .unwrap();
    drain(&runtime, cx, &workspace, |s| {
        s.pages.rules.breakpoints.editor.is_none() && s.settings.breakpoint_rules.is_empty()
    });
    cx.update_window(handle.into(), |_, w, cx| {
        w.render_frame(cx);
        w.click("Rewrite", cx);
        w.click("new-Rewrite", cx);
        w.click("rule-name", cx);
        w.input("Status", cx);
        w.click("rule-pattern", cx);
        w.input("/ok", cx);
        w.click("add-SetStatus", cx);
        w.click("action-value", cx);
        w.input("203", cx);
        w.click("save-rule", cx);
    })
    .unwrap();
    drain(&runtime, cx, &workspace, |s| {
        s.pages.rules.policies.editor.is_none() && s.settings.rewrite_rules.len() == 1
    });
    assert_eq!(
        DaoSettings::load_from_file().rewrite_rules[0].actions,
        [RewriteAction::SetStatus { code: 203 }]
    );
    // Force the atomic temporary-file write to fail without relying on permissions.
    let obstruction = DaoSettings::config_dir().join("dao_settings.json.tmp");
    std::fs::create_dir(&obstruction).unwrap();
    cx.update_window(handle.into(), |_, w, cx| {
        w.render_frame(cx);
        w.click("filter-Rules(Dns)", cx);
        assert!(w.try_find("new-Rewrite").is_none());
        w.click("new-Dns", cx);
        w.click("rule-name", cx);
        w.input("DNS", cx);
        w.click("rule-pattern", cx);
        w.input("local.test", cx);
        w.click("rule-target", cx);
        w.input("127.0.0.1", cx);
        w.click("save-rule", cx);
    })
    .unwrap();
    drain(&runtime, cx, &workspace, |s| {
        s.pages.rules.policies.error.is_some()
    });
    assert!(DaoSettings::load_from_file().dns_spoof_rules.is_empty());
    std::fs::remove_dir(obstruction).unwrap();
    cx.update_window(handle.into(), |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("rule-target").value(), Some("127.0.0.1"));
        w.click("save-rule", cx);
    })
    .unwrap();
    drain(&runtime, cx, &workspace, |s| {
        s.pages.rules.policies.editor.is_none() && s.settings.dns_spoof_rules.len() == 1
    });
    assert!(!cx.read(|cx| workspace.read(cx).restart_required));
    cx.update_window(handle.into(), |_, w, cx| {
        w.render_frame(cx);
        w.click("filter-Network", cx);
        w.click("3G", cx);
        w.click("throttle", cx);
        w.click("no-cache", cx);
    })
    .unwrap();
    drain(&runtime, cx, &workspace, |s| {
        s.settings.throttle_profile == "3G"
            && s.settings.throttle_enabled
            && s.settings.no_cache_enabled
    });
    let final_settings = DaoSettings::load_from_file();
    assert!(final_settings.throttle_enabled && final_settings.no_cache_enabled);
    assert_eq!(final_settings.max_clients, 73);
    assert_eq!(final_settings.dns_spoof_rules[0].target_ip, "127.0.0.1");
    std::fs::write(home.join("completed"), "ok").unwrap();
}

#[test]
fn same_row_conflicts_do_not_erase_other_changes() {
    let mut cfg = DaoSettings::default();
    let Rule::Dns(mut dns) = Rule::new(Kind::Dns).unwrap() else {
        unreachable!()
    };
    dns.name = "sample".into();
    dns.host_pattern = "local.test".into();
    dns.target_ip = "127.0.0.1".into();
    let add = Change {
        before: None,
        after: Some(Rule::Dns(dns.clone())),
    };
    add.apply(&mut cfg, Locale::En).unwrap();
    assert!(add.apply(&mut cfg, Locale::En).is_err());
    let delete = Change {
        before: add.after.clone(),
        after: None,
    };
    dns.target_ip = "invalid".into();
    let mut update = Change {
        before: add.after.clone(),
        after: Some(Rule::Dns(dns.clone())),
    };
    assert!(update.apply(&mut cfg, Locale::En).is_err());
    assert!(add.committed(&cfg));
    dns.target_ip = "127.0.0.2".into();
    update.after = Some(Rule::Dns(dns));
    update.apply(&mut cfg, Locale::En).unwrap();
    assert!(delete.apply(&mut cfg, Locale::En).is_err());
    assert!(update.committed(&cfg));
}

#[gpui_kit::test]
fn kit_existing_policy_fields_round_trip_in_order(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let backend = runtime.block_on(async { Arc::new(Backend::for_ui_tests()) });
    let temp = tempfile::NamedTempFile::new().unwrap();
    let settings:DaoSettings=serde_json::from_value(serde_json::json!({
        "rewrite_rules":[{"id":"sample","name":"sample","url_pattern":"/api","method":"GET","enabled":true,"actions":[
            {"type":"set_header","name":"X-Test","value":"✓"},
            {"type":"remove_header","name":"X-Old"},
            {"type":"set_url","url":"http://127.0.0.1/test"},
            {"type":"set_body","body":"first\n第二行"},
            {"type":"set_status","code":202},
            {"type":"set_query","key":"color","value":"blue"},
            {"type":"remove_query","key":"old"}
        ]}],
        "map_rules":[
            {"id":"file","name":"File","type":"local","target":temp.path(),"url_pattern":"/mock","enabled":false},
            {"id":"redirect","name":"Redirect","type":"remote","target":"http://127.0.0.1/","url_pattern":"/redirect","enabled":true}
        ]
    })).unwrap();
    cx.update(gpui_kit::init);
    let mut view = None;
    let handle = cx.open_window(size(px(1220.), px(790.)), |w, cx| {
        let workspace = crate::mount(backend, runtime.handle().clone(), settings, w, cx);
        view = Some(workspace.clone());
        Root::new(workspace, w, cx)
    });
    let workspace = view.unwrap();
    cx.update_window(handle.into(), |_, w, cx| {
        w.render_frame(cx);
        w.click("Rewrite", cx);
        w.click("rule-search", cx);
        w.input("file", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("edit-Local-file").visible());
        assert!(w.try_find("edit-Rewrite-sample").is_none());
        w.click("rule-search", cx);
        for _ in 0..4 {
            w.press("backspace", cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, w, cx| {
        w.render_frame(cx);
        for id in [
            "edit-Local-file",
            "edit-Remote-redirect",
            "edit-Rewrite-sample",
        ] {
            w.click(id, cx);
            let state = &workspace.read(cx).pages.rules.policies;
            let edit = state
                .editor
                .as_ref()
                .unwrap()
                .change(false, Locale::En, cx)
                .unwrap();
            assert_eq!(edit.before, edit.after);
            edit.after.unwrap().validate(Locale::En).unwrap();
            w.click("cancel-rule", cx);
        }
    })
    .unwrap();
}

#[test]
fn invalid_inputs_are_rejected_and_broken_rules_can_be_disabled() {
    use RewriteAction::*;
    let Rule::Rewrite(mut rule) = Rule::new(Kind::Rewrite).unwrap() else {
        unreachable!()
    };
    rule.name = "rewrite".into();
    rule.url_pattern = "/api".into();
    for invalid in [
        SetHeader {
            name: "Bad Name".into(),
            value: "ok".into(),
        },
        SetHeader {
            name: "Name".into(),
            value: "\r\nX-New: yes".into(),
        },
        RemoveHeader { name: "".into() },
        SetUrl {
            url: "file:///tmp/not-http".into(),
        },
        SetStatus { code: 600 },
        SetQuery {
            key: "q".into(),
            value: "a&b".into(),
        },
        RemoveQuery { key: "".into() },
    ] {
        rule.actions = vec![invalid];
        assert!(Rule::Rewrite(rule.clone()).validate(Locale::En).is_err());
    }
    rule.actions.clear();
    let mut cfg = DaoSettings {
        rewrite_rules: vec![rule.clone()],
        ..Default::default()
    };
    let before = Rule::Rewrite(rule.clone());
    rule.enabled = false;
    let after = Rule::Rewrite(rule);
    let disable = Change {
        before: Some(before.clone()),
        after: Some(after.clone()),
    };
    disable.apply(&mut cfg, Locale::En).unwrap();
    let enable = Change {
        before: Some(after),
        after: Some(before),
    };
    assert!(enable.apply(&mut cfg, Locale::En).is_err());
    assert!(!cfg.rewrite_rules[0].enabled);
}
