Review the current uncommitted diff (`git diff` + untracked files) for Qianlier.

Check, in order:
1. Rust: no new `unwrap()`/`expect()`/`panic!` on production paths (test code exempt); lock acquisitions must recover from poison via the `sync` helpers in tunnel-gateway or equivalent.
2. IPC contract: any new/changed Tauri command, event, or DTO has its TypeScript mirror updated in `src/lib/types/` and the owning section of `docs/ipc-protocol.md`.
3. Persistence: nothing is written relative to the process cwd; paths go through `crate::settings::config_dir()`.
4. Deterministic traffic: no hand-written mock records — new scenarios belong in `crates/proxy/src/fixtures.rs` with `./scripts/verify_fixtures.sh --write`.
5. Docs: architecture / IPC / persistence / settings docs updated in the same change.
6. Legacy boundary: no edits under `app/`; no imports from dead plans.

Report findings as a numbered list with file:line and a concrete fix for each.
If a category is clean, say so in one line.
Scope hint: {{focus}}
