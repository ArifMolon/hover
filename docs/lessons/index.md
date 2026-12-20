---
okf_version: "0.3"
title: "Sohi lessons"
description: "What broke while building Sohi, why it broke, and what to do instead: one short lesson per incident."
---

# Lessons

One line per lesson, matching its `description`.

- [approval-card-takes-run-lock.md](approval-card-takes-run-lock.md): The taught-flow executor held its Interlock ticket while asking for approval, but the confirmation card takes the same lock, so every live approval would fail as busy; hold the ticket only while sending input.
- [check-log-path-after-cd.md](check-log-path-after-cd.md): check.sh changed into src-rust halfway, so a relative log path stopped resolving and the run failed though nothing was broken; resolve path arguments before the first cd.
- [fish-agent-fixed-instructions.md](fish-agent-fixed-instructions.md): Honcho profile summary leaked into the stored Fish agent prompt; keep the stored prompt fixed and override per session.
- [linked-worktree-duplicate-bundles.md](linked-worktree-duplicate-bundles.md): Bound-folder scanning indexed duplicate OKF bundles inside linked git worktrees; skip `.git/worktrees/` targets while keeping `.git/modules/` submodules.
- [memory-check-before-cut.md](memory-check-before-cut.md): Memory sources truncated text before the seam checked secrets, letting partial card numbers pass; return whole text and check before cutting at the seam.
- [secret-assert-digit-boundary.md](secret-assert-digit-boundary.md): A memory test asserted the reply never contains "4111" and failed once because a nanosecond timestamp in the reply (641112305) held those digits; match the card digits only between non-digits, which still catches a partial leak.
- [source-ids-skip-card-redaction.md](source-ids-skip-card-redaction.md): Card-number regex masked UUID tool-source ids; mark id fields with `x-id: true` / `id_keys()` while still refusing saved secrets.
- [clippy-after-field-removal.md](clippy-after-field-removal.md): Removing Context.last_result left `..Default::default()` on literals that now set every field; tests passed, clippy needless_update failed. Run clippy --all-targets after a field removal.
- [prettier-rewrites-whole-files.md](prettier-rewrites-whole-files.md): prettier --write rewrote ~2,700 untouched lines of public/app.js; the repo's JS is not prettier-formatted. Edit only your lines; restore and redo if a formatter ran.
