# Tauri Backend Rules

Apply these rules to `src-tauri/`.

- Register every `#[tauri::command]` in `src/lib.rs`; return `Result<T, String>` at the IPC edge.
- Keep commands as argument validation/adaptation. Service lifecycle belongs in `service/`; session data belongs in `model/`; settings persistence belongs in `settings.rs`.
- Hold async mutex guards for the shortest practical scope and never across external network I/O when the data can be cloned first.
- Service state transitions must publish `Starting`, `Running`, `Stopping`, `Idle`, or `Failed` consistently.
- A mode change must update both runtime `Service` state and persisted `DaoSettings`, or reject the change explicitly.
- Handle channel sends and Tauri event emission. Log acceptable no-listener cases; propagate operational failures.
- Cap retained traffic and body data. Preserve the privacy behavior documented in `docs/persistence-policy.md`.
- Update `src/lib/types/` and `docs/ipc-protocol.md` whenever a command, event, enum, or DTO changes.
- Run `cargo check --workspace --all-targets` and focused tests; use `cargo test --workspace` for lifecycle or shared-state changes.
