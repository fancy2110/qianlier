# Solo Workflow & AI-Assisted Development

## One PR per release

Keep `main` releasable. Start one short-lived integration branch from an
up-to-date `origin/main` for the release. Never push directly to `main`.

1. Commit one logical change at a time with a Conventional Commit subject.
   Stage only its paths and run the owning checks in [AGENTS.md](../AGENTS.md).
   Record each result against the change. Keep unrelated work separate.
2. When the candidate is ready, check the full diff against `origin/main`
   and record the clean branch head SHA. Push the commits together with a
   normal push to the integration branch. Open one PR targeting `main` if
   none exists for the release. Reuse it for all review fixes.
3. Describe scope and commit groups in the PR. Include compatibility and
   security impacts, the candidate SHA, focused checks, full local results,
   CI links and any skipped or outstanding manual checks with reasons.
4. Require the full local pre-push ladder and all PR CI checks to pass for
   that same head SHA. If the head changes, batch the corrections, repeat
   the gates and refresh the PR record. Keep the PR open if any check is blocked or missing.
5. Confirm the diff still matches the scope and resolve all blocking reviews
   and open threads. Use `gh pr merge <number> --merge --match-head-commit <sha>`
   to preserve the individual commits. Fetch `origin/main` and verify the
   candidate is an ancestor and the merge tree matches the reviewed result.

## Rollback and release

Before merge, revert a faulty commit with `git revert <sha>` on the same
branch and revalidate the candidate. After merge, prepare a corrective release
from current `origin/main` through the same branch and PR process. Revert
individual commits in reverse dependency order, or verify the first parent
is the previous main tip and use `git revert -m 1 <merge-sha>` for the whole
release. Preserve history and run the same gates.

Merging integrates code only. Native candidate builds are [manual](release.md).
Tags do not publish the desktop. Follow the release checklist separately for
distribution and for restoring a historical host and its data. If an urgent fix
interrupts local work, save the unfinished changes as `chore: WIP <area> ...` or use `git stash -u`
before switching tasks.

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

Fix failures before pushing or merging. Do not bypass hooks or CI.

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
  `docs/` and keep using the release branch.

## Definition of done

A task is done when:

- [ ] Code and tests land together. Follow the [bindings gate](verification-workflow.md#native-and-compatibility-gates) for frozen native snapshots or live IPC generation.
- [ ] Owning normative doc updated (`docs/README.md` index)
- [ ] `CHANGELOG.md` Unreleased section updated
- [ ] Focused checks recorded and a single-purpose commit made on the release branch

The release is integrated once the candidate passes the full local and CI
gates above and its PR merge is verified on `origin/main`.
