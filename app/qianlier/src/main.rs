use std::{sync::OnceLock, time::Instant};

use Qianlier::APP_NAME;
use crashes::InitCrashHandler;
use gpui::*;
use gpui_component_assets::Assets;
use release_channel::{AppCommitSha, AppVersion};
use settings::SettingsStore;
use tracing::{debug, info};
use util::ResultExt;

pub static STARTUP_TIME: OnceLock<Instant> = OnceLock::new();


/// 程序入口, 负责初始化整个APP
fn main() {
    let version = option_env!("ZED_BUILD_ID");
    let app_commit_sha =
        option_env!("ZED_COMMIT_SHA").map(|commit_sha| AppCommitSha::new(commit_sha.to_string()));
    let app_version = AppVersion::load(env!("CARGO_PKG_VERSION"), version, app_commit_sha.clone());
    println!(
        "app_version: {:?}, version: {:?}, commit:{:?}",
        app_version, version, app_commit_sha
    );

    let app = Application::new()
        // .with_http_client(http_client)
        .with_assets(Assets);

    //启动crash的监控流程
    app.background_executor()
        .spawn(crashes::init(InitCrashHandler {
            session_id: "session_id".to_string(),
            zed_version: "0.0.0".to_string(),
            binary: "zed".to_string(),
            release_channel: release_channel::RELEASE_CHANNEL_NAME.clone(),
            commit_sha: "".to_string(),
        }))
        .detach();

    app.on_open_urls({
        // let open_listener = open_listener.clone();
        move |_| {
            // open_listener.open(RawOpenRequest {
            // urls,
            // diff_paths: Vec::new(),
            // ..Default::default()
            // })
        }
    });
    app.on_reopen(move |_| {
        debug!("on app reopen");
        // if let Some(app_state) = AppState::try_global(cx).and_then(|app_state| app_state.upgrade())
        // {
        //     cx.spawn({
        //         let app_state = app_state;
        //         async move |cx| {
        //             if let Err(e) = restore_or_create_workspace(app_state, cx).await {
        //                 fail_to_open_window_async(e, cx)
        //             }
        //         }
        //     })
        //     .detach();
        // }
    });

    // app.with_quit_mode(QuitMode::Explicit);
    app.run(move |cx| {
        release_channel::init(app_version, cx);

        Qianlier::init(cx);

        let (mut tx, rx) = watch::channel(None);
        cx.observe_global::<SettingsStore>(move |_| {
            // let settings = &ProjectSettings::get_global(cx).node;
            info!("on settings store changed");

            tx.send(Some("hello")).log_err();
        })
        .detach();

        SettingsStore::update_global(cx, |_, _| {
            info!("on settings store updated");
        });

        let settings = SettingsStore::global(cx);

        Qianlier::create_new_window_with_size(APP_NAME, None, cx);
    });
}
