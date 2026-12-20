---
type: Architecture
title: Taught Flows
description: Record a demonstration, segment it into single-app activities, review, save and replay it; separate tables, a listen-only recorder and an executor that replays only through the guarded DesktopDriver seam.
tags: [taught-flows, record, activities, interlock, security]
status: draft
generated: { by: "claude/opus-5.5", at: "2026-12-20T04:30:00Z" }
sources:
  - id: model-rs
    resource: ../../../src-rust/src/taught_flow.rs
    title: Domain model, recording session, flat schema checks
  - id: plan-rs
    resource: ../../../src-rust/src/taught_flow_plan.rs
    title: Segmenter and review draft
  - id: run-rs
    resource: ../../../src-rust/src/taught_flow_run.rs
    title: Executor behind UiRunner, ToolCaller, DecisionRunner, Approve
  - id: live-rs
    resource: ../../../src-rust/src/taught_flow_live.rs
    title: Live recording, production adapters, console ops and the voice tool
  - id: store-rs
    resource: ../../../src-rust/src/store.rs
    title: Schema v4 tables
  - id: desktop-m
    resource: ../../../src-rust/native/desktop.m
    title: Listen-only teaching recorder (rd_record_*)
  - id: ui-js
    resource: ../../../public/taught-flows.js
    title: Memory page section
  - id: grill
    resource: ../../plans/taught-flows/grill.md
    title: Design decisions q1-q9
---

A **taught flow** is a saved list of activity invocations; each **activity** stays in one app and is `mechanical` (replayed clicks, typing, shortcuts) or `decision` (one scoped model call returning declared outputs), optionally bound to a tool from a tool source.[^model-rs] Decisions are in the grill.[^grill]

# Recording

`platform::recorder` wraps a second, listen-only `CGEventTap` (`rd_record_*`), separate from the takeover monitor (`rd_listen`) and from `DesktopDriver`.[^desktop-m] It skips Sohi's own process, password fields and private browser windows; text is the focused field's `AXValue` at commit time, shortcuts are separate events. `RecordingSession` drops events while paused and runs `Redactor` on titles and values before storing.[^model-rs] The live session and a drain thread are in `taught_flow_live.rs`.[^live-rs]

# Review and storage

`record_draft` sends the stopped session to the selected execution provider through `providers::generate` (one structured JSON call) and returns an editable `ReviewDraft`; nothing is saved until the user saves it.[^plan-rs] Saving re-pins every tool binding's `irreversible` flag to the installed tool, because the review card is editable.[^live-rs] Tables `taught_flows`, `activities`, `recording_sessions` are additive in schema v4; `workflows` is untouched.[^store-rs]

# Replay

`run_taught_flow` validates flat inputs and outputs, stops at a `stale` activity, and marks only the failing activity stale when its control is missing.[^run-rs] A mechanical step finds its control by AX role and title on a fresh frame, never by coordinates, and sends input through `platform::validate` and `DesktopDriver::dispatch` with the run ticket.[^live-rs] The `Interlock` ticket is held only while a mechanical activity sends input; approvals release it because the confirmation card takes the same lock (lesson `approval-card-takes-run-lock`).[^run-rs]

# Entry points

Console ops `record`, `record_draft`, `taught_flows`, `run_taught_flow` and the native voice tool `run_taught_flow` (exact flow name, inputs as JSON text).[^live-rs] The Memory page section is `public/taught-flows.js`.[^ui-js]

# Limits (v1)

No STT source feeds narration yet (the `record` op accepts transcript lines); controls are matched by role and title only (the observed frame has no `AXIdentifier`); only the dispatch shortcut set replays; decision activities make no tool calls; recording controls live on the console Memory page, not a floating bar.

[^model-rs]: src-rust/src/taught_flow.rs
[^plan-rs]: src-rust/src/taught_flow_plan.rs
[^run-rs]: src-rust/src/taught_flow_run.rs
[^live-rs]: src-rust/src/taught_flow_live.rs
[^store-rs]: src-rust/src/store.rs
[^desktop-m]: src-rust/native/desktop.m
[^ui-js]: public/taught-flows.js
[^grill]: docs/plans/taught-flows/grill.md
