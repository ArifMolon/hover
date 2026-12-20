# Spec: Sohi Myra Dental release (Myra Agent)

Status: ready-for-agent

Product: `docs/plans/myra-tenant/01-product.md`. Decisions: `docs/plans/myra-tenant/grill.md` (q1-q14, 2026-12-20).

## Problem Statement

Quoted from `01-product.md`. At Myra Dental the sales consultants work leads in Kommo and in WhatsApp all day:
- Kommo fields (country, language, treatment, loss reason) stay empty.
- Stage moves after a plan are not done ("Kommo'da manuel işlem kalmasın, ekip bunu yapmıyor").
- Late leads wait unseen.
- Follow-ups after 24 hours cannot go out from Kommo without a paid template, while ~85% of the team's messages are typed in the WhatsApp app.

Sohi today is one person's desktop agent. Its name, data folder and settings are the same in every build. It cannot reach the panel that already knows which lead needs what: the panel's MCP server is HTTP with a login, and Sohi's MCP client speaks stdio only. Its outside tools reach only voice sessions.

## Solution

Quoted from `01-product.md` (Announcement). Myra Dental's sales team gets a desktop assistant, **Myra Agent**: a separate signed build of Sohi with Myra's name and logo.
- It knows which of your leads are late or missing something, because it reads the same rules the panel uses, and opens each one for you in turn.
- In Kommo it fills the empty fields, moves the stage and writes the note while you watch, and asks before every change.
- In WhatsApp Web it reads the chat and writes the reply in the patient's language. You send it yourself, let it send after you approve each message, or approve the day's follow-up list once.
- It runs on your Mac, with settings Semroi manages centrally.

## User Stories

Build and identity
1. As Semroi, I want to build Myra Agent from the same code base with one command naming the Myra pack, so that a fix in Sohi reaches Myra without a copy of the code.
2. As a consultant, I want the app to show the name "Myra Agent" and Myra's molar logo in the Dock, menu bar, windows and spoken replies, so that I know this is my clinic's assistant.
3. As Arif, I want Myra Agent and my own Sohi installed side by side on one Mac, each with its own settings, memory and keys, so that clinic data never mixes with my own.
4. As Semroi, I want the Myra build to carry its tenant id and admin address, fixed at build time, so that an installed copy always asks the right admin.
5. As Semroi, I want the Myra build signed under its own bundle identifier, so that macOS permissions (Accessibility, Screen Recording, Microphone) are granted to Myra Agent separately.

Tenant settings from the admin
6. As Semroi, I want to change Myra's tool sources, model choice and permissions on the admin without shipping a new build, so that a change reaches every clinic machine.
7. As a consultant, I want Myra Agent to keep working with the last known settings when the admin cannot be reached, so that a network problem does not stop my work.
8. As a consultant, I want a first start with no reachable admin and no saved settings to say so plainly and keep only the built-in, safe defaults, so that nothing runs with settings nobody chose.
9. As Semroi, I want each installation to prove it belongs to the tenant before the admin answers, so that another clinic's settings never leak.
10. As Semroi, I want the admin to answer with a versioned settings document that Myra Agent validates before it uses it, so that a bad document is refused and the last good one stays.
11. As a consultant, I want to see in settings whether the admin was reached and how old the settings are, so that I can tell Semroi what I see.
12. As Semroi, I want tenant settings to switch off features (patient text to the model, each WhatsApp send mode), so that Myra's legal and business limits are enforced on every machine.
13. As a consultant, I want my personal memory to stay on my own machine and never go to the admin, so that my notes stay mine (architecture Q16).

The panel as a tool source
14. As a consultant, I want to sign in to the panel once from Myra Agent with my own panel account, so that Myra Agent sees only what I may see.
15. As a consultant, I want Myra Agent to list my late and waiting leads from the panel, in the panel's order, so that I work the most urgent one first.
16. As a consultant, I want Myra Agent to tell me what is missing on a lead (empty required field, overdue stage, waiting reply) in the panel's words, so that I do not need to read the rules.
17. As Gülcan, I want to ask Myra Agent about the team's late leads and today's exceptions, so that I need not open the panel for a quick question.
18. As a consultant, I want to ask in typed chat as well as by voice, so that I can use it quietly at the desk.
19. As Semroi, I want the panel's tool answers to keep the panel's rule that no patient name or message text leaves through MCP, so that Myra Agent adds no new leak path.
20. As a consultant, I want an expired panel login to ask me to sign in again instead of failing silently, so that I know why the lead list is empty.

