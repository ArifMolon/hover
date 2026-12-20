---
okf_version: "0.3"
title: "Sohi lessons"
description: "What broke while building Sohi, why it broke, and what to do instead: one short lesson per incident."
---

# Lessons

One line per lesson, matching its `description`.

- [fish-agent-fixed-instructions.md](fish-agent-fixed-instructions.md): Honcho profile summary leaked into the stored Fish agent prompt; keep the stored prompt fixed and override per session.
- [fresh-worktree-needs-dist.md](fresh-worktree-needs-dist.md): `cargo test` in a new worktree failed with a proc-macro panic: `tauri::generate_context!()` needs `dist/`, which only `npm run build` makes; run `npm ci` and `npm run build` (or `scripts/check.sh`) first.
- [linked-worktree-duplicate-bundles.md](linked-worktree-duplicate-bundles.md): Bound-folder scanning indexed duplicate OKF bundles inside linked git worktrees; skip `.git/worktrees/` targets while keeping `.git/modules/` submodules.
- [memory-check-before-cut.md](memory-check-before-cut.md): Memory sources truncated text before the seam checked secrets, letting partial card numbers pass; return whole text and check before cutting at the seam.
- [no-prettier-config.md](no-prettier-config.md): `npx prettier --write` on one JS file rewrote hundreds of unrelated lines: the repo has no prettier config and its JS is not prettier-clean; edit JS by hand in the house style.
- [source-ids-skip-card-redaction.md](source-ids-skip-card-redaction.md): Card-number regex masked UUID tool-source ids; mark id fields with `x-id: true` / `id_keys()` while still refusing saved secrets.
