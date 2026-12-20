---
type: Lesson
title: Build the interface before cargo in a fresh worktree
description: "`cargo test` in a new worktree failed with a proc-macro panic: `tauri::generate_context!()` needs `dist/`, which only `npm run build` makes; run `npm ci` and `npm run build` (or `scripts/check.sh`) first."
x-when: ["path: src-rust/**", "command: cargo test"]
tags: [build, tauri, worktree, tooling]
status: stable
generated: { by: "claude-code/claude-opus-5-5", at: "2026-12-20T00:00:00Z" }
sources:
  - id: shell-rs
    resource: ../../src-rust/src/shell.rs
    title: generate_context! reads frontendDist at compile time
  - id: check-sh
    resource: ../../scripts/check.sh
    title: check.sh installs and builds before cargo
---

# What happened

Myra ticket 05: the first `cargo test --test kommo` in a new linked worktree stopped with `proc macro panicked ... The frontendDist configuration is set to "../dist" but this path doesn't exist`, at `tauri::generate_context!()`.[^shell-rs]

# Why

`dist/` and `node_modules/` are gitignored, so a new worktree has neither. The Tauri macro reads `dist/` while compiling the lib, so every cargo target fails, not only the shell.

# Do instead

In a new worktree run `npm ci --ignore-scripts` and `npm run build` once before any cargo command, or start with `scripts/check.sh`, which does both first.[^check-sh]

[^shell-rs]: src-rust/src/shell.rs — `.build(tauri::generate_context!())`.
[^check-sh]: scripts/check.sh — `npm ci` when `node_modules` is missing, then `npm run build`, before the cargo steps.
