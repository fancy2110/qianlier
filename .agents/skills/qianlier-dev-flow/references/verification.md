# Verification Matrix

| Change | Required minimum |
|---|---|
| Svelte/component/store | `pnpm check`, `pnpm build:web` |
| Layout/style | frontend checks, `pnpm check:layout`, desktop+narrow screenshots |
| Tauri command/DTO | `cargo check --workspace --all-targets`, frontend checks, IPC doc review |
| Service/model lifecycle | focused Rust tests, `cargo test --workspace` |
| Proxy engine | `cargo test -p proxy`, proxy integration tests |
| CONNECT/body forwarding | proxy integration tests and `scripts/verify_proxy.sh` with a running app |
| Workspace/dependency cleanup | `cargo metadata --no-deps`, workspace check and tests |
| Skill/config | run `quick_validate.py` for every changed Skill and search for stale stack names |

Use direct project binaries only as a diagnostic fallback when package-manager installation checks are blocked. Record that distinction.
