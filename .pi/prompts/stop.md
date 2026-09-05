Session stop ritual.

1. Run `git status --short` and list every change made this session.
2. For each logical change, verify it: run the owning check from the AGENTS.md
   task routing table, then the relevant gates (`./scripts/verify_ts_bindings.sh`,
   `./scripts/verify_fixtures.sh`, `pnpm test`). Report PASS/FAIL honestly;
   if a gate could not run, say why.
3. Never leave silent changes. Either:
   - stage and commit a complete logical change with a Conventional Commit
     message (the hooks enforce format and fast gates), or
   - explicitly report every leftover WIP file with: what it is, why it is not
     committable yet, and the exact next step to finish it.
4. If the change is user- or architecture-visible, confirm `CHANGELOG.md`
   Unreleased and the owning normative doc were updated.
5. Do not modify files unrelated to the task (especially prior WIP), do not
   stage generated files by hand, and do not claim success without having run
   the checks.
