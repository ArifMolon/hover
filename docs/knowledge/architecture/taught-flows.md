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

`platform::recorder` wraps a second, listen-only `CGEventTap` (`rd_record_*`), separate from the takeover monitor (`rd_listen`) and from `DesktopDriver`.[^desktop-m] It skips Sohi's own process, password fields and private browser windows; text is the focused field's `AXValue` at commit time (dropped over 64 KB), shortcuts are separate events. Starting needs Input Monitoring and Accessibility, and `rd_record_start` returns whether the tap was really created. Pause is native too (`rd_record_pause`): the tap reads nothing and its queue is cleared. AX reads use an 80 ms timeout. `RecordingSession` drops events while paused and runs `Redactor` on titles and values before storing.[^model-rs] The live session and one drain thread are in `taught_flow_live.rs`; when the tap is gone while the session is recording, the session is paused and `status` carries `recorder_stopped`. Discarding or saving deletes the raw session from the store.[^live-rs]

# Review and storage

`record_draft` sends the stopped session to the selected execution provider through `providers::generate` (one structured JSON call) and returns an editable `ReviewDraft`; nothing is saved until the user saves it.[^plan-rs] The prompt is capped at 200 KB (event values are dropped first) and tells the model when a step is irreversible.[^plan-rs] The review card lists every step with an `irreversible` toggle and marks fixed text that is not a `{{placeholder}}`.[^ui-js] Saving re-pins every tool binding's `irreversible` flag to the installed tool, gives the new flow and activities fresh ids (a step may still reuse an already saved activity), checks the wiring (args, `ActivityOutput` sources, placeholders) and rejects a duplicate flow name.[^live-rs] Tables `taught_flows`, `activities`, `recording_sessions` are additive in schema v4; `workflows` is untouched.[^store-rs]

# Replay

`run_taught_flow` validates flat inputs and outputs, stops at a `stale` activity, and marks only the failing activity stale when its control is missing.[^run-rs] Before every step of a mechanical activity that sends input, and again after each approval, it brings the activity's app to the front; with another app in front it stops as `NeedsRecovery` without input and leaves the activity active.[^run-rs] A step finds its control by AX role and title in that app's window, never by coordinates (the recorded window title is not compared: titles change between recording and replay), and sends input through `platform::validate` and `DesktopDriver::dispatch` with the run ticket; `perform` reads a fresh frame and refuses when the app the control was found in is no longer in front.[^live-rs] A step asks a card when it is marked irreversible, when `guard::danger` flags its control title, or when it is a Return/Enter or Cmd+W/Cmd+Q shortcut; the card names the action, the control and the text (through `Redactor::display`). A tool result with `done: false` stops the run like a decline. Decision output is checked with `guard::injected` and `Redactor::secret` and capped at 1200 characters.[^run-rs] The `Interlock` ticket is held only while a mechanical activity sends input; approvals release it because the confirmation card takes the same lock (lesson `approval-card-takes-run-lock`).[^run-rs]

# Entry points

Console ops `record`, `record_draft`, `taught_flows`, `run_taught_flow` and the native voice tool `run_taught_flow` (exact flow name, inputs as JSON text; an ambiguous name is refused). The tool asks one "Run <flow>?" card first when the flow has a mechanical or tool activity; the catalogue entry stays `irreversible: false` because the card belongs to the handler.[^live-rs] The Memory page section is `public/taught-flows.js`.[^ui-js]

# Limits (v1)

No STT source feeds narration yet (the `record` op accepts transcript lines); controls are matched by role and title only (the observed frame has no `AXIdentifier`); only the dispatch shortcut set replays; decision activities make no tool calls; typed text is captured only on Return or Tab; a missed control marks the activity stale and nothing clears it; recording controls live on the console Memory page, not a floating bar. None of this has run on a live Sohi.app yet.

[^model-rs]: src-rust/src/taught_flow.rs
[^plan-rs]: src-rust/src/taught_flow_plan.rs
[^run-rs]: src-rust/src/taught_flow_run.rs
[^live-rs]: src-rust/src/taught_flow_live.rs
[^store-rs]: src-rust/src/store.rs
[^desktop-m]: src-rust/native/desktop.m
[^ui-js]: public/taught-flows.js
[^grill]: docs/plans/taught-flows/grill.md
