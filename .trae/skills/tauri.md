# Tauri 2 Skill (Rust Backend)

## Command Pattern

```rust
use tauri::State;
use crate::state::AppState;

#[tauri::command]
pub async fn my_command(state: State<'_, AppState>, arg: String) -> Result<MyType, String> {
    let mut service = state.service.lock().await;
    service.do_something(&arg).map_err(|e| e.to_string())
}
```

### Registration (lib.rs)
```rust
.invoke_handler(tauri::generate_handler![
    commands::module::my_command,
])
```

## State Management

- `AppState` holds all shared data: `Arc<Mutex<Service>>`, `Arc<Mutex<DaoSettings>>`, `Arc<Mutex<TrafficStore>>`, `broadcast::Sender<TrafficRecord>`
- Commands access state via `State<'_, AppState>` parameter injection
- Mutex locking: always use `.lock().await` (async) not `.lock().unwrap()` (blocking)

## Window API

```rust
use tauri::Manager;

// Get window handle
if let Some(window) = app.get_webview_window("main") {
    window.set_title("Title")?;
    window.show()?;
    window.close()?;
}
```

Window label is defined in `tauri.conf.json` `app.windows[].label` (default: "main").

## Event System

### Rust → Frontend (emit)
```rust
// From AppHandle
app_handle.emit("event-name", payload)?;

// From Window
window.emit("event-name", payload)?;
```

### Frontend → Rust (listen)
```ts
import { listen } from '@tauri-apps/api/event';
const unlisten = await listen<PayloadType>('event-name', (event) => {
    // event.payload is PayloadType
});
// Cleanup: unlisten()
```

## Setup Hook

```rust
tauri::Builder::default()
    .setup(|app| {
        setup::init_app(app)?;
        // Additional init: set title, etc.
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.set_title("My App");
        }
        Ok(())
    })
```

## Configuration (tauri.conf.json)

Key fields:
- `app.windows[].title`: native window title
- `app.windows[].titleBarStyle`: "Overlay" for macOS native titlebar overlay
- `app.windows[].hiddenTitle`: hide/show title text
- `app.windows[].trafficLightPosition`: { x, y } for macOS traffic lights
- `build.devUrl`: Vite dev server URL (http://localhost:1420)
- `build.beforeDevCommand`: "pnpm dev"
- `app.security.csp`: set to `null` for development
