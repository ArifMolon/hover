---
type: Lesson
title: Skip linked git worktrees when scanning bound folders
description: Bound-folder scanning indexed duplicate OKF bundles inside linked git worktrees; skip `.git/worktrees/` targets while keeping `.git/modules/` submodules.
x-when: ["path: src-rust/src/memory/bound.rs"]
tags: [memory, scanner, git, worktree]
status: stable
generated: { by: "antigravity/gemini-helium", at: "2026-12-20T02:45:04Z" }
sources:
  - id: bound-rs
    resource: ../../src-rust/src/memory/bound.rs
    title: Bound folder scanner
---

# What happened

Commit `071b106`: bound-folder scan indexed every linked git worktree's `docs/knowledge/index.md` as separate bundle, duplicating project knowledge. Naive fix ("skip any dir where `.git` is a file") breaks git submodules.[^bound-rs]

# Why

Both linked worktrees and submodules use `.git` file with `gitdir:` line. Only worktrees point into `.git/worktrees/`; submodules point into `.git/modules/`.

# Do instead

Read `.git` file (bounded size) and skip only when `gitdir:` path contains `.git/worktrees/`. Explicit `include` entries still scan even if worktree.

[^bound-rs]: src-rust/src/memory/bound.rs — `worktree()` checks `gitdir:` for `.git/worktrees/`.
