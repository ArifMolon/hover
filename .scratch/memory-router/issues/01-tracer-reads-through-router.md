# 01: Tracer bullet: reads go through the router, eval runs

**What to build:** A memory read, spoken or typed or inside a run, is routed by a new pure router (rules first) to its owner and read from that source; the trace names owner, op and "rule"/"model"; the 60-row eval runs offline in `cargo test` and prints its table (thresholds asserted only from ticket 06 on; here it must run and print).

**Blocked by:** None (can start immediately)

**Owner:** agent

**Status:** ready-for-agent

Spec stories: 1, 2, 3, 4, 24, 25, 26, 29, 30, 31, 34.

- [ ] Router module: `Route`, `Owner`, `Op`, `By`, `Verdict`, `Context`, `Classifier` trait, `rules`, `policy`, `decide`, `lang`, as in the program design; policy turns knowledge+write and notes+delete/append/folder into refuse.
- [ ] Core rule families for reads: named owner cues (Honcho, Obsidian/vault/notlarım, glossary/lesson/bundle/bu projede, workflow/yaptın/session) and not-memory; text folded (ı/İ → i) as the notes source folds.
- [ ] Actor `handle_memory` for reads: calls the existing seam for the decided owner; returns `{message?, matches, route:{owner, op, by}}`.
- [ ] Voice `recall_memory` goes through the actor; `source` is a hint a rule can override; the `route` key is removed before the model sees the result and sent as a `memory_route` event. Tool catalogue golden updated.
- [ ] Run path: preview and job use the router's rules instead of `memory_command`; route names stay `memory.recall`/`memory.save`; trace gets a `memory` note "owner · op · local rule <name>".
- [ ] MCP still cannot reach memory (existing refusal kept, test).
- [ ] Spoken read results never name the source (test on the spoken summary).
- [ ] Eval fixture with the 60 rows (owner, op as decided, row 9 per Assumptions: reads Honcho and Notes, source not spoken) and an eval test with a counting mock classifier that prints owner/op/by per row.
- [ ] Existing routing evals and memory contract test still pass; `scripts/check.sh` green.
