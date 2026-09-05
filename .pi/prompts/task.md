Implement: {{task}}

Follow `.agents/skills/qianlier-dev-flow/SKILL.md`:

1. Read `AGENTS.md`, the nearest nested rules, `docs/README.md`, and the owning
   code/tests before editing.
2. Map the change across the layers it touches: UI/store, IPC command/event,
   service/model, proxy crate.
3. Implement in the owning layer; update mirrored DTOs and the normative doc in
   the same step.
4. Run focused checks first, then the full ladder: `./scripts/verify_all.sh`
   (or `/verify`).
5. Report the diff summary, checks run, and anything left for manual/app-level
   verification.
