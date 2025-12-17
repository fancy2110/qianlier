use gpui::*;
use gpui_component_assets::Assets;
use qianlier::log;

/// 程序入口, 负责初始化整个APP
fn main() {
    let app = Application::new().with_assets(Assets);

    app.run(move |cx| {
        qianlier::init(cx);
        qianlier::create_new_window_with_size("Qianlier", None, cx);
    });
}
