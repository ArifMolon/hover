# Sohi Myra Dental release: product grilling

Summary: the first Sohi tenant is Myra Dental. Its release is a separate signed app named **Myra Agent** with Myra's own logo. It runs on the clinic's desks: first on macOS, Windows later. Sales consultants (danışmanlar) and the sales manager (Gülcan) use it. It does lead follow-up and the manual Kommo work: it reads "what should happen to this lead now" from the Myra panel, and knows "how to do it in Kommo" from taught flows. In Kommo it clicks in front of the consultant and asks before every write. In WhatsApp Web it reads the chat, drafts replies in the patient's language, and sends in three modes. Its settings come from Semroi's own admin. Success is measured as the share of leads with every required field filled. Grill session 20261220-061734, 2026-12-20. Arif answered every question; there was no scan question left open.

## Terms
- **Myra sürümü**: Sohi's Myra Dental package (müşteri paketi + build): its own name, icon, tenant id and admin address, signed as its own app. Avoid: fork, Myra branch.
- **panel**: panel.myradental.co.uk, Myra's Kommo event log, S1-S7 rules and screens (repo `myra-panel`), in Myra's own Cloudflare account. Its MCP server is at mcp.myradental.co.uk. Avoid: dashboard (as a product name).
- **S1-S7**: the panel's response-time rules (first message 5 min, reply 5 min, plan 10 min, ...).
- **Lead Journey**: the panel revision's five main steps: İlk temas, Görsel, Plan, Karar, Bilet. Kommo's 212 stages map onto them. Its grilling is still running in another session (myra-ai `docs/plans/panel-lead-journey/`). Avoid: pipeline aşaması.
- **nöbetçi**: the consultant on shift who answers patients now (Lead Journey decision). Avoid: sahip.
- **dakika bütçesi**: the panel's Kommo traffic rule: at most 18 requests a minute at 4 a second, shared by the pull, writes and buttons. Lead routing always goes first. Avoid: rate limiter.
- **24 saat penceresi**: in the WhatsApp Business API, once 24 hours have passed since the patient's last message, no free message can be sent; an approved, paid template is needed. A message typed in the WhatsApp app (phone or WhatsApp Web) has no such limit.

## Why
Arif (2026-12-20): "Sorunumuz Kommo CRM sistemi, WhatsApp web uygulaması ve lead takibinde yaşanılan sorunlar ve optimizasyonu. Sohi'yi bu proje için ilk optimize etmek ve Myra Dental için ayrı bir sürüm yayınlamak istiyorum." Problems already known from the Myra docs:
- Replies typed in the WhatsApp Business app reach Kommo as bot messages.
- Stages are skipped, and moves after a plan are not done by hand ("Kommo'da manuel işlem kalmasın, ekip bunu yapmıyor").
- The same patient arrives twice (form + WhatsApp).
- Faz 1b fields (country, language, treatment, loss reason, amount) are not filled.
Why WhatsApp Web matters (Arif, q8): "özellikle whatsapp web'i çok efektif kullanması lazım Sohi'nin Myra için. çünkü aksi halde 24 saat kuralı geçerli oluyor ve template mesaj kullanıması gerekiyor. bu myra-dental için bir business handicap'ı zaten". The Lead Journey grilling found that ~85% of the team's human messages since 25 Nov 2026 are sent from the app. Follow-up touches (day 1-3-7-14) cannot go out from Kommo as free messages.

## Locked decisions

### q4: where Sohi learns "what should happen to this lead now"
**C: mixed. "What" comes from the panel, "how" (which Kommo screen, which click) from Sohi's taught flows** (the recommendation).

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| A panel is the only source; Sohi reads its MCP tools and keeps no rules | good | good | mixed | good |
| B Sohi keeps its own rules (taught flows + reading Kommo directly) | mixed | poor | poor | mixed |
| **C what from the panel, how from Sohi's taught flows** | **good** | **good** | **mixed** | **mixed** |

Rejected:
- A: the panel does not know where to click in Kommo.
- B: with rules in two places, Sohi gives wrong work once Lead Journey changes them.
Weakest axis of the pick: risk. Sohi is bound to the panel's MCP contract, which Lead Journey may change. Today the panel's MCP refuses a satış temsilcisi (grant `mcp`: admin, manager, owner only; error -32001), so the panel must open a consultant grant scoped to her own leads. That is myra-panel work.

