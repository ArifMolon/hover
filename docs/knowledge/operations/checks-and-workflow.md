---
type: Playbook
title: Checks and Workflow
description: Required `scripts/check.sh` verification suite, branch and commit conventions, and where working notes live.
tags: [workflow, ci, checks, git]
status: stable
generated: { by: "antigravity/gemini-helium", at: "2026-12-20T02:45:04Z" }
sources:
  - id: agents-md
    resource: ../../../AGENTS.md
    title: Repository rules and checks
  - id: check-sh
    resource: ../../../scripts/check.sh
    title: Full verification runner
---

Run `scripts/check.sh [log]` before declaring a change done.[^agents-md][^check-sh] Exit code `0` means every step passed; the log ends with one `EXIT <code> : <command>` line per command (default log `/tmp/sohi-checks.log`).[^check-sh]

# Verification Sequence

`scripts/check.sh` runs in order:[^check-sh]

1. `npm ci` (only if `node_modules` is missing)
2. `npm run build`
3. `npm test`
4. `node scripts/audit.mjs` (serves `dist/`, so it runs after build)
5. `cargo fmt --check` (in `src-rust/`)
6. `cargo clippy --locked --all-targets -- -D warnings`
7. `cargo test --locked --no-fail-fast`
8. `HOVER_BRAND=Sohi cargo test --locked --lib`
9. `cargo test --locked --no-fail-fast` under a fresh temporary `HOME` containing a canary `mcp-servers.json` on both macOS and Linux data paths; fails if the canary marker is created.

When README or docs claims change, also run `npm run check:claims`.[^agents-md]

Only Rust has a formatter check (`cargo fmt --check`). `public/` and `scripts/` JavaScript is not prettier-formatted and nothing checks its style: match the surrounding file by hand and never run prettier on it (it rewrites whole files, and upstream fixes are cherry-picked by hand). `npm test` runs `scripts/*.test.mjs`; tests for pure helpers in `public/*.js` live there and import the helper (`memory.test.mjs`, `taught-flows.test.mjs`). A relative log path given to `scripts/check.sh` resolves against the caller's directory.[^check-sh]

# Branch, Commits, and Notes

- Integration branch is `main`; task branches start from `main` and merge back. Never push unless asked.[^agents-md]
- When multiple agents share the `main` checkout, commit only your own paths (`git commit -- <paths>`).
- Use Conventional Commits, imperative mood, subject at most 50 characters.[^agents-md]
- Working notes go in `my-docs/` (untracked).[^agents-md]
- Durable architecture facts go in `docs/knowledge/`; non-obvious incident lessons go in `docs/lessons/`.

[^agents-md]: AGENTS.md — checks, branch policy, commit format, and `my-docs/` rule.
[^check-sh]: scripts/check.sh — exact command order and canary `HOME` isolation test.
