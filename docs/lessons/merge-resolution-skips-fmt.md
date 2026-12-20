---
type: Lesson
title: Run cargo fmt on files a merge conflict touched
description: The main merge into sohi-myra resolved tools.rs by hand and committed a line rustfmt splits; check.sh failed only at cargo fmt --check, after a full build and test run. Run cargo fmt on the resolved files before the merge commit.
x-when: ["path: src-rust/src/tools.rs", "path: scripts/check.sh"]
tags: [checks, merge, rust]
status: stable
generated: { by: "claude/opus-5.5", at: "2026-12-20T11:30:00Z" }
sources:
  - id: check-sh
    resource: ../../scripts/check.sh
    title: The full check suite
---

# What happened

Merging main into `ArifMolon/sohi-myra` conflicted in `tools.rs`. The resolution kept both irreversible tools in one `assert_eq!` line, longer than rustfmt allows. `cargo check` passed, the merge was committed, and the check run ended `EXIT 1 : cargo fmt --check` with every test green.[^check-sh]

# Why

A conflict is resolved by hand, outside any formatter, and `cargo check` does not look at layout. Hover has no pre-commit hook, so nothing formats before the commit.

# Do instead

After resolving a conflict, run `cargo fmt -- <the resolved .rs files>` in `src-rust/` before the merge commit.

[^check-sh]: scripts/check.sh