Kommo work (q5 A)
21. As a consultant, I want Myra Agent to open a lead in Kommo in my browser and fill an empty field (country, language, treatment, loss reason) with a value I state or one it reads from the chat, so that the lead is complete.
22. As a consultant, I want Myra Agent to move a lead to the stage the panel says it belongs in, so that stages are not skipped.
23. As a consultant, I want Myra Agent to write a note or a task on a lead in Kommo, so that the next person knows what happened.
24. As a consultant, I want an approval card before every change Myra Agent makes in Kommo, showing the lead, the field and the new value, so that nothing changes without my yes.
25. As Semroi, I want Myra Agent never to call the Kommo API itself, so that it can never use up the account limit that lead routing depends on.
26. As a consultant, I want Myra Agent to say when a Kommo screen looked different from what it knows and stop, instead of clicking something else, so that a Kommo update cannot cause a wrong change.

WhatsApp Web (q8, q10, q11)
27. As a consultant, I want Myra Agent to read the open WhatsApp Web chat and write a reply in the patient's language into the message box, so that I only check it and press Send (mode A).
28. As a consultant, I want to approve a drafted message in Myra Agent and let it press Send for me, one message at a time (mode B).
29. As a consultant, I want Myra Agent to prepare the day's follow-up messages (day 1, 3, 7 and 14 after the last touch) as one list I approve once, and then send them one by one in each patient's own chat (mode C).
30. As Gülcan, I want mode C limited to each consultant's daily quota (the panel's win-back quota, default 15) with human-paced gaps, so that the number is not flagged for bulk messaging.
31. As a consultant, I want to stop a running follow-up list at any moment, so that I can take over.
32. As a consultant, I want a list item skipped, not sent, when the chat on screen is not the patient's chat the item was made for, so that a message never reaches the wrong person.
33. As Semroi, I want patient chat text to reach the model only while the tenant permission is on, so that the pilot follows the written consent (q11 B) and can be switched off centrally.
34. As a consultant, I want Myra Agent to keep its existing protections in WhatsApp and Kommo (password fields, private windows, saved secrets), so that the tenant build is no less safe than Sohi.

Measurement
35. As Arif, I want the success metric (share of leads with every required field filled, last 7 days, consultants who use Myra Agent, against the week before the pilot) computed from the panel's data, so that the pilot is judged on one number.

## Implementation Decisions

- **Pack carries the tenant.** A pack may add a tenant id and an admin address next to its name, identifier and icon. The Myra pack: name "Myra Agent", identifier `com.semroi.myra-agent`, icon made from Myra's molar mark, tenant `myra-dental`. Its admin address is a placeholder until Arif names the host (Waits on Arif). Both values are compiled in like the brand name. A pack without a tenant builds the plain Sohi and Hover exactly as today.
- **One data folder per pack.** The default pack keeps today's data folder unchanged. Every other pack gets its own folder named after the pack. This needs no Prefs migration: a new pack starts empty. The Sohi pack's folder moves to its own name only if its existing users accept a fresh start. Decision: only tenant packs get the new rule, and the Sohi pack keeps today's folder.
- **Tenant settings module** (new, deep module). Interface: load the effective tenant settings, refresh from the admin, and report status (reached at, version, source: admin / cache / defaults). Inside it: fetch, validate against a versioned schema, save to a cache file in the data folder, and fall back to the last good cache, then to built-in safe defaults. Safe defaults mean no outside sources, patient text off, every WhatsApp send mode off. It never writes to `Prefs`, so `deny_unknown_fields` and the Prefs migration rule are not touched. Tenant settings override Prefs only where the schema says, read-only from the user's side.
- **Settings document v1** (JSON): `schema_version`, `tenant`, `issued_at`, `sources` (each: name, kind `http-mcp`, URL, auth `oauth`), `model` (provider and model name only, never a key), `permissions` (`patient_text`, `whatsapp.draft`, `whatsapp.send_each`, `whatsapp.send_list`, `whatsapp.daily_cap`), and `notes` (free text for the planner's Myra context, such as "Kommo is in the browser at <subdomain>.kommo.com"). Unknown top-level keys are ignored, with a warning, so a newer admin does not brick older builds. Unknown permission keys are refused.
- **Installation proof.** Semroi provisions each installation with a tenant token at install. Myra Agent stores it in the OS credential store and sends it as a bearer token. The admin compares it against its list for the tenant. The token is never logged and never put in settings.
- **Model key.** It stays out of the admin. Semroi enters Myra's own model key into the credential store at install (Myra's contract, q11). The admin names only provider and model.
- **Semroi admin v1.** A tiny HTTP service: `GET /v1/tenants/<tenant>/settings` with the bearer token, answering the settings document. It is read-only, has no UI, and edits are commits to its settings files. Hosting (account, repo) waits on Arif. Until then the tracer bullet uses a local fixture server.
- **Remote MCP source** (new Source adapter beside the stdio one): Streamable HTTP MCP with OAuth 2.1 (discovery, dynamic client registration, PKCE, loopback redirect). The redirect needs the panel's Access application to allow loopback clients, which waits on Arif (it was turned off on 5 Dec). Tokens go in the credential store, per source. The adapter follows the existing Source rules: name prefix, flat-schema validation, guard, redaction, caps, no retry of a lost call, nothing logged. Sources come from tenant settings, not from `mcp-servers.json`. The user's own stdio list stays as it is, but a tenant setting may forbid user-added sources (architecture Q16).
- **Source tools in typed chat.** Today they reach only native voice. The typed-chat planner gains the read-only source tools (`readOnlyHint`) as callable tools. A source tool that writes still asks through the approval card. This touches the engine: coordinate with `hover · sohi-orchestration` before merging.
- **Kommo and WhatsApp actions use the existing desktop path.** Accessibility reading, synthetic input, and the guard's confirm before Type and Enter. No CDP and no extension. The planner gets Myra's notes and, once the taught-flows feature merges, the tenant's taught flows for Kommo and WhatsApp Web. Until then it works from the notes and the screen.
- **WhatsApp send modes.**
  - A: draft only. The guard's confirm on Type covers the insert, and Enter is never pressed.
  - B: the existing per-step confirm, with the card showing the full message and the chat name.
  - C: a new **list approval**. One card lists up to `daily_cap` items (chat name, message), and approving it creates a one-run grant. Each send then checks that the open chat matches the item's chat name and that the text is unchanged. A matching step passes the review without a new card. A mismatch skips the item. Gaps between sends are randomised within a human range. The guard's verdict is not changed: the grant is checked where the review card would be shown, so `guard::judge` stays untouched. A daily counter per local day is kept in the data folder.
