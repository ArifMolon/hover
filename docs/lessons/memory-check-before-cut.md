---
type: Lesson
title: Check memory text before cutting
description: Memory sources truncated text before the seam checked secrets, letting partial card numbers pass; return whole text and check before cutting at the seam.
x-when: ["path: src-rust/src/memory*.rs", "path: src-rust/src/memory/*.rs"]
tags: [memory, security, redaction]
status: stable
generated: { by: "antigravity/gemini-helium", at: "2026-12-20T02:45:04Z" }
sources:
  - id: memory-rs
    resource: ../../src-rust/src/memory.rs
    title: Memory source seam
---

# What happened

Commit `ef27e75`: memory sources cut lines at 300 chars and replies at 700 chars before `src-rust/src/memory.rs` ran secret check. Partial card number passed filter.[^memory-rs]

# Why

Regex secret/card checks need full token intact. Pre-truncation splits secret across cut boundary, breaking match.

# Do instead

Return hit text whole from every `MemorySource` adapter. Let the seam run injection and secret checks first, then cut to `BODY_CHARS`.

[^memory-rs]: src-rust/src/memory.rs — memory seam enforces guards and `BODY_CHARS` cap.
