---
type: Lesson
title: Release the run lock before asking
description: The taught-flow executor held its Interlock ticket while asking for approval, but the confirmation card takes the same lock, so every live approval would fail as busy; hold the ticket only while sending input.
x-when: ["path: src-rust/src/taught_flow_run.rs", "path: src-rust/src/guard.rs"]
tags: [interlock, approval, taught-flows]
status: stable
generated: { by: "claude/opus-5.5", at: "2026-12-20T03:30:00Z" }
sources:
  - id: taught-flow-run
    resource: ../../src-rust/src/taught_flow_run.rs
    title: Taught flow executor
  - id: engine-confirm
    resource: ../../src-rust/src/engine.rs
    title: Runtime::confirm takes the run lock
---

# What happened

First `run_taught_flow` called `Interlock::begin` once and held the ticket for the whole flow. Irreversible steps and tool bindings then asked `Approve`. Tests passed with a fake approver.[^taught-flow-run]

# Why

The production approver is `Runtime::confirm`. It calls `lock.begin()` itself and refuses when a ticket is held ("busy").[^engine-confirm] A fake approver never touches the lock, so the deadlock is invisible offline.

# Do instead

Hold the ticket only while a mechanical activity sends input. Release it before an approval, take it again after; stop if another action took it. Tool and decision calls run without it. Test approvals with an approver that tries `begin()` itself.

[^taught-flow-run]: src-rust/src/taught_flow_run.rs — `Held` releases and retakes the ticket around approvals.
[^engine-confirm]: src-rust/src/engine.rs — `confirm_within` begins its own ticket for the card.
