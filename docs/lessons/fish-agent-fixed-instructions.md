---
type: Lesson
title: Keep Honcho profile out of stored Fish agent
description: Honcho profile summary leaked into the stored Fish agent prompt; keep the stored prompt fixed and override per session.
x-when: ["path: src-rust/src/fish.rs", "path: src-rust/src/memory/honcho.rs"]
tags: [fish, honcho, privacy, voice]
status: stable
generated: { by: "antigravity/gemini-helium", at: "2026-12-20T02:45:04Z" }
sources:
  - id: honcho-rs
    resource: ../../src-rust/src/memory/honcho.rs
    title: Honcho memory adapter
---

# What happened

Commit `37ef8b7`: user's Honcho profile summary risked being persisted inside the remote Fish agent record instead of staying session-scoped.[^honcho-rs]

# Why

Agent Sohi creates at Fish is stored remotely. Putting dynamic peer-card text into agent creation prompt persists personal profile outside session lifecycle and freezes stale data.

# Do instead

Build stored Fish agent with fixed instructions only. Inject cached Honcho profile summary only in per-session override.

[^honcho-rs]: src-rust/src/memory/honcho.rs — Honcho adapter fetches background peer card for session instructions.
