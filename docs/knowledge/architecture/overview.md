---
type: Architecture
title: Sohi Architecture Overview
description: Sohi fork layout, visible brand versus internal identifiers, preserved seams, and `Prefs` compatibility rules.
tags: [architecture, seams, prefs, hover]
status: stable
generated: { by: "antigravity/gemini-helium", at: "2026-12-20T02:45:04Z" }
sources:
  - id: agents-md
    resource: ../../../AGENTS.md
    title: Repository rules and layout
  - id: glossary-md
    resource: ../../../GLOSSARY.md
    title: Sohi domain glossary
  - id: settings-rs
    resource: ../../../src-rust/src/settings.rs
    title: Settings and Prefs struct
---

Sohi is Semroi's desktop AI agent, built on a fork of `promptadvisers/hover` using Tauri 2 and Rust (binary `reflexdesk`).[^agents-md] The upstream name Hover and the identifiers `reflexdesk` and `HOVER_*` remain in code; only the user-visible face is branded as Sohi.[^agents-md][^glossary-md]

# Layout

- `src-rust/`: Rust core covering engine, shell, voice, [providers](providers.md), [tools and sources](tool-catalogue-and-sources.md), [memory](memory-sources.md), platform adapters, and the MCP bridge.[^agents-md]
- `public/`: vanilla JS interface, bundled by `scripts/build.mjs`.[^agents-md]
- `browser-guard/`: optional Chromium extension.[^agents-md]
- `packs/`: build-time [brand packs](brand-packs.md).
- `GLOSSARY.md`: domain vocabulary (`seam`, `adapter`, `tool kaynağı`, `hafıza kaynağı`, `müşteri paketi`, `tenant`, `öğretilen akış`, etc.).[^glossary-md]

# Preserved Seams and Rules

Upstream fixes are cherry-picked by hand, so file moves and renames stay minimal.[^agents-md] Do not alter the working seams: `DesktopDriver`, `Brain`, `endpoint.rs` `Target`/`Protocol`, `guard::judge`, `Interlock`, and voice `permit`/`schedule`.[^agents-md]

`Prefs` in `src-rust/src/settings.rs` uses `deny_unknown_fields`, and a file that fails to load resets every setting.[^agents-md][^settings-rs] Any change to `Prefs` fields requires a migration and a test loading an older settings file.[^agents-md]

[^agents-md]: AGENTS.md — repo layout, preserved seams, `Prefs` rule, and upstream cherry-pick rule.
[^glossary-md]: GLOSSARY.md — Sohi and Hover naming and architecture vocabulary.
[^settings-rs]: src-rust/src/settings.rs — `pub struct Prefs` definition (line 309).
