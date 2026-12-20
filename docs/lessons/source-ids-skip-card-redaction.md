---
type: Lesson
title: Exempt tool-source ids from card redaction only
description: "Card-number regex masked UUID tool-source ids; mark id fields with `x-id: true` / `id_keys()` while still refusing saved secrets."
x-when: ["path: src-rust/src/sources.rs", "path: src-rust/src/sources/*.rs"]
tags: [sources, security, redaction, ids]
status: stable
generated: { by: "antigravity/gemini-helium", at: "2026-12-20T02:45:04Z" }
sources:
  - id: sources-rs
    resource: ../../src-rust/src/sources.rs
    title: Runtime tool-source seam
---

# What happened

Commits `09bdadb` and `e3342b9`: card-number redaction masked UUID ids returned/passed by tool sources, breaking follow-up calls. First exemption risked letting saved secrets pass inside id fields.[^sources-rs]

# Why

UUID digit runs can match credit-card patterns. Skipping all private-input checks on id fields opens a leak path if model echoes a saved secret there.

# Do instead

Mark input id properties with `"x-id": true` and list result id keys in `Source::id_keys()`. Skip secret regex patterns for plain ids (`letters, digits, :_.-`), never skip saved-secret check.

[^sources-rs]: src-rust/src/sources.rs — `SourceTool::schema` (`x-id`) and `Source::id_keys()`.
