# Verification Matrix

| Change | Required minimum |
|---|---|
| Native GPUI views, keyboard or menus | `cargo build --locked -p qianlier-desktop`, focused Kit interactions and desktop + narrow window evidence |
| Native command or Workspace event | `cargo check --locked --workspace --all-targets`, focused caller coverage and [native contract](../../../../docs/ipc-protocol.md#native-desktop) review |
| Service/model lifecycle | focused `cargo test --locked -p qianlier` cases, workspace tests for shared changes |
| Retained Svelte preview | `pnpm check`, `pnpm build:web`, plus `pnpm check:layout` and screenshots for layout changes |
| Legacy host under `src-tauri/` only | Check the [legacy host checklist](../../qianlier-tauri-legacy-rust/references/backend-checklist.md). The root Cargo workspace excludes this host. |
| Proxy engine | `cargo test -p proxy`, proxy integration tests |
| CONNECT/body forwarding | proxy integration tests and `scripts/verify_proxy.sh` with a running app |
| Workspace/dependency cleanup | `cargo metadata --no-deps`, workspace check and tests |
| Skill/config | Run the skill creator's `quick_validate.py` for each changed skill. Check paths, links, invocation names and default routing. |

Use direct project binaries only as a diagnostic fallback when package-manager installation checks are blocked. Record that distinction.
