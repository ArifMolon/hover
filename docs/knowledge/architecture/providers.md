---
type: Architecture
title: Execution Providers
description: Execution provider seam and per-provider modules under `src-rust/src/providers/`.
tags: [providers, execution, llm]
status: stable
generated: { by: "antigravity/gemini-helium", at: "2026-12-20T02:45:04Z" }
sources:
  - id: execution-rs
    resource: ../../../src-rust/src/providers/execution.rs
    title: Execution provider seam
  - id: providers-rs
    resource: ../../../src-rust/src/providers.rs
    title: Provider module aggregator
---

`src-rust/src/providers/execution.rs` defines the execution provider seam.[^execution-rs] Each provider module owns its label, credential, readiness message, model setting, generate call, and model listing; callers select a provider once via `of`.[^execution-rs]

# Modules

Under `src-rust/src/providers/`, the provider modules are:[^execution-rs]

- `anthropic.rs`
- `claude.rs`
- `codex.rs`
- `compatible.rs`
- `gemini.rs`
- `local.rs`
- `openai.rs`

`Call<'a>` carries the HTTP client, `Keys`, `Prefs`, already-redacted prompt text, optional image, and `structured` flag; `Menu` supplies the UI label, short fallback name, and description for each execution choice.[^execution-rs] See [Overview](overview.md) for the `Prefs` compatibility rule when adding or changing model settings.

[^execution-rs]: src-rust/src/providers/execution.rs — seam documentation, `Call<'a>`, `Menu`, and provider imports.
[^providers-rs]: src-rust/src/providers.rs — module declarations for the provider adapters.
