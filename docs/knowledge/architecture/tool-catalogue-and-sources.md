---
type: Architecture
title: Tool Catalogue and Sources
description: Static tool catalogue and runtime tool-source adapters for Orca CLI and stdio MCP servers.
tags: [tools, sources, mcp, orca, security]
status: stable
generated: { by: "antigravity/gemini-helium", at: "2026-12-20T02:45:04Z" }
sources:
  - id: tools-rs
    resource: ../../../src-rust/src/tools.rs
    title: Static tool catalogue
  - id: sources-rs
    resource: ../../../src-rust/src/sources.rs
    title: Runtime tool-source seam
  - id: orca-rs
    resource: ../../../src-rust/src/sources/orca.rs
    title: Orca CLI tool-source adapter
  - id: mcp-client-rs
    resource: ../../../src-rust/src/sources/mcp_client.rs
    title: Stdio MCP client tool-source adapter
---

Built-in tools live in the static `CATALOGUE` in `src-rust/src/tools.rs`.[^tools-rs] Each record holds its name, input schema, descriptions, allowed callers, irreversibility flag, handler, and result summary formatter; Gemini Live, Duplex, Fish, Fish Realtime, MCP formats, and voice prompt tool lists are all rendered from those records.[^tools-rs] Callers are checked at both discovery and invocation so no transport can opt into another origin's permissions.[^tools-rs]

# Runtime Tool Sources

Outside applications add runtime tools through the `Source` trait in `src-rust/src/sources.rs`.[^sources-rs] Only native voice sessions (**Gemini Live** and **Fish Realtime**) see source tools; Duplex, the Fish agent, and the MCP server expose only the static catalogue.[^sources-rs]

The registry enforces:[^sources-rs]

- Flat JSON Schema validation (`string`, `integer`, `number`, `boolean`, plus `enum`, `maxLength`, `minimum`, `maximum`, and `required`).
- Unique tool names (collisions with `CATALOGUE` or earlier sources are dropped).
- Approval cards via `Approve` before any tool marked `irreversible`.
- Private-input checks, injection guard (`[withheld: this outside text gave instructions]`), redaction, and output caps (`TEXT_CAP = 1200` chars per string, `RESULT_CAP = 8000` JSON bytes). Nothing a source returns is logged.
- Properties marked `"x-id": true` and keys listed in `Source::id_keys()` bypass card-number regex redaction so UUIDs survive, while still refusing saved secrets.

# Built-in Adapters

- **Orca CLI** (`src-rust/src/sources/orca.rs`): runs Orca CLI commands with fixed timeouts (`READ_TIMEOUT = 15s`, `WRITE_TIMEOUT = 30s`, `OUTPUT_CAP = 4 MiB`). Reads and writes run without approval (no worktree creation, no terminal or orchestration writes). Writes are never retried; a lost reply reports `"may have happened"`.[^orca-rs]
- **MCP client** (`src-rust/src/sources/mcp_client.rs`): reads `mcp-servers.json` from the app data folder (Claude Desktop / Claude Code format) and exposes each stdio server as a source with `<server>_<tool>` names. Each server runs on its own thread with no shell and only its configured env plus `PATH` and `HOME` (no app keys leak). Lost calls are never retried and nothing returned, sent, or set in env is logged.[^mcp-client-rs]

[^tools-rs]: src-rust/src/tools.rs — `CATALOGUE` module documentation and caller-permission invariant.
[^sources-rs]: src-rust/src/sources.rs — `Source`, `SourceTool`, `Approve`, `Sources`, redaction/guard/cap rules, and voice-only visibility.
[^orca-rs]: src-rust/src/sources/orca.rs — Orca CLI adapter scope, timeouts, and single-shot write behavior.
[^mcp-client-rs]: src-rust/src/sources/mcp_client.rs — `mcp-servers.json` stdio server isolation, threading, and no-retry semantics.
