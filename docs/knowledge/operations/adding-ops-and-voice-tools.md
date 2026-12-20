---
type: Playbook
title: Adding a Console Op or a Voice Tool
description: Every place a new control op or a new voice tool must touch (shell.rs dispatch arm and its pinned table, session and interrupt flags, the tool catalogue, golden file and per-provider tool counts), so the tests that pin them fail for a known reason.
tags: [shell, control-op, voice, tools, golden, checklist]
status: draft
generated: { by: "claude/opus-5.5", at: "2026-12-20T06:30:00Z" }
sources:
  - id: shell-rs
    resource: ../../../src-rust/src/shell.rs
    title: Control op dispatch, session_need, interruptible, control_table tests
  - id: tools-rs
    resource: ../../../src-rust/src/tools.rs
    title: Static tool catalogue and its tests
  - id: golden
    resource: ../../../src-rust/tests/fixtures/tool-catalogue.json
    title: Golden rendering of the catalogue
  - id: voice-rs
    resource: ../../../src-rust/src/voice.rs
    title: Gemini Live (bidi) setup and its tool-count test
  - id: realtime-rs
    resource: ../../../src-rust/src/voice/realtime.rs
    title: Fish Realtime setup and its tool-count test
---

Both changes are pinned by tests on purpose; each step below names the test that fails when it is missed. Taught flows added four ops and one voice tool and hit every one of them.

# A console op

1. Add the dispatch arm in `shell.rs`. Guard it with the window it serves (`"record" if label == "console" =>`); an op without a guard is reachable from every window that can send controls, including the widget.[^shell-rs]
2. If the op holds a session while it runs, add it to `session_need` (`Some(true)` when it also needs the network first, `Some(false)` otherwise). If a user's stop should cancel it, add it to `interruptible`.[^shell-rs]
3. Add one row to `EXPECTED` in the `control_table` test module: `op | windows | flags`. `every_op_keeps_its_windows_and_flags` compares that table with the arms it reads from the source, so a missing row fails there, not at runtime.[^shell-rs]
4. Call it from `public/` through the window's `send(op, data)`.

Taught flows kept `record` console-only: recording is started and reviewed on the Memory page, and opening it to the widget would have needed its own access rules.

# A voice tool

1. Add the entry and its handler in `tools.rs` `CATALOGUE`. A handler that asks its own confirmation card keeps the entry `irreversible: false`.[^tools-rs]
2. Add the tool to `the_permission_line_is_unchanged` (name, reach, summary) in `tools.rs`.[^tools-rs]
3. Regenerate the golden file: `UPDATE_GOLDEN=1 cargo test --manifest-path src-rust/Cargo.toml the_rendered_formats_match_the_golden_file`, then read the fixture's diff; only your tool should appear.[^golden]
4. Raise the counts: `bidi_tools_wait_for_results_and_opt_into_interrupt_cancellation` in `voice.rs` (`TOOLS.len() + N`) and `realtime_has_a_private_voice_and_typed_functions_without_a_key` in `voice/realtime.rs` (`tools.len()`).[^voice-rs][^realtime-rs]

A tool only a tenant build may show (today `whatsapp_follow_up_list`) is filtered by `offered` in `tools.rs` (`brand::TENANT`), so a plain build's golden file and counts do not change; the `tools.rs` count test counts through `offered`, the voice counts stay plain-build numbers, and the tool's own test checks both brand states.[^tools-rs]

A merge that adds a tool on both sides conflicts in `tools.rs` and the golden file; keep both handlers and regenerate the golden file rather than editing it by hand.

[^shell-rs]: src-rust/src/shell.rs
[^tools-rs]: src-rust/src/tools.rs
[^golden]: src-rust/tests/fixtures/tool-catalogue.json
[^voice-rs]: src-rust/src/voice.rs
[^realtime-rs]: src-rust/src/voice/realtime.rs
