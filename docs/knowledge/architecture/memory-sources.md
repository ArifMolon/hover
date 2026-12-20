---
type: Architecture
title: Memory Sources
description: Memory seam combining the local SQLite store with read-only project knowledge (OKF), Obsidian notes, and Honcho.
tags: [memory, okf, obsidian, honcho, seam]
status: stable
generated: { by: "antigravity/gemini-helium", at: "2026-12-20T02:45:04Z" }
sources:
  - id: memory-rs
    resource: ../../../src-rust/src/memory.rs
    title: Memory source seam
  - id: bound-rs
    resource: ../../../src-rust/src/memory/bound.rs
    title: Bound folder config and scanner
  - id: local-rs
    resource: ../../../src-rust/src/memory/local.rs
    title: Local SQLite memory adapter
  - id: okf-rs
    resource: ../../../src-rust/src/memory/okf.rs
    title: Project knowledge (OKF) adapter
  - id: obsidian-rs
    resource: ../../../src-rust/src/memory/obsidian.rs
    title: Obsidian notes adapter
  - id: honcho-rs
    resource: ../../../src-rust/src/memory/honcho.rs
    title: Honcho memory adapter
---

`src-rust/src/memory.rs` defines the `MemorySource` seam: recall queries every enabled source (or one named source), while writes go to a single `ReadWrite` source (the local store by default).[^memory-rs]

`SOURCE_NAMES` lists the four recall source names: `local`, `knowledge`, `notes`, and `honcho`.[^memory-rs]

# Seam Safeguards

- Outside sources run with a `SOURCE_LIMIT` of `2s`, `BODY_CHARS = 1200`, and `ID_CHARS = 200`.[^memory-rs]
- An outside source that fails, times out, or returns guarded text is omitted so it cannot break local recall.[^memory-rs]
- Outside hits are marked `read_only: true` when serialized.[^memory-rs]
- Only the app's own data folder enables bound outside sources (`Sources::for_dir`); tests and other folders bind none, and an isolated profile disables default folders and default Honcho.[^memory-rs]

# Configuration and Scanning

`src-rust/src/memory/bound.rs` loads `memory-sources.json` from the data folder (`deny_unknown_fields`).[^bound-rs] When missing in a non-isolated build, defaults are `~/Projects` and `~/Documents/R&D` for folders and `http://localhost:8000` (workspace `hermes`, peer `arif`) for Honcho.[^bound-rs]

The scanner skips symbolic links, hidden folders, `node_modules`, `target`, `dist`, `build`, excluded paths, and linked git worktrees (`.git` file whose `gitdir:` contains `.git/worktrees/`), while keeping git submodules (`.git/modules/`).[^bound-rs] Finished scans refresh at most once per `60s`.[^bound-rs]

# Adapters

- **`local`** (`src-rust/src/memory/local.rs`): `ReadWrite` adapter over Sohi's own SQLite store with optional embeddings.[^local-rs]
- **`knowledge`** (`src-rust/src/memory/okf.rs`): read-only adapter over OKF bundles (`docs/knowledge/` containing `index.md`) under bound folders; caps at `400` files/bundle, `256 KiB`/file, depth `4`, returning up to `5` hits.[^okf-rs]
- **`notes`** (`src-rust/src/memory/obsidian.rs`): read-only adapter reading Obsidian vaults directly from disk; matches title, frontmatter `tags`/`aliases`, and body; caps at `2000` files/vault, `256 KiB`/file, depth `10`, returning up to `5` hits.[^obsidian-rs]
- **`honcho`** (`src-rust/src/memory/honcho.rs`): read-only HTTP adapter (`1500 ms` recall timeout, up to `5` hits) that also fetches a background peer card (`CARD_LIMIT = 5s`, refreshed every `600s`, capped at `PROFILE_CHARS = 400`) used as the session profile summary.[^honcho-rs]

[^memory-rs]: src-rust/src/memory.rs — `SOURCE_NAMES`, `MemorySource`, `Sources::for_dir`, `SOURCE_LIMIT`, and outside-source isolation.
[^bound-rs]: src-rust/src/memory/bound.rs — `memory-sources.json` schema, defaults, `SKIPPED`, `FRESH`, and `worktree()` filter.
[^local-rs]: src-rust/src/memory/local.rs — `Local` `ReadWrite` adapter over `Store`.
[^okf-rs]: src-rust/src/memory/okf.rs — `knowledge` adapter limits and matching behavior.
[^obsidian-rs]: src-rust/src/memory/obsidian.rs — `notes` adapter limits and matching behavior.
[^honcho-rs]: src-rust/src/memory/honcho.rs — `honcho` adapter timeouts and background profile card.