- **Patient text gate.** When `patient_text` is off, screen text from WhatsApp Web and Kommo chat panes is withheld from the model (as private input is today), and modes A-C refuse with a plain sentence.
- **Panel side (myra-panel, separate PRs, coordinated with Lead Journey).** A consultant `mcp` grant whose `leads` and `lead` answers are limited to the caller's own leads. Consultants and Gülcan go on the "Myra MCP" Access allow list. No new panel write path: Kommo writes stay UI clicks in Myra Agent (q5 A).
- **Metric.** A read-only panel query or script over the per-lead required-field flags and owners, for a given consultant set and two date windows. It is reported in the pilot doc. No new screen.

## Testing Decisions

- Test external behaviour at module interfaces, never private helpers.
- Pack loader (node test, prior art: existing `packs/` tests and `scripts/check.sh` npm tests). A tenant pack loads with tenant and admin, a bad tenant id is refused, and a pack without a tenant is unchanged.
- Data folder (Rust test). The default pack's folder is unchanged and a tenant pack's folder differs. Prior art: settings tests with `HOVER_DATA_DIR`.
- Tenant settings (Rust test against a local HTTP fixture; prior art: `src-rust/tests` integration tests and the fresh-HOME canary in `scripts/check.sh`):
  - admin reached → document used and cached
  - admin down → cache used, status says so
  - no cache → safe defaults
  - bad document → refused, last good kept
  - wrong token → refused
  - unknown permission key → refused
  - the token never appears in logs or cache
- Remote MCP source (Rust test with a fake Streamable HTTP MCP server):
  - lists tools under the prefix
  - read-only tools are callable without a card, and a write tool asks
  - 401 → "sign in again" status
  - a lost call is reported "may have happened" and never resent
  - outputs are guarded and capped
  - prior art: the stdio client's tests
- Typed chat sees read-only source tools (engine test, prior art: existing lane-router tests).
- List approval (Rust test at the review seam):
  - one approval sends N matching items
  - a mismatched chat is skipped
  - an edited text needs a new card
  - the daily cap stops at the cap and survives a restart
  - stop cancels the rest
- Patient text gate. With the permission off, WhatsApp text is withheld and modes refuse.
- Live check on a real Myra Agent.app on Arif's Mac (Accessibility + Screen Recording): Kommo field fill with a card, WhatsApp mode A draft, and mode B send to a test chat. It is recorded in the pilot doc, not automated.

## Out of Scope

- Windows build (q6: after the macOS pilot).
- Any new panel write path or Kommo API use by Myra Agent.
- Admin UI. Admin edits are file commits in v1.
- Erdem hoca's phone use.
- Taught flows themselves: built on `feat/taught-flows`. This feature only consumes them once merged.
- Tenant-shared taught flows distributed from the admin (architecture Q19). That is a later feature.
- Lead Journey changes to the panel: another session owns them. This feature adapts to the MCP contract they ship.
- The KVKK expert opinion and the written consent: Arif and Erdem hoca (q11).

## Further Notes

- Kommo limits: myra-panel `docs/knowledge/policies/kommo-traffic.md`. WhatsApp ToS forbids auto and bulk messaging. Mode C's limits are the mitigation, not a guarantee.
- The Explore report on how Sohi acts in pages (Accessibility, synthetic events, the guard's confirm on Type and Enter, source tools reaching only voice) shaped the decisions above.
