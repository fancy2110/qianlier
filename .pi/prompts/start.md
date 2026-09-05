Session start ritual for task: {{task}}

1. Run `git status --short` and read `AGENTS.md`, plus `docs/README.md` to
   identify any normative doc the task touches.
2. Report the current tree state: what is modified/untracked, and flag files
   that are unrelated WIP from prior sessions — do NOT touch them.
3. State the plan as 3–6 bullets, naming the files you expect to touch and the
   layer each belongs to (UI/store, IPC command/event, service/model, proxy
   crate). Use the task routing table in `AGENTS.md` to pick the fastest
   owning verification command.
4. Confirm the baseline is green for the owning area (run the smallest
   relevant existing check) BEFORE editing, so later failures are
   attributable to this task.
5. Only then implement. One logical change per commit; Conventional Commit
   subjects; update the normative doc and `CHANGELOG.md` in the same change.
