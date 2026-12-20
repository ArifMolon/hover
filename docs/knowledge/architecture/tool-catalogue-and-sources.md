---
type: Architecture
title: Tool Catalogue and Sources
description: Static tool catalogue and runtime tool-source adapters for Orca CLI, stdio MCP servers and the tenant's remote (Streamable HTTP, OAuth) MCP servers.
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
  - id: mcp-http-rs
    resource: ../../../src-rust/src/sources/mcp_http.rs
    title: Remote MCP (Streamable HTTP + OAuth) tool-source adapter
  - id: engine-rs
    resource: ../../../src-rust/src/engine.rs
    title: Typed answer lane and its read-only source call
  - id: shell-rs
    resource: ../../../src-rust/src/shell.rs
    title: Tenant source wiring and the tenant_sign_in control
---

Built-in tools live in the static `CATALOGUE` in `src-rust/src/tools.rs`.[^tools-rs] Each record holds its name, input schema, descriptions, allowed callers, irreversibility flag, handler, and result summary formatter; Gemini Live, Duplex, Fish, Fish Realtime, MCP formats, and voice prompt tool lists are all rendered from those records.[^tools-rs] Callers are checked at both discovery and invocation so no transport can opt into another origin's permissions.[^tools-rs] `whatsapp_follow_up_list` (WhatsApp mode C, `Kind::Messages`: a list of `{chat, text}`) is a native voice tool with no MCP face and no client (Fish, Duplex, bridge) form; it is declared to voice models, shown in the interface and dispatched only in a tenant build (`offered`; elsewhere a call gets "Unknown local tool"), and a call refuses unless the tenant allows mode C. It starts the list as its own run and returns once the list's card is shown.[^tools-rs]

# Runtime Tool Sources

Outside applications add runtime tools through the `Source` trait in `src-rust/src/sources.rs`.[^sources-rs] Native voice sessions (**Gemini Live** and **Fish Realtime**) see every source tool. In a tenant build (`Runtime::tenant()` is set), typed chat sees only the read-only ones (`Sources::read_only_tools`); plain Sohi's typed answer is one plain model call, as before. In the answer lane the model may pick one, `Sources::call` runs it with the same checks, and its cleaned result is evidence for the answer. One call per request; a tool the model names that was not offered (exact name, case included) is not run, and a write never runs from typed chat (the run holds the lock a review card needs). With no read-only tools the answer lane asks the model exactly as before. The tools come from `sources::ready()`, so a typed request never waits for discovery; a source not found yet is not offered that time. When the read does not work, the answer is still asked, its prompt says "<tool> could not be read; do not state any lead or panel data.", and a fixed note goes under the answer: "Sign in to <source> again from the tenant row in settings." for an expired sign-in (`sign_in: true`); "Could not read <tool>: <why>." for a failed call, where <why> is one of the registry's own check refusals ("Unsupported tool option", "Private input blocked", ...), "it refused" (an error result), "it did not answer" (any other error: transport, I/O, process) or "not sure it answered. It was not asked again" (`done: "unknown"`); "I could not check <source> just now." when the model's pick is unusable. Text a source, its transport or its process made never reaches the reply, a prompt or the log. A result counts as a failure only in the adapters' marker shape (an object of `error`/`sign_in`/`done`/`declined`/`message`/`untrusted` with a message), so a data field named `done` stays data.[^engine-rs]

Typed source calls are not behind the tenant's `patient_text` gate. That gate withholds WhatsApp Web and Kommo chat panes, and Kommo is never a source. The panel's own MCP rule (spec story 19) keeps patient names and message text out of its tool answers, so gating would only remove the panel tools while `patient_text` is off, which is the pilot default.[^engine-rs] Duplex, the Fish agent, and the MCP server expose only the static catalogue.[^sources-rs]

The registry enforces:[^sources-rs]

- Flat JSON Schema validation (`string`, `integer`, `number`, `boolean`, plus `enum`, `maxLength`, `minimum`, `maximum`, and `required`).
- Unique tool names (collisions with `CATALOGUE` or earlier sources are dropped).
- Approval cards via `Approve` before any tool marked `irreversible`.
- Private-input checks, injection guard (`[withheld: this outside text gave instructions]`), redaction, and output caps (`TEXT_CAP = 1200` chars per string, `RESULT_CAP = 8000` JSON bytes). Nothing a source returns is logged.
- Properties marked `"x-id": true` and keys listed in `Source::id_keys()` bypass card-number regex redaction so UUIDs survive, while still refusing saved secrets.

`SourceTool::read_only` is true only when the source says so (MCP `annotations.readOnlyHint`); unsaid is false. `irreversible` stays the approval rule: a stdio MCP tool asks unless it says `readOnlyHint: true` or `destructiveHint: false`; a remote MCP tool asks unless it says `readOnlyHint: true`.[^sources-rs][^mcp-http-rs]

