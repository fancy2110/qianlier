use gpui::{App, KeyBinding};
use task_graph::define_boot_task;

use crate::{app_menus, log::init_logger, service::Service, themes, APP_NAME};

pub const TASK_GPUI_COMPONENT: &str = "qianlier::gpui_component";
pub const TASK_LOGGER: &str = "qianlier::logger";
pub const TASK_THEMES: &str = "qianlier::themes";
pub const TASK_SETTINGS: &str = "qianlier::settings";
pub const TASK_APP_STATE: &str = "qianlier::app_state";
pub const TASK_SERVICE: &str = "qianlier::service";
pub const TASK_APP_MENUS: &str = "qianlier::app_menus";
pub const TASK_APP_SETTINGS: &str = "qianlier::app_settings";
pub const TASK_HTTP_CLIENT: &str = "qianlier::http_client";
pub const TASK_KEY_BINDINGS: &str = "qianlier::key_bindings";
pub const TASK_DAO_SETTINGS: &str = "qianlier::dao_settings";
pub const TASK_PROXY_SERVICE: &str = "qianlier::proxy_service";
pub const TASK_SESSION_STORE: &str = "qianlier::session_store";
pub const TASK_MOCK_DATA: &str = "qianlier::mock_data";
pub const TASK_ACTIONS: &str = "qianlier::actions";

define_boot_task! {
    id: TASK_GPUI_COMPONENT,
    run: |cx: &mut App| {
        gpui_component::init(cx);
        None
    },
}

define_boot_task! {
    id: TASK_LOGGER,
    run: |_cx: &mut App| {
        init_logger(Some(""));
        None
    },
}

define_boot_task! {
    id: TASK_THEMES,
    dependencies: [TASK_GPUI_COMPONENT],
    run: |cx: &mut App| {
        themes::init(cx);
        None
    },
}

define_boot_task! {
    id: TASK_SETTINGS,
    dependencies: [TASK_GPUI_COMPONENT],
    run: |cx: &mut App| {
        settings::init(cx);
        None
    },
}

define_boot_task! {
    id: TASK_APP_STATE,
    dependencies: [TASK_SETTINGS],
    run: |cx: &mut App| {
        crate::AppState::init(cx);
        None
    },
}

define_boot_task! {
    id: TASK_SERVICE,
    dependencies: [TASK_APP_STATE],
    run: |cx: &mut App| {
        Service::init(cx);
        None
    },
}

define_boot_task! {
    id: TASK_APP_MENUS,
    dependencies: [TASK_THEMES],
    run: |cx: &mut App| {
        app_menus::init(APP_NAME, cx);
        None
    },
}

define_boot_task! {
    id: TASK_APP_SETTINGS,
    dependencies: [TASK_SETTINGS],
    run: |cx: &mut App| {
        settings::AppSettings::init(cx);
        None
    },
}

define_boot_task! {
    id: TASK_DAO_SETTINGS,
    dependencies: [TASK_SETTINGS],
    run: |cx: &mut App| {
        settings::DaoSettings::init(cx);
        None
    },
}

define_boot_task! {
    id: TASK_PROXY_SERVICE,
    dependencies: [TASK_DAO_SETTINGS],
    run: |cx: &mut App| {
        crate::service::proxy::ProxyService::init(cx);
        None
    },
}

define_boot_task! {
    id: TASK_SESSION_STORE,
    dependencies: [TASK_SETTINGS],
    run: |cx: &mut App| {
        crate::model::session_store::SessionStore::init(cx);
        None
    },
}

define_boot_task! {
    id: TASK_MOCK_DATA,
    dependencies: [TASK_SESSION_STORE],
    run: |cx: &mut App| {
        let store = crate::model::session_store::SessionStore::global_mut(cx);
        store.load_mock_data();
        None
    },
}

define_boot_task! {
    id: TASK_HTTP_CLIENT,
    run: |cx: &mut App| {
        match reqwest_client::ReqwestClient::user_agent(APP_NAME.into()) {
            Ok(client) => {
                cx.set_http_client(std::sync::Arc::new(client));
            }
            Err(err) => {
                tracing::error!("Failed to create HTTP client: {}", err);
            }
        }
        None
    },
}

define_boot_task! {
    id: TASK_KEY_BINDINGS,
    dependencies: [TASK_GPUI_COMPONENT],
    run: |cx: &mut App| {
        use actions::*;

        cx.bind_keys([
            KeyBinding::new("/", ToggleSearch, None),
            #[cfg(target_os = "macos")]
            KeyBinding::new("cmd-o", Open, None),
            #[cfg(not(target_os = "macos"))]
            KeyBinding::new("ctrl-o", Open, None),
            #[cfg(target_os = "macos")]
            KeyBinding::new("cmd-q", Quit, None),
            #[cfg(not(target_os = "macos"))]
            KeyBinding::new("alt-f4", Quit, None),
        ]);
        None
    },
}

define_boot_task! {
    id: TASK_ACTIONS,
    dependencies: [TASK_GPUI_COMPONENT],
    run: |cx: &mut App| {
        use actions::*;

        cx.on_action(|_: &Quit, cx: &mut App| {
            cx.quit();
        });

        cx.on_action(|_: &OpenSettings, cx: &mut App| {
            crate::open_settings_editor(cx);
        });
        None
    },
}
