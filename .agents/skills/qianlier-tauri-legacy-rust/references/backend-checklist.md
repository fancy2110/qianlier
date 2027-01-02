# Legacy src-tauri Backend Checklist

- Command is registered and its frontend invocation name matches.
- Arguments and serde naming match TypeScript exactly.
- Mutex guards are scoped and lock ordering is consistent.
- Service publishes terminal success/failure state after `Starting` or `Stopping`.
- Channel/event send failures are handled or logged.
- Settings changes either hot-apply or return an explicit restart requirement.
- Persistence behavior follows the applicable [persistence policy](../../../../docs/persistence-policy.md).
- Capability files include no unused broad permission.

Run the following only in a complete historical workspace containing the Tauri package. In the current workspace `-p qianlier` selects the shared backend and cannot establish legacy host coverage.

```bash
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --lib -p qianlier
cargo fmt --all -- --check
```
