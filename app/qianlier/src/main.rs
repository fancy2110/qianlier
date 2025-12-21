use std::{sync::OnceLock, time::Instant};

use crashes::InitCrashHandler;
use gpui::*;
use gpui_component_assets::Assets;
use qianlier::log;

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

    app.run(move |cx| {
        qianlier::init(cx);
        qianlier::create_new_window_with_size("Qianlier", None, cx);
    });
}
