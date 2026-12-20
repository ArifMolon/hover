# Status: memory router
- Step 1 Product: done 2026-12-20 (01-product.md, grill.md)
- Step 2 Architecture: done 2026-12-20 (spec: .scratch/memory-router/spec.md)
- Step 3 Program Design: done 2026-12-20 (03-program-design.md)
- Step 4 Slices: done 2026-12-20 (tickets: .scratch/memory-router/issues/01..08)
## Slices
- [x] 01 tracer bullet: reads go through the router, eval runs
- [ ] 02 writes to owner with local fallback (blocked by 01)
- [ ] 03 Honcho read-write (blocked by 02)
- [ ] 04 Obsidian new notes in Sohi folder (blocked by 02)
- [ ] 05 classifier chain (blocked by 01)
- [ ] 06 rules full coverage, thresholds (blocked by 01)
- [ ] 07 forget with card (blocked by 03, 06)
- [ ] 08 row 60, voice receipt, docs (blocked by 03, 06)
## Waits on Arif
## Assumptions
- No `documents` (PDF) source: Arif cancelled the PDF work (my-docs/grills/sohi-pdf-reader.md).
- The 10 ambiguous eval rows are settled (my-docs/grills/memory-router-amb.md); the eval set is my-docs/research/memory-router-eval.md.
- No Claude Security scan at Close (Arif: "hayır").
- Row 9: Sohi does not say which source answered (q3 C overrides the AMB label); only the trace names it.
## Notes for a fresh session
- Today the main model picks the source through `recall_memory`'s `source` argument; every write goes to the local store (`Sources.write = None`). Honcho, Obsidian and OKF are read only in code.
- OKF bundle exists since 9524fe2: the router must update docs/knowledge/memory-sources.md (and tool-catalogue-and-sources.md if tools change) and run okf-validate.sh on docs/knowledge and docs/lessons. Close runs `ask-jev stale` against these.
- Seams (router+actor, MemorySource, classifier trait) chosen without asking Arif: the grilling is the approval.
- matt-codebase-design / matt-domain-modeling not run as separate skills: a Plan agent (Opus) read the code and proposed the deep modules; GLOSSARY terms (owner, router) are added in the docs slice.
- docs/agents/issue-tracker.md was missing: copied the local template; spec and tickets live in .scratch/memory-router/ (tracked).
- Out-of-data rows: 52 routes to local with no data yet; 51 (delete workflow) confirms, then says not supported yet.
