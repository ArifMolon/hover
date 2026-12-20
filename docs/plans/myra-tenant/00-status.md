# Status: Sohi Myra Dental release (Myra Agent)
- Step 1 Product: done 2026-12-20 (01-product.md, grill.md; grill session ~/.grill-with-ui/sessions/Users-mimr-Projects-Repos-hover/20261220-061734)
- Step 2 Architecture: done 2026-12-20 (spec: .scratch/myra-tenant/spec.md)
- Step 3 Program Design: done 2026-12-20 (03-program-design.md)
- Step 4 Slices: done 2026-12-20 (tickets: .scratch/myra-tenant/issues/01..10)
## Slices
- [ ] 01 tracer bullet: Myra pack builds, own data folder, tenant settings from a fixture admin, status row
- [ ] 02 permissions + patient-text gate (blocked by 01)
- [ ] 03 HTTP MCP source with OAuth (blocked by 01; live sign-in waits on a1, a2)
- [ ] 04 typed chat uses read-only source tools (blocked by 03; coordinate with sohi-orchestration)
- [ ] 05 Kommo work with a card per change (blocked by 02)
- [ ] 06 WhatsApp modes A and B (blocked by 02)
- [ ] 07 WhatsApp mode C list grant + daily cap (blocked by 06)
- [ ] 08 Semroi admin v1 (waits on a3)
- [ ] 09 panel consultant MCP grant, myra-panel (waits on a4)
- [ ] 10 pilot metric script
## Waits on Arif
- Auth/production questions a1-a4 (panel MCP login, allow list, admin hosting, consultant grant): http://127.0.0.1:62280/ (session ~/.grill-with-ui/sessions/Users-mimr-Projects-Repos-hover/20261220-064035)
- Written consent from Erdem hoca and a model contract in Myra's name before real patient text reaches the model (q11 B); KVKK expert before going live to all.
- Who at the clinic is on a Mac (pilot users).
## Assumptions
- q3 text "ve B birlikte" read as A and B together.
- Mode C limits: daily cap = panel win-back quota per consultant (default 15), human-paced random gaps, personal message in each patient's own chat, admin permission.
- Bundle identifier `com.semroi.myra-agent`; pack `packs/myra`; tenant id `myra-dental`; icon from myra-panel `myra-molar-night.svg`.
- Tenant packs get their own data folder `ReflexDesk-<tenant>`; the default and Sohi packs keep `ReflexDesk` (no Prefs migration).
- Tenant settings never live in Prefs; a separate cached document.
- The model key stays out of the admin: Semroi enters Myra's key at install.
- The installation proves itself with a tenant token in the credential store.
- Myra Agent never calls the Kommo API (q5 A + Kommo limits).
- No Claude Security scan at Close (q14 B).
- matt-codebase-design, matt-domain-modeling and matt-to-tickets were not run as separate skills; seams and tickets were written directly from the grilling, the Explore report and the code (context budget).
## Notes for a fresh session
- Worktree /Users/mimr/orca/workspaces/hover/sohi-myra, branch ArifMolon/sohi-myra (claim held by hover · sohi-myra-tenant).
- How Sohi acts in pages: Accessibility + synthetic events only, guard confirms every Type/Enter, source tools reach only native voice; stdio MCP only (Explore report summarised in spec Implementation Decisions).
- Taught flows: branch feat/taught-flows (worktree sohi-record), not merged.
- Lead Journey panel revision: myra-ai docs/plans/panel-lead-journey/ (another session).
