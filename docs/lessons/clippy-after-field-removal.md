---
type: Lesson
title: Run clippy after removing a struct field
description: Deleting the unused Context.last_result left two struct literals that set every remaining field plus `..Default::default()`; cargo test passed, clippy -D warnings failed on needless_update. Run clippy --all-targets after any field removal, before check.sh.
x-when: ["path: src-rust/src/memory/route.rs", "path: src-rust/src/tools.rs"]
tags: [clippy, rust, checks]
status: stable
generated: { by: "claude/opus-5.5", at: "2026-12-20T15:00:00Z" }
sources:
  - id: tools-rs
    resource: ../../src-rust/src/tools.rs
    title: Voice memory tool handlers
---

# What happened

The close-out removed `Context::last_result` from the memory router. Every test passed. `cargo clippy --all-targets -- -D warnings` then failed twice in `tools.rs`: `needless_update`, because the recall and save handlers now set both remaining fields (`projects`, `hint`) and still ended with `..Default::default()`.[^tools-rs]

# Why

`cargo test` does not run clippy. A struct update that was needed before a field went away becomes dead the moment the last unset field is removed.

# Do instead

After removing a field, grep its struct's literals and drop `..Default::default()` where every field is now set. Run `cargo clippy --locked --all-targets -- -D warnings` before `scripts/check.sh`.

[^tools-rs]: src-rust/src/tools.rs — `recall` and `save` build the router's `Context`.
