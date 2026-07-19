# Startup Performance

Qianlier logs startup timing with the `startup.` prefix so slow launch reports
can be diagnosed from the terminal or browser console.

## Backend Logs

Backend startup logs use `startup.backend.*` and include `step_ms` plus
`total_ms` where applicable.

Important stages:

- `startup.backend.settings_loaded`: settings file read and parsed.
- `startup.backend.traffic_store_ready`: in-memory traffic store initialized and
  optional persisted records loaded.
- `startup.backend.system_proxy_manager_ready`: system proxy manager created.
- `startup.backend.system_proxy_recovery_spawned`: slow recovery work has been
  moved off the first-window path.
- `startup.backend.system_proxy_recovery_complete`: background macOS system
  proxy recovery finished.
- `startup.backend.init_app_complete`: Tauri setup returned.
- `startup.backend.get_traffic_records.*`: list-summary command lock,
  projection, and total duration.
- `startup.backend.get_traffic_detail.*`: selected detail fetch duration.

## Frontend Logs

Frontend startup logs use `startup.ui.*` and include `elapsed_ms` plus
`total_ms`.

Important stages:

- `startup.ui.app_module_evaluated`: Svelte app module evaluated.
- `startup.ui.app_on_mount_start`: root component mounted.
- `startup.ui.traffic_event_listener_ready`: traffic event listener registered.
- `startup.ui.traffic_load_records_invoke_complete`: backend list summaries
  returned to the webview.
- `startup.ui.traffic_load_records_map_complete`: backend payload mapped to UI
  records.
- `startup.ui.traffic_load_records_derive_complete`: filter and tree data built.
- `startup.ui.traffic_load_records_state_set`: list state committed.
- `startup.ui.traffic_load_records_complete`: session list load completed.

## Reading A Slow Launch

Search logs for `startup.` and compare the largest `step_ms` or `elapsed_ms`.
If backend `get_traffic_records.complete` is fast but frontend
`traffic_load_records_derive_complete` is slow, the bottleneck is list rendering
or tree derivation. If `system_proxy_recovery_complete` is slow but
`init_app_complete` is fast, recovery is no longer blocking the first window.
