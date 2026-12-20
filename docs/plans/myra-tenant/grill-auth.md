# Myra Agent: sign-in and admin hosting

Summary: these are the auth and production decisions that came up while writing the spec. Myra Agent signs in to the panel's MCP with each user's own account through a loopback OAuth redirect. Consultants and Gülcan sign in with a one-time PIN to their panel e-mail. Semroi's admin is a Worker in Arif's Cloudflare account, in a new private repo. The Lead Journey session adds the consultant MCP grant. Grill session 20261220-064035, 2026-12-20; Arif accepted every recommendation.

## Terms
- **loopback client**: a desktop app that gets the OAuth code back on http://127.0.0.1:<port>/callback after the browser sign-in.
- **tenant token**: the secret Semroi gives each installation, proving to the admin that the installation is Myra's; kept in the Keychain. Avoid: şifre.

## Why
The spec needs an HTTP MCP client with OAuth, a hosted admin and a consultant grant in the panel. Each of these touches auth or production, so Arif decides them (software-factory stop rule 1).

## Locked decisions

### a1: how Myra Agent signs in to the panel MCP
**A: turn on "Allow loopback clients" on the Access application "Myra MCP"; each user signs in with their own account.**

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| **A allow loopback clients** | **good** | **good** | **mixed** | **good** |
| B keep loopback off, try a custom redirect (myra-agent://) | good | mixed | good | good |
| C go through Semroi's admin with one service identity | mixed | poor | poor | mixed |

Rejected:
- B: unverified that Access accepts a custom scheme.
- C: loses the per-user identity, so "own leads only" cannot hold.
Weakest axis: risk. Any local app can start the flow, but a sign-in by an allow-listed user is still needed. This reverses the 5 Dec 2026 setting, and Claude Code's own sign-in will work too.

### a2: how consultants and Gülcan sign in to "Myra MCP"
**A: add one-time PIN, and put consultants and Gülcan on the allow list with their panel e-mails.**

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| **A add one-time PIN, panel e-mails** | **good** | **good** | **mixed** | **good** |
| B Google only | mixed | good | good | good |
| C pilot with Arif and one consultant only | mixed | good | good | good |

Rejected:
- B: every consultant would need a Google account.
- C: too narrow for the metric.
Weakest axis: risk. Anyone with access to the mailbox can sign in. The allow list and the D1 users role remain two gates.

### a3: where Semroi's admin runs
**A: a Worker in Arif's Cloudflare account, in a new private repo `semroi-admin`, at an address such as admin.semroi.com.** Arif left the exact repo name and domain to the builder; use these unless he says otherwise.

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| **A Worker in Arif's account, repo semroi-admin** | **-** | **good** | **good** | **good** |
| B a folder in the hover repo | - | mixed | mixed | good |
| C somewhere else | - | - | - | - |

Rejected:
- B: it ties the admin to the desktop app's releases.
Weakest point of A: one more repo and one more domain.

### a4: who builds the consultant MCP grant (own leads only)
**B: the Lead Journey session adds it to its plan. Myra Agent pilots with Gülcan and Arif until then.**

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| A this session opens a small myra-panel PR now | good | mixed | mixed | good |
| **B Lead Journey adds it** | **mixed** | **good** | **good** | **good** |

Rejected:
- A: "own leads" is being redefined (nöbetçi, bakım sahibi). A PR now would be rewritten and would collide with the same files.
Weakest axis: UX. Consultants cannot use the lead list until it lands. Kommo and WhatsApp work still runs. Sent to `myra-ai · lead-journey` by SendMessage on 2026-12-20.

## Routine choices
none.

## Risks
- The Access changes (a1, a2) are production settings on Myra's Cloudflare account. Arif or the Lead Journey session applies them; this session does not.
- The admin's domain and DNS are not set up yet.

## Deferred
none.

## Open threads
- Who makes the Access changes, and when: before ticket 03's live sign-in.
