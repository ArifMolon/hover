# Status: taught flows (Record)

- Branch / worktree: `feat/taught-flows` (Orca worktree `sohi-record`, based on `main` @ `9524fe2`)
- Design decisions: [grill.md](grill.md) (grill session `20261220-055525`, finished 2026-12-20)
- Parallel session coordination: `sohi-orchestration` (`99be3d11-14ab-4c46-89d7-b0f5a404b536`) is working on Memory Router (`docs/plans/memory-router/`).

## Slices
- [x] Slice 1: `src-rust/src/taught_flow.rs` (domain model, session state machine, flat schema validation, `Redactor` event guard) + `src-rust/src/store.rs` separate tables (`taught_flows`, `activities`, `recording_sessions`) + tests
- [x] Slice 2: macOS listen-only event capture (`src-rust/native/desktop.m` + `src-rust/src/platform/{mod,macos,windows,unsupported}.rs`) — keeps `DesktopDriver` and `rd_listen` takeover untouched
- [x] Slice 3: Activity segmenter & review draft (`providers::execution::of`, optional timestamped STT transcript joiner, CLI/MCP tool candidate matcher) + tests
- [x] Slice 4: Runtime executor (`mechanical` AX lookup + `Interlock` + `Approve` + per-activity `stale` mark; `decision` narrow context + tool calls; `inputs`/`outputs` binding) + tests
- [x] Slice 5 (console ops, Memory page section, `run_taught_flow` voice tool; floating REC bar deferred): Minimal `shell.rs` / `tools.rs` / `engine.rs` wiring + `public/` (`Taught flows` section, review card, `Run` form, draggable floating `REC` mini bar)
- [ ] Slice 6: `scripts/check.sh`, `docs/knowledge/` update if needed, merge coordination with `sohi-orchestration`

## Boundaries (do not touch)
- `src-rust/src/memory.rs`, `src-rust/src/memory/*`, `src-rust/src/decision.rs`, `src-rust/tests/memory.rs`, `docs/knowledge/architecture/memory-sources.md` (Memory Router)
- Guarded seams: `DesktopDriver`, `Brain`, `endpoint.rs` `Target`/`Protocol`, `guard::judge`, `Interlock`, voice `permit`/`schedule`
- `Prefs` (`deny_unknown_fields`) and existing `workflows` / `workflow_repetitions` tables

## Open (v1 gaps)
- No STT source for narration (q3); `record` op accepts transcript lines.
- Floating `REC` bar and global shortcut (q4): controls live on the console Memory page; the widget window has its own op gate.
- Controls matched by AX role + title only; identifier-only steps go stale.
- Live test on a real Sohi.app with Accessibility + Input Monitoring: not done.
