# 03 Remote MCP source over Streamable HTTP with OAuth
Status: ready-for-agent (live sign-in waits on grill-auth a1, a2)
Blocked by: 01
Spec stories: 14, 19, 20

## What
A Source adapter beside the stdio client, built from tenant settings `sources` (kind http-mcp). OAuth 2.1: discovery, dynamic client registration, PKCE, loopback redirect; tokens per source in the credential store. The same Source rules as the stdio client: prefix, flat schema, guard, redaction, caps, no resend, nothing logged. A 401 sets status NeedsSignIn and the console offers Sign in.

## Acceptance
- [ ] tests/mcp_http.rs with a fake server: prefixed tools, read-only call without card, write tool asks, 401 → sign in, lost call not resent, output guarded and capped.
- [ ] Live: Arif signs in to mcp.myradental.co.uk from Myra Agent and `panel_sureye_uyma` matches the panel (only after a1).
- [ ] tool-catalogue-and-sources knowledge concept updated.
