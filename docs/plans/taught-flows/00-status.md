# Status: taught flows (Record)

- Branch / worktree: `feat/taught-flows` (Orca worktree `sohi-record`, based on `main` @ `9524fe2`), merged to `main` as `d875f5d`; branch and worktree removed
- Design decisions: [grill.md](grill.md) (grill session `20261220-055525`, finished 2026-12-20)
- Parallel session coordination: `sohi-orchestration` (`99be3d11-14ab-4c46-89d7-b0f5a404b536`) is working on Memory Router (`docs/plans/memory-router/`).

## Slices
- [x] Slice 1: `src-rust/src/taught_flow.rs` (domain model, session state machine, flat schema validation, `Redactor` event guard) + `src-rust/src/store.rs` separate tables (`taught_flows`, `activities`, `recording_sessions`) + tests
- [x] Slice 2: macOS listen-only event capture (`src-rust/native/desktop.m` + `src-rust/src/platform/{mod,macos}.rs`; non-macOS builds get stubs in `platform/mod.rs`) — keeps `DesktopDriver` and `rd_listen` takeover untouched
- [x] Slice 3: Activity segmenter & review draft (`providers::execution::of`, optional timestamped STT transcript joiner, CLI/MCP tool candidate matcher) + tests
- [x] Slice 4: Runtime executor (`mechanical` AX lookup + `Interlock` + `Approve` + per-activity `stale` mark; `decision` narrow context + tool calls; `inputs`/`outputs` binding) + tests
- [x] Slice 5 (console ops, Memory page section, `run_taught_flow` voice tool): Minimal `shell.rs` / `tools.rs` / `engine.rs` wiring + `public/` (`Taught flows` section, review card with per-step `irreversible` toggles, `Run` form). The floating `REC` bar was not built
- [x] Review r1 fixes (B1, B2, S1-S10, S13-S15, N2-N4, N8): see `my-docs/reports/taught-flows-fix1.md`
- [x] Review r2 fixes (R2-1, R2-2) and the follow-up review's app check in `perform`
- [x] Slice 6: merged to `main` (`d875f5d`) after Memory Router; `check.sh` on `main`; retro applied (shared lock-checking test approver, `public/taught-flows.js` helper tests, op/voice-tool checklist, user guide `docs/knowledge/guides/teach-sohi-a-flow.md`)

## Boundaries (do not touch)
- `src-rust/src/memory.rs`, `src-rust/src/memory/*`, `src-rust/src/decision.rs`, `src-rust/tests/memory.rs`, `docs/knowledge/architecture/memory-sources.md` (Memory Router)
- Guarded seams: `DesktopDriver`, `Brain`, `endpoint.rs` `Target`/`Protocol`, `guard::judge`, `Interlock`, voice `permit`/`schedule`
- `Prefs` (`deny_unknown_fields`) and existing `workflows` / `workflow_repetitions` tables

## Open (v1 gaps)
- No STT source for narration (q3); `record` op accepts transcript lines.
- No floating `REC` bar or global shortcut (q4): controls live on the console Memory page; the widget window has its own op gate.
- Controls matched by AX role + title only; identifier-only steps go stale.
- Typed text is captured only on Return or Tab; app and window change events are not emitted (review S16).
- A missed control marks the activity stale and nothing clears it (review S12).
- Live test on a real Sohi.app with Accessibility + Input Monitoring: not done; planned with Arif on 2026-12-21, Sohi explaining the feature from the user guide. Claude Security scan of the diff: declined for now (grill `taught-flows-close` q2). This includes the confirmation card for a voice-started flow while a run is active (review S11) and the native tap changes of the r1 fixes.
