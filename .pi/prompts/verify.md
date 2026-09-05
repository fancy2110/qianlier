Run the offline verification ladder for this repository and fix any failure
caused by our own changes:

1. `cargo fmt --all -- --check` — if it complains, only reformat files our
   change touched (check `git status`; leave other work-in-progress alone).
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo test --workspace`
4. `pnpm check`, `pnpm test` (vitest), `node scripts/verify-ui-layout.mjs`
5. `./scripts/verify_fixtures.sh` and `cargo run -q -p trafficgen -- verify`

Report each step PASS/FAIL. For FAILs, show the first error, fix it, and
re-run from the failed step. Do not touch unrelated worktree files.
Scope: {{scope}}