### q5: who writes to Kommo (stage move, field fill, note)
**A: Sohi clicks and types in the Kommo screen in front of the consultant, who confirms before every write** (Arif's pick; the recommendation was C).

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| **A Sohi clicks in Kommo, consultant confirms each write** | **good** | **mixed** | **mixed** | **mixed** |
| B Sohi leaves a proposal in the panel (Bekleyenler); Gülcan or the consultant confirms in the panel | poor | good | good | good |
| C consultant confirms in Sohi, the panel writes through the Kommo API at once | good | good | mixed | good |
| D Sohi does not write in the first release | mixed | good | good | good |

Rejected:
- B: adds load on Gülcan.
- C: needs a new write path in myra-panel that may collide with Lead Journey work.
- D: does not meet "Kommo'da manuel işlem kalmasın".
Weakest axis of the pick: correctness and risk. The clicks break when Kommo's UI changes, and desktop control was never run on Windows. A UI click uses the consultant's own logged-in Kommo session: the write shows under her name, and it is not an integration API call (the API's ~7 req/s account limit and the panel's dakika bütçesi apply to API calls). Sohi must never call the Kommo API itself, because it would share lead routing's limit with no budget.

### q6: where the first Myra release ships, given mixed machines
**A: macOS first (Arif's machine and Mac users at the clinic); Windows as a separate job after** (the recommendation).

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| **A macOS first, Windows later** | **mixed** | **good** | **good** | **good** |
| B macOS and Windows at once | good | mixed | poor | mixed |
| C Windows first | good | poor | poor | mixed |

Rejected:
- B and C: they ship an untried platform (desktop control, signing, install) with the first tenant's first release.
Weakest axis: UX. If most consultants are on Windows, the first release reaches them late. Q2 answer: the clinic's machines are mixed; Beyza's is Windows (myra-ai plan-agent docs). Nobody said who is on which.

### q7: which admin holds Myra's Sohi settings (tool sources, model, permissions)
**A: Semroi's own admin, one place for every tenant, in Semroi's account. The first version is a small service serving one settings file per tenant. myra-panel is only a tool source** (the recommendation).

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| **A Semroi admin; simple per-tenant settings file first** | **good** | **good** | **mixed** | **good** |
| B myra-panel becomes Myra's Sohi admin | good | mixed | poor | good |
| C no admin in the first release; Semroi sets it by hand at install | mixed | mixed | mixed | good |

Rejected:
- B: it buries Sohi's settings format inside one tenant's system, and that system is in Erdem hoca's Cloudflare account, outside Semroi's control.
- C: it returns to "new install on every change", which architecture Q15 rejected.
Weakest axis: risk. A brings a new service and tenant authentication (Sohi talks to no server today). Keep it as small as a read-only settings file at first. Architecture Q15 still holds: brand, tenant id and admin address go into the build; tool sources, memory sources, model and permissions come from the admin, are cached locally, and the last known settings apply when the admin cannot be reached.

### q8: may Sohi read patient messages (Kommo chat, WhatsApp Web) and send them to a model
**Yes. WhatsApp Web is the core of the Myra value** (Arif's text answer, quoted under Why; the recommendation was A, "yes, but only after the legal OK"). The legal timing became q11, and the WhatsApp limits became q10.

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| A yes after the legal OK; off until then | mixed | good | good | mixed |
| B yes from the first release, responsibility on Myra | good | mixed | poor | mixed |
| C no; the consultant states field values, Sohi types them | mixed | good | good | good |

Arif's answer sits closest to B, with the timing set by q11. Rejected C: it gives up the WhatsApp Web value.

### q10: how far Sohi goes in WhatsApp Web
**A, B and C together** (Arif's text answer: "A, B, C birlikte olsun"; the recommendation was A alone):
- A: Sohi reads the chat, drafts in the patient's language, and puts the draft in the message box. The consultant presses Send.
- B: the consultant confirms in Sohi, and Sohi sends each message itself, one by one.
- C: daily follow-up list. Sohi prepares the day's follow-ups (day 1-3-7-14), the consultant confirms the list once, and Sohi sends them in turn.

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| **A draft, human sends** | **mixed** | **good** | **good** | **good** |
| **B confirm each, Sohi sends** | **good** | **good** | **mixed** | **good** |
| **C follow-up list, one confirm** | **good** | **mixed** | **poor** | **good** |
| D no confirmation, Sohi sends by rule | good | poor | poor | good |

Rejected: D. WhatsApp's terms of service (whatsapp.com/legal/terms-of-service, Acceptable Use) forbid "bulk messaging, auto-messaging, auto-dialing" and non-personal use unless authorised. The WhatsApp Business app's own terms were not read. Weakest axis: risk for C, "hard to undo". A ban closes Myra's number, which is the sales channel. Limits assumed for C are in `00-status.md` Assumptions.

### q11: when patient messages start going to a cloud model
**B: pilot at once, with Erdem hoca's written consent and a model contract in Myra's name (data processing agreement). A KVKK expert's opinion comes before going live to everyone** (the recommendation).

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| A only after a KVKK expert's opinion; until then test number and made-up patients on Arif's machine | poor | good | good | good |
| **B pilot now with written consent + Myra's model contract; expert opinion before live** | **good** | **mixed** | **mixed** | **good** |
| C at once, responsibility on Myra (architecture Q10) | good | poor | poor | good |

Rejected:
- A: it leaves the WhatsApp value on a test machine for weeks.
- C: no written basis.
Weakest axis: risk. Real patient data reaches the model before the expert opinion, and that cannot be undone. Arif and Erdem hoca carry it. Health data is special-category personal data under KVKK, and the cloud model is likely abroad. This is not legal advice.

## Routine choices
- **q1 Who uses Sohi first** (multi): A sales consultants (Aslınur, Su, Beyza, Nehir; Kommo + WhatsApp Web all day) and B Gülcan (sales manager). Erdem hoca works on his phone and has the panel and the claude.ai connector. Semroi-only (D) was not picked as the scope, but the macOS pilot starts on Arif's machine (q6).
- **q2 Clinic machines' OS**: C mixed.
- **q3 First problem to solve**: A and B together, read from the text "ve B birlikte olsun isterim. Ama panel değişecek çünkü en son lead-journey de değişiklikler oldu." The two parts are A, Kommo manual work (move the stage, fill missing fields such as country, language, treatment and loss reason, write a note or task), and B, lead follow-up (take the late and waiting leads from the panel and open them for the consultant one by one, saying what is missing).
- **q9 Success metric**: B. The share of leads with every required field filled, over the last 7 days of leads belonging to consultants who use Sohi, against the week before the pilot. S1-S7 compliance is the side metric.
- **q12 What the app shows**: C. Myra's own name and logo, with Sohi in the background.
- **q13 Name**: B **Myra Agent** (the same name as the program in the proposal and deck).
- **q14 Claude Security scan at Close**: B no. Normal code review only.

## Verified facts
- The panel MCP tools are `sureye_uyma`, `bugun`, `ozet`, `leads`, `lead`, `propose_note` and `propose_task`. Cloudflare Access with Managed OAuth guards them. Results never hold a patient name, a message, or Satış notu text (myra-panel `docs/knowledge/systems/mcp-server.md`).
- Kommo limits: ~7 requests a second per account. A breach gives 429, then 403 "Integration temporarily blocked". Lead routing was blocked on 1 Sep and 1 Oct 2026. The panel's budget is 18 a minute at 4 a second (myra-panel `docs/knowledge/policies/kommo-traffic.md`, kommo-vardiya `kommo-api.md`).
- The panel keeps a per-lead "required fields filled" flag (from the extras read) and the S1-S7 compliance (Raporlar > Süreye uyma). Both serve the q9 baseline.
- Myra logos: myra-panel `design-system/project/assets/Logos/` (`myra-logo-*`, `myra-molar-*`, white and night, SVG).
- The panel has no web push today. Lead routing and merge work sits on branches that are not on `origin/main` (myra-ai panel-lead-journey status, 20 Dec).
- Sohi's brand pack holds productName, identifier and icon (`packs/<pack>/pack.json`). It is built with `scripts/build-macos-app.sh --pack <pack>`.

## Risks
- **WhatsApp ban**: modes B and C send from a program, and the terms forbid auto and bulk messaging. A closed number stops sales.
- **KVKK**: real patient data reaches a cloud model before an expert's opinion (q11 B).
- **Kommo UI clicks** (q5 A) break when Kommo changes its screens. Taught flows must notice a stale flow (architecture Q20).
- **Panel contract churn**: Lead Journey is reworking the panel. Sohi depends on MCP tools that may change, and needs a consultant MCP grant that does not exist yet.
- **Windows**: untested. Some consultants are on Windows, so the first release does not reach them.
- **Admin**: a new service, tenant authentication, and a last-known-settings fallback: the biggest new piece.
- **Measurement**: Lead Journey changes run in the same weeks, so S1-S7 gains are hard to attribute to Sohi.

## Deferred
- Windows build: after the macOS pilot (q6). Reopens when the macOS release runs at the clinic.
- KVKK expert opinion: before going live to everyone (q11).
- Reading the WhatsApp Business app's own terms: before mode C is switched on for the whole team.

## Open threads
- Who at the clinic is on Mac. Nobody named it, so the clinic-side macOS pilot users are unknown.
- How Sohi gets consultant access to the panel MCP (a new grant scoped to own leads) is myra-panel work. It must fit the Lead Journey revision, owned by another session.
