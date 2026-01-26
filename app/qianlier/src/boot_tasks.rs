use gpui::{App, AppContext as _, KeyBinding};
use task_graph::define_boot_task;

use crate::{APP_NAME, app_menus, log::init_logger, service::Service, themes};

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
pub const TASK_ACTIONS: &str = "qianlier::actions";
pub const TASK_PANELS: &str = "qianlier::panels";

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
    id: TASK_HTTP_CLIENT,
    run: |cx: &mut App| {
        let http_client = std::sync::Arc::new(
            reqwest_client::ReqwestClient::user_agent(APP_NAME.into())
                .expect("failed to create http client"),
        );
        cx.set_http_client(http_client);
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

// define_boot_task! {
//     id: TASK_PANELS,
//     dependencies: [TASK_GPUI_COMPONENT, TASK_APP_STATE],
//     run: |cx: &mut App| {
//         gpui_component::dock::register_panel(cx, APP_NAME, |_, _, _, window, cx| {
//             let view = cx.new(|cx| {
//                 let container = Container::new(APP_NAME, window, cx);

//                 cx.on_focus_in(
//                     &container.focus_handle,
//                     window,
//                     |this: &mut Container, _, _| {
//                         println!("StoryContainer focus in: {}", this.name);
//                     },
//                 )
//                 .detach();

//                 container
//             });
//             Box::new(view)
//         });
//         None
//     },
// }
