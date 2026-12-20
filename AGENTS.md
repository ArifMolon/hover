# AGENTS.md

Sohi is Semroi's AI agent, built on a fork of promptadvisers/hover (Tauri 2 + Rust; binary `reflexdesk`). The upstream name Hover and the identifiers `reflexdesk` / `HOVER_*` stay in code; only the visible face is Sohi.

## Layout
- `src-rust/`: Rust core (engine, shell, voice, providers, tools, platform adapters, MCP bridge).
- `public/`: vanilla JS interface, bundled by `scripts/build.mjs`.
- `browser-guard/`: optional Chromium extension.
- `GLOSSARY.md`: domain language. Use its terms.

## Checks (run all before you say done)
- `scripts/check.sh [log]`: build, npm tests, UI audit, fmt, clippy, cargo tests (also with `HOVER_BRAND=Sohi`, and under a fresh `HOME` with a canary MCP server). Exit 0 means all passed; the log ends with one `EXIT` line per command.
- `npm run check:claims` when README or docs claims change.

## Rules
- Integration branch is `main`; task branches start from it and merge back. Never push unless asked.
- Upstream fixes are cherry-picked by hand: keep file moves and renames to what the task needs.
- Do not touch the seams that already work: `DesktopDriver`, `Brain`, `endpoint.rs` `Target`/`Protocol`, `guard::judge`, `Interlock`, voice `permit`/`schedule`.
- `Prefs` uses `deny_unknown_fields` and a file that fails to load resets every setting: any change to its fields needs a migration and a test for an old file.
- Conventional Commits, imperative, subject at most 50 characters.
- Working notes go in `my-docs/` (not tracked).
