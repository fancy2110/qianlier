use std::{sync::OnceLock, time::Instant};

use crashes::InitCrashHandler;
use gpui::*;
use gpui_component_assets::Assets;
use qianlier::APP_NAME;
use settings::SettingsStore;
use tracing::info;
use util::ResultExt;

pub static STARTUP_TIME: OnceLock<Instant> = OnceLock::new();

/// 程序入口, 负责初始化整个APP
fn main() {
    let app = Application::new().with_assets(Assets);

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

    // app.with_quit_mode(QuitMode::Explicit);
    app.run(move |cx| {
        qianlier::init(cx);

        let (mut tx, rx) = watch::channel(None);
        cx.observe_global::<SettingsStore>(move |cx| {
            // let settings = &ProjectSettings::get_global(cx).node;

            tx.send(Some("hello")).log_err();
        })
        .detach();

        cx.observe_global::<SettingsStore>({
            info!("on settings store changed");
            // let http = app_state.client.http_client();
            // let client = app_state.client.clone();
            move |cx| {
                //     let new_host = &client::ClientSettings::get_global(cx).server_url;
                //     if &http.base_url() != new_host {
                //         http.set_base_url(new_host);
                //         if client.status().borrow().is_connected() {
                //             client.reconnect(&cx.to_async());
                //         }
                //     }
            }
        })
        .detach();

        qianlier::create_new_window_with_size(APP_NAME, None, cx);
    });
}