The registry is local sources (Orca, `mcp-servers.json`) found once, plus the tenant's remote sources. `sources::use_remote` publishes local + remote as the registry `installed()` and `ready()` return; each publish leaks the previous registry (a voice session may still hold it), so it happens only at start, after a tenant settings refresh (every 15 minutes) that changed a source or a sign-in state, and after a sign-in (also a failed one). Publishes run one at a time, so a slow refresh never publishes over a newer sign-in. The registry keeps each shown tool by source and name and looks it up in the source's current list on every use, so a source that lists again never makes it resolve a stale index.[^sources-rs][^shell-rs]

# Built-in Adapters

- **Orca CLI** (`src-rust/src/sources/orca.rs`): runs Orca CLI commands with fixed timeouts (`READ_TIMEOUT = 15s`, `WRITE_TIMEOUT = 30s`, `OUTPUT_CAP = 4 MiB`). Reads and writes run without approval (no worktree creation, no terminal or orchestration writes). Writes are never retried; a lost reply reports `"may have happened"`.[^orca-rs]
- **Remote MCP** (`src-rust/src/sources/mcp_http.rs`): one source per tenant settings `sources` entry of kind `http-mcp`, tools named `<source>_<tool>` (e.g. `panel_leads`) with the stdio client's flat-schema, cap, dedupe and card rules. JSON-RPC by POST (Streamable HTTP), answered as JSON or `text/event-stream`; `Mcp-Session-Id` kept; a 404 in a session drops it, and a listing or a read-only tool call is sent once more in a new session (the server ran nothing); a write is not sent again, in case a server that does not follow the spec ran it. One reopen and one token refresh are allowed per request, so an ended session and an expired token together still answer. Sign-in is OAuth 2.1: RFC 9728 protected-resource metadata (from the 401's `resource_metadata`, else well-known; its `resource` must hold the server URL, the panel names its host root), RFC 8414 server metadata (same issuer, PKCE S256 required), RFC 7591 registration of a public client for the loopback redirect `http://127.0.0.1:<random port>/callback`, browser opened via the platform `open_url`. Every sign-in address (metadata, issuer, authorize, token, registration) must be https; plain http to 127.0.0.1 only when a test calls `allow_loopback_http`, which has no effect in a release build. The 401's `resource_metadata` must share the server's origin, and the resource id must hold the server path on a segment boundary. Server metadata is tried at RFC 8414, OIDC path-inserted, then OIDC appended. Tokens go to the OS credential store, service `<tenant>-mcp-<source>`, account the server's origin, and are used only for that origin; memory is written first, so a credential store error keeps them for the run (memory only in an isolated profile). A 401 is refreshed once and resent (the server ran nothing); parallel 401s share one refresh behind a lock. If the refresh fails the source is `NeedsSignIn` and the model is told to ask the user to sign in, never an empty answer. A 3xx (redirects are not followed) is not run: off the server's origin it means sign-in, else `Not done`. One deadline covers send and answer (default call 50 s, under the shared client's 55 s). Event streams are read event by event (each chunk searched once), each event capped at 1 MiB; an oversized answer is refused, not waited on. The tool list is capped at 500 across pages and replaced at each good listing (so a new sign-in re-lists); a second sign-in while one runs is refused. A call sent whose answer is lost is reported `"done":"unknown"` and never resent. No token, argument or answer is logged.[^mcp-http-rs] The shell builds these sources from `Tenant::current().sources` after each admin refresh (the first one runs before any source connects, so a slow source never holds back a switch-off), keeping a source whose name and URL did not change; the console's tenant row shows each source's sign-in state and a Sign in button (control `tenant_sign_in`, console only, interruptible).[^shell-rs]
- **MCP client** (`src-rust/src/sources/mcp_client.rs`): reads `mcp-servers.json` from the app data folder (Claude Desktop / Claude Code format) and exposes each stdio server as a source with `<server>_<tool>` names. Each server runs on its own thread with no shell and only its configured env plus `PATH` and `HOME` (no app keys leak). Lost calls are never retried and nothing returned, sent, or set in env is logged.[^mcp-client-rs]

[^tools-rs]: src-rust/src/tools.rs — `CATALOGUE` module documentation and caller-permission invariant.
[^sources-rs]: src-rust/src/sources.rs — `Source`, `SourceTool`, `Approve`, `Sources`, redaction/guard/cap rules, `read_only_tools`, and who sees source tools.
[^orca-rs]: src-rust/src/sources/orca.rs — Orca CLI adapter scope, timeouts, and single-shot write behavior.
[^mcp-client-rs]: src-rust/src/sources/mcp_client.rs — `mcp-servers.json` stdio server isolation, threading, and no-retry semantics.
[^mcp-http-rs]: src-rust/src/sources/mcp_http.rs — `HttpMcp`, `AuthStatus`, `Vault`, OAuth discovery/registration/PKCE/loopback, 401 and lost-call rules; tests in src-rust/tests/mcp_http.rs.
[^engine-rs]: src-rust/src/engine.rs — `Run::source_evidence` in the answer lane, offer text `workflow::source_tool_offer`; tests in src-rust/tests/typed_sources.rs.
[^shell-rs]: src-rust/src/shell.rs — `publish_remote`, `tenant_status`, and the `tenant_sign_in` control.
