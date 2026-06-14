---
name: "qianlier-dev-flow"
description: "Automates the full development iteration loop for Qianlier: review codebase → create plan → iterate → verify (cargo check + pnpm build) → update context docs (AGENTS.md, project_rules.md, skills, README). Invoke when user wants to audit the project, run a dev cycle, fix issues, or perform end-of-session cleanup."
---

# Qianlier Development Flow

Automates the complete development iteration loop for the Qianlier project (Tauri 2 + Svelte 5 + Zustand + Tailwind CSS 4).

---

## Prerequisites

Before starting, ensure these reference documents are available:
- [AGENTS.md](file:///Users/xiaocy/Documents/fancy2110/Qianlier/AGENTS.md) — coding rules
- [.trae/project_rules.md](file:///Users/xiaocy/Documents/fancy2110/Qianlier/.trae/project_rules.md) — project structure & data flow
- [README.md](file:///Users/xiaocy/Documents/fancy2110/Qianlier/README.md) — tech stack & build commands

---

## Step 1: Review & Plan

### Review Checklist

Execute these checks and report findings to the user BEFORE writing any plan:

1. **Rust Compilation**
   ```bash
   cargo check --lib -p qianlier 2>&1 | grep -E "^error|^warning"
   ```
   - Count errors and warnings
   - Identify if warnings are new or pre-existing

2. **Frontend Build**
   ```bash
   pnpm build 2>&1 | tail -5
   ```
   - Confirm 0 errors; note JS/CSS bundle sizes

3. **Code Quality Scan** (use Grep to find anti-patterns)
   - `let _ = sender.send(...)` → should be `.ok()` or `.log_err()`
   - `unwrap()` in non-test code → should be `map_err(|e| e.to_string())`
   - `unsafe` blocks → should be removed or justified
   - `store.setState()` called from Svelte components → should use store action methods
   - `$derived(store.getState().x)` in Svelte → should be `$state` + `subscribe`

4. **Documentation Freshness**
   - Check `AGENTS.md` references match current architecture
   - Check `project_rules.md` module list matches actual source tree
   - Check `README.md` build commands are accurate
   - Check Skills (`tauri.md`, `svelte5.md`, `zustand.md`) still match code patterns

5. **Dead Code / Orphans**
   - Files in `commands/` not imported via `mod.rs`
   - Components not used in any template
   - CSS classes defined but unused

### Plan Output

Create a plan file at `.trae/documents/dev-flow-{date}.md` with:
- Summary of findings
- Prioritized task list (P0/P1/P2)
- Files to change with exact paths
- Verification steps

**CRITICAL**: Do NOT start editing until the user approves the plan.

---

## Step 2: Iterate

After plan approval:

1. **Create TodoList** using TodoWrite with merge=false
   - One task per change area
   - Mark the first task `in_progress`

2. **Execute tasks sequentially**
   - Read each file before editing
   - Make minimal, focused changes
   - Mark each task `completed` immediately after finishing

3. **Concurrent edits allowed** for independent files
   - Multiple SearchReplace/Write calls in one tool batch
   - But only when files don't depend on each other

4. **Rules during iteration**
   - Follow AGENTS.md coding rules strictly
   - Use `use tauri::Manager;` for window API access
   - Svelte stores: `$state` + `subscribe` + `onDestroy(unsub)`
   - No `unwrap()`, no `let _ = sender.send(...)`, no `unsafe`

---

## Step 3: Verify

After all tasks are `completed`:

```bash
# Rust check (must be 0 errors)
cargo check --lib -p qianlier

# Frontend build (must be 0 errors)
pnpm build
```

### On Failure
- Read error messages carefully
- Fix the root cause (not the symptom)
- Re-run verification
- Update the plan if scope changes

### On Success
- Report: "Rust 0 errors, X warnings; Frontend 0 errors"
- Proceed to Step 4

---

## Step 4: Update Context

After verification passes, update the following documents based on what changed:

### Always Check

| Document | Path | Update Trigger |
|----------|------|---------------|
| **AGENTS.md** | `/Users/xiaocy/Documents/fancy2110/Qianlier/AGENTS.md` | New coding patterns discovered, new anti-patterns found, API changes |
| **project_rules.md** | `/Users/xiaocy/Documents/fancy2110/Qianlier/.trae/project_rules.md` | Module added/removed/renamed, data flow changed, architecture shift |
| **README.md** | `/Users/xiaocy/Documents/fancy2110/Qianlier/README.md` | Tech stack change, new build command, new feature mode |

### Conditionally Update

| Document | Path | Update Trigger |
|----------|------|---------------|
| **Skills** | `.trae/skills/tauri.md`, `svelte5.md`, `zustand.md` | API patterns evolved, new best practices found |
| **Plan documents** | `.trae/documents/*.md` | Archive completed plans, delete obsolete ones |
| **CHANGELOG.md** | `.trae/CHANGELOG.md` | Significant feature addition or architecture change |
| **ROADMAP.md** | `.trae/ROADMAP.md` | Feature status changed (done/in-progress) |

### Archive Rule

When `.trae/documents/` has 15+ plan files:
- Move completed plans to `.trae/archive/`
- Keep only 3-5 active/recent plans in `documents/`

### Final Report

Output a summary of:
- Files created/modified/deleted
- Documents updated with specific file links
- Verification results (Rust errors/warnings, frontend bundle sizes)
