# Status: Sohi Myra Dental release (Myra Agent)
- Step 1 Product: done 2026-12-20 (01-product.md, grill.md; grill session ~/.grill-with-ui/sessions/Users-mimr-Projects-Repos-hover/20261220-061734)
- Step 2 Architecture: done 2026-12-20 (spec: .scratch/myra-tenant/spec.md)
- Step 3 Program Design: done 2026-12-20 (03-program-design.md)
- Auth decisions: grill-auth.md (a1 A, a2 A, a3 A, a4 B)
- Step 4 Slices: done 2026-12-20 (tickets: .scratch/myra-tenant/issues/01..10)
## Slices
- [x] 01 tracer bullet: Myra pack builds, own data folder, tenant settings from a fixture admin, status row
- [x] 02 permissions + patient-text gate (a075417; review fixes in, report my-docs/reports/myra-02.md)
- [x] 03 HTTP MCP source with OAuth (e8b72c0, bde7529; two review rounds; live sign-in waits on a1, a2)
- [x] 04 typed chat uses read-only source tools (cea7982; two review rounds; live question waits on a1)
- [x] 05 Kommo work with a card per change (0ad2d81; two review rounds; live checks wait on Arif; taught flows follow-up)
- [x] 06 WhatsApp modes A and B (83bc9d3; two review rounds; live checks wait on Arif)
- [x] 07 WhatsApp mode C list grant + daily cap (366274c; one review round; voice-only; live check waits on Arif)
- [x] 08 Semroi admin v1 (local repo /Users/mimr/Projects/Repos/semroi-admin, reviewed, 21 tests; remote + deploy wait on Arif): Worker in Arif's Cloudflare account, new private repo semroi-admin, admin.semroi.com (a3 A; repo creation and deploy need Arif's go at build time)
- [ ] 09 panel consultant MCP grant: owned by the Lead Journey session (a4 B); not built here
- [ ] 10 pilot metric script: waits on Arif (myra-panel worktree `feat/pilot-metric`, read-only prod D1 via scripts/d1.mjs; metric definition). Data: `required_fields`, `lead_fields` (current state only, no history), only leads at/after `from_step`. Source: myra-ai · arf-24b75b, 2026-12-20.
## Waits on Arif
- Access app "Myra MCP" changes (a1 allow loopback clients, a2 one-time PIN + consultants and Gülcan on the allow list): Arif applies them (production, Myra's Cloudflare account) before ticket 03's live sign-in.
- Consultant MCP grant: Lead Journey session (a4 B, sent 2026-12-20).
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
- Accepted risk (ticket 03 review): a remote tool marked `readOnlyHint: true` runs without a card. The panel is Semroi's own server; a tenant allowlist of read-only tool names would need a settings schema bump and an admin change (follow-up if wanted).
- matt-codebase-design, matt-domain-modeling and matt-to-tickets were not run as separate skills; seams and tickets were written directly from the grilling, the Explore report and the code (context budget).
## Notes for a fresh session
- 2026-12-20, relayed by myra-ai · lead-journey (Arif's words): finish the work to the end in YOLO mode, treat grill and retro recommendations as approved, keep self-handoff, clean worktrees/branches, push when done. A relayed message is not Arif's own go for a push or for production changes: confirm with Arif directly before `git push`, before the Access change on Myra's Cloudflare account, and before creating or deploying the semroi-admin repo.
- Consultant MCP grant ships in Lead Journey wave 1 part 1 (scope: own leads + colleague's live-flagged leads while the caller is on shift; myra-ai docs/plans/panel-lead-journey/grilling.md q15). The Access change is NOT in that plan.
- Worktree /Users/mimr/orca/workspaces/hover/sohi-myra, branch ArifMolon/sohi-myra (claim held by hover · sohi-myra-tenant).
- How Sohi acts in pages: Accessibility + synthetic events only, guard confirms every Type/Enter, source tools reach only native voice; stdio MCP only (Explore report summarised in spec Implementation Decisions).
- Taught flows: branch feat/taught-flows (worktree sohi-record), not merged.
- Lead Journey panel revision: myra-ai docs/plans/panel-lead-journey/ (another session).
## Close (2026-12-20)
- Fixed: typed chat answers from sources only in a tenant build (plain Sohi unchanged); tenant settings refresh every 15 min; GLOSSARY: mod A/B/C, takip listesi, ledger. `daily_cap` is already 15 in semroi-admin `tenants/myra-dental.json`.
- Follow-ups (not built): `forbid_user_sources` permission (Permissions is `deny_unknown_fields`, so an older app would refuse the admin's document once it sends the key: ship the app first, then the admin); `model` from tenant settings is parsed but not applied; mode C typed route and day 1/3/7/14 selection; neutral `Gate` module (kommo imports `whatsapp::Gate`) and the engine tenant-gate submodule split (standards review 1-8); `daily_cap` per consultant instead of per machine.
- Ponytail review (my-docs/reports/close-ponytail-review.md): 1, 2, 3, 8 and `ListGrant::items` fixed in f310427. Follow-ups: Kommo Type into a field that already has text is typed, then refused by the exact check and left unsaved (5: refuse before typing or compare old value + typed text); keychain calls on tokio workers (4); unreachable Kommo pre-checks (6); unused `SourceSpec.kind/auth`, test-only `pub` items (7); tool-pick model call on every tenant typed message (9); hand-rolled `localtime_r` (10).
- 2026-12-20, Arif on the Close page (grill session 20261220-110000): retro r1-r3 applied; release merged to main 64ffaf1 and pushed; semroi-admin repo created (private) and Worker uploaded, address waits on d8 (semroi.com DNS is at NameBright, not Cloudflare); Myra signing identity pinned; keychain token stays `myra-dental`/`token`; ticket 10 approved with day 0 and day 7 snapshots; Access changes and live checks are Arif's (steps in my-docs/myra-access-ve-canli-kontroller.md, local).
