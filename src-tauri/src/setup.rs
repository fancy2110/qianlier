use tauri::{App, Manager};
use tracing::info;

use crate::state::AppState;
use crate::settings::DaoSettings;

pub fn init_app(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    info!("Initializing Qianlier Tauri app...");

    // 1. 加载/初始化配置
    let dao_settings = DaoSettings::load_from_file();
    info!("Loaded DaoSettings: {:?}", dao_settings.network_mode);

    // 2. 初始化日志 (TODO: 配置日志路径)

    // 3. 初始化 TrafficStore
    let traffic_store =
        crate::model::traffic::TrafficStore::new_with_persistence(dao_settings.full_persistence);

    // 4. 初始化 Service
    let network_mode = crate::service::network_mode_from_settings(&dao_settings.network_mode);
    let service = crate::service::Service::new(network_mode);

    // 5. 创建 AppState
    let app_state = AppState::new(traffic_store, service, dao_settings);

    // 6. 注册全局状态
    app.manage(app_state);

    info!("Qianlier Tauri app initialized successfully");
    Ok(())
}
