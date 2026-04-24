use std::{sync::OnceLock, time::Instant};

use Qianlier::{APP_NAME, create_new_window_with_size};
use crashes::InitCrashHandler;
use gpui::*;
use gpui_component_assets::Assets;
use release_channel::{AppCommitSha, AppVersion};
use tracing::debug;

pub static STARTUP_TIME: OnceLock<Instant> = OnceLock::new();

/// 程序入口, 负责初始化整个APP
fn main() {
    let version = option_env!("ZED_BUILD_ID");
    let app_commit_sha =
        option_env!("ZED_COMMIT_SHA").map(|commit_sha| AppCommitSha::new(commit_sha.to_string()));
    let app_version = AppVersion::load(env!("CARGO_PKG_VERSION"), version, app_commit_sha.clone());
    eprintln!(
        "app_version: {:?}, version: {:?}, commit:{:?}",
        app_version, version, app_commit_sha
    );

    let app = Application::new().with_assets(Assets);

    let commit_sha_string = app_commit_sha
        .as_ref()
        .map(|sha| sha.full())
        .unwrap_or_default();

    app.background_executor()
        .spawn(crashes::init(InitCrashHandler {
            session_id: format!("{}-{}", APP_NAME, app_version),
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            binary: APP_NAME.to_string(),
            release_channel: release_channel::RELEASE_CHANNEL_NAME.clone(),
            commit_sha: commit_sha_string,
        }))
        .detach();

    app.on_open_urls(|_| {});
    app.on_reopen(move |_| {
        debug!("on app reopen");
    });

    app.run(move |cx| {
        release_channel::init(app_version, cx);

        Qianlier::init(cx);

        create_new_window_with_size(APP_NAME, None, cx);
    });
}
