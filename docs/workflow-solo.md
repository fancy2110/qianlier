# Solo Workflow & AI-Assisted Development

Operating model for a single developer working with AI coding agents. The goal
is small, reviewable units of work without the overhead of feature branches.

## Trunk-based development

- One long-lived branch: `main`. No feature branches for solo work — they add
  context-switching cost and no review benefit.
- Commit directly to `main`. Commits are the review and rollback unit:
  - One logical change per commit (`feat:`, `fix:`, `refactor:`, `test:`,
    `docs:`, `chore:` …). Never mix unrelated files.
  - Every pushed commit must pass the gates below; `main` is always releasable.
- Native candidate builds are [manual](release.md). Tags do not publish the desktop. If an urgent fix is needed while
  you have local WIP, commit the WIP as `chore: WIP <area> ...` or use
  `git stash -u`, then fix.

> The AI agent must run `git status` first and never stage files outside the
> task. If existing WIP blocks a gate (e.g. an uncommitted file that doesn't
> format), the agent reports it instead of editing that file.

## Work-in-progress rule

WIP does not live in the working tree overnight:

- If something is incomplete but committed, mark it with a `chore: WIP …`
  commit or put it behind a disabled flag — the tree must still build and the
  gates for *committed* content must pass.
- Local-only WIP is acceptable during a task; the session-closing ritual
  (below) forces a decision before the agent stops.

## Gates (enforced, not advisory)

| Gate | Where | Speed |
|---|---|---|
| Whitespace / conflict markers, staged-only `rustfmt`, hand-edited generated bindings | `pre-commit` hook | seconds |
| Conventional Commits message format | `commit-msg` hook | instant |
| Full ladder: fmt, clippy, `cargo test --workspace`, vitest, layout contract, TS binding drift, fixture drift | `pre-push` hook + CI | minutes |
| Advisories, licenses, bans and sources (`cargo deny --all-features --locked check`) | CI | minutes |
| Cross-machine reproducibility | GitHub Actions CI | minutes |

Install hooks once after clone:

```bash
git config core.hooksPath .githooks   # already set for this checkout
```

Bypass in emergencies with `--no-verify`, then fix forward; the pushed CI
gate still catches anything.

## Change log

Every user-visible or architecture-visible change gets a bullet under the
**Unreleased → Changed/Fixed/Added** section of `CHANGELOG.md` in the same
commit. This replaces a task tracker for single-person work: the changelog is
the release notes and the history of decisions.

## AI session ritual

The prompt templates `.pi/prompts/start.md` and `.pi/prompts/stop.md`
encode the contract:

1. **Start** (`/start`): read `AGENTS.md` + `docs/README.md`; report
   `git status`; state the plan as 3–6 bullets with files touched; confirm
   the nearest green baseline.
2. **During**: implement in the smallest unit; verify with the owning check
   from the task routing table; update the normative doc + `CHANGELOG.md` in
   the same change.
3. **Stop** (`/stop`): run the relevant gates; report PASS/FAIL; either
   `git commit` with a Conventional Commit message or explicitly list every
   leftover WIP file and why it is not committed. Never leave silent changes.

## Task backlog

No issue tracker is required for one person. Sources of truth, in order:

- Unchecked items in `docs/*-tasks.md` / backlog sections (review before
  trusting; see `docs/model-context-inventory.md`).
- `TODO`/`FIXME` comments tied to a module.
- For anything bigger than a day's work, add a short dated entry under
  `docs/` rather than a branch.

## Definition of done

A task is done when:

- [ ] Code and tests land together. Follow the [bindings gate](verification-workflow.md#native-and-compatibility-gates) for frozen native snapshots or live IPC generation.
- [ ] Owning normative doc updated (`docs/README.md` index)
- [ ] `CHANGELOG.md` Unreleased section updated
- [ ] Gates pass locally (`pre-push`) and the change is committed on `main`
