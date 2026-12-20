# Coding standards

Read during review. Each rule is a judgement call no check can make; mechanical rules live in `scripts/check.sh` and `.githooks/`.

## Remote calls

- A retry says, in a comment, why the server ran nothing the first time (a 401 before the call ran, a 404 for an ended MCP session). Without that reason, report `done: "unknown"` instead of retrying.
- A write is never sent twice. Only a listing or a read-only call may be resent, even when the error says the server ran nothing: a server that does not follow the spec may have run it.

## Fail-closed fallbacks

- A fallback separates "access was taken away" from "could not ask". Revocation (the admin's 401 for an unknown token) drops to safe defaults and deletes the cache. A network error, a 5xx, a 403 from a proxy or a bad document keeps the last good settings.
