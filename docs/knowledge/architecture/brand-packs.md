---
type: Architecture
title: Brand Packs
description: Build-time pack definitions that set the visible product name, bundle identifier, icon and, for a tenant pack, its tenant id, admin address and own data folder, while leaving internal identifiers unchanged.
tags: [packs, brand, build, macos]
status: stable
generated: { by: "antigravity/gemini-helium", at: "2026-12-20T02:45:04Z" }
sources:
  - id: brand-rs
    resource: ../../../src-rust/src/brand.rs
    title: Runtime visible brand helper
  - id: sohi-pack
    resource: ../../../packs/sohi/pack.json
    title: Sohi brand pack manifest
  - id: build-macos
    resource: ../../../scripts/build-macos-app.sh
    title: macOS bundle build script
  - id: readme-md
    resource: ../../../README.md
    title: Sohi build instructions
  - id: pack-loader
    resource: ../../../packs/load.mjs
    title: Pack loader and field validation
  - id: myra-pack
    resource: ../../../packs/myra/pack.json
    title: Myra Agent tenant pack manifest
  - id: settings-rs
    resource: ../../../src-rust/src/settings.rs
    title: Data folder selection
  - id: tenant-rs
    resource: ../../../src-rust/src/tenant.rs
    title: Tenant settings module
  - id: engine-rs
    resource: ../../../src-rust/src/engine.rs
    title: Runtime tenant gate
  - id: whatsapp-rs
    resource: ../../../src-rust/src/whatsapp.rs
    title: WhatsApp send modes
  - id: grant-rs
    resource: ../../../src-rust/src/grant.rs
    title: WhatsApp follow-up list grant and daily counter
  - id: kommo-rs
    resource: ../../../src-rust/src/kommo.rs
    title: Kommo work in the browser
---

A build pack defines the visible brand shipped in an app bundle without renaming internal identifiers.[^brand-rs] The Sohi pack lives at `packs/sohi/pack.json` with `productName: "Sohi"`, `identifier: "com.semroi.sohi"`, and `icon: "icon.png"`.[^sohi-pack]

# Compile-time wiring

`build.rs` reads `HOVER_BRAND` from the selected pack and injects it as `env!("BRAND")`; a build without one defaults to `Hover`.[^brand-rs] `src-rust/src/brand.rs` exposes the `brand!()` macro, `NAME`, and `heard(brand)`, which builds a case-insensitive matcher accepting either `Hover` or the configured brand in user input.[^brand-rs]

# Tenant packs

A pack may add `tenant` (`^[a-z0-9-]{1,40}$`) and `admin` (https, or http to `127.0.0.1` only); `packs/load.mjs` refuses one without the other.[^pack-loader] The Myra pack is `Myra Agent`, `com.semroi.myra-agent`, tenant `myra-dental`, admin `http://127.0.0.1:8787` until the real host is named.[^myra-pack] `scripts/build-macos-app.sh` exports both as `HOVER_TENANT` and `HOVER_ADMIN` (empty for a plain pack), and `build.rs` compiles them into `brand::TENANT` and `brand::ADMIN`.[^build-macos]

# Data folder rule

`settings::data_dir()` is `ReflexDesk` for every plain pack (Hover and Sohi keep their folder) and `ReflexDesk-<tenant>` for a tenant pack; `HOVER_DATA_DIR` still overrides both.[^settings-rs] A tenant pack starts empty, so no `Prefs` migration is involved. The Keychain service for model keys stays shared across packs.

# Tenant settings

`tenant::Tenant` asks `GET <admin>/v1/tenants/<tenant>/settings` with the installation token as bearer, validates the v1 document (`tenant::parse`: unknown top-level keys ignored and listed, unknown permission keys refused, another tenant's document refused), caches it as `tenant-settings.json` in the data folder, and falls back to that cache, then to safe defaults. A token the admin does not know (401: revoked, or a lost Mac; semroi-admin answers 401 for any unknown token) drops to safe defaults at once and deletes the cache, so no permission outlives the admin's no. A 403 (a proxy or a misconfigured admin) keeps the cache like any other failure.[^tenant-rs] The token comes from the login keychain (service `<tenant>`, account `token`) or, in an isolated profile, `HOVER_TENANT_TOKEN`; it is never cached or put in an error. The shell refreshes at start and every 15 minutes (`tenant::REFRESH`), so a central switch-off reaches a running app, and the console's Connections page shows one status row (admin / cache / defaults, fetch time, reason).

# Tenant permissions in the engine

A tenant build's `Runtime` starts gated on safe defaults; the shell then hands it the cache or defaults (`Runtime::set_tenant`) and the admin's answer (`Runtime::refresh_tenant`). `Runtime::tenant()` is the engine's read-only view, `None` in a plain build, where nothing below applies.[^engine-rs] With `permissions.patient_text` off, `Runtime::observe_on` refuses a patient chat window the way a driver refuses a private window, so no frame of it reaches a model; `guard::judge` is unchanged. `tenant::patient_window` decides: "WhatsApp", "Kommo" or "amoCRM" in the app or title; and for a browser window, its page address (read with `browser_page_on(display)` for a display read) on `whatsapp.com`, `wa.me`, `kommo.com`, `amocrm.com` or `amocrm.ru` or their subdomains, or not readable for that same window (fails closed). Captures are one window (a desktop-independent window filter), so other windows on the display are not checked. The link-tab procedure refuses a gated page before reading its link labels; the screen list (`displays::describe`) names apps only, never titles. A request to draft or send a WhatsApp message stops at once with `tenant::NO_PATIENT_TEXT` (`Permissions::refusal`, one regex pair). The admin's `notes`, cut to 2000 characters, reach the planner prompt as `PlanningContext.tenant_notes`, one JSON-quoted string marked as data. The `whatsapp` mode flags are read by the send modes below.[^tenant-rs]

# WhatsApp send modes

In a tenant build every step is checked where its review card is built, after `guard::judge` and before any input: `Run::whatsapp_card` in `Run::desktop` and in the agent loop's `execute_agent_action`, and a prefilled link in `Run::launch`.[^engine-rs] `tenant::whatsapp_window` says whether a window shows WhatsApp: the app or title names it, or a browser page is on `whatsapp.com` / `wa.me`; `None` for a browser page whose address cannot be read. There, on a page with a chat header (`open_chat`), every send refuses (`NO_ADDRESS`); on any other such page only an Enter, a type-and-send and a click labelled Send / Gönder refuse; every other step behaves as before.[^tenant-rs]

`whatsapp::gate` sorts a step on a WhatsApp window. A send is Enter, the `enter` or `space` shortcut, a Type with `submit`, or a click that is not on an editable field and is labelled Send / Gönder or lands in the composer row (the message box's height widened by half of it above and below, at or right of the box, labelled or not). A draft is a Type into the message box (the lowest editable field) or a paste. `tab` refuses unless `send_each` is on. Everything else, typing a search included, passes. `patient_text` off refuses every message step; `draft` and `send_each` both off refuse (`NO_WHATSAPP`). Mode A (`draft`): a draft gets a card naming the chat, a type-and-send into the box is typed without Enter (the agent loop's history then says it was not sent), and every send refuses (`DRAFT_ONLY`). Mode B (`send_each`): each send gets its own card whose label and details hold the chat's name and the full message, and a guard Allow becomes a card. The message is the Type's text, which refuses if the box already holds text (`BOX_NOT_EMPTY`), or the one field value in the window, read once more at the seam since frames never keep field values. A type-and-send outside the box (`NOT_THE_BOX`), no readable chat (`NO_CHAT`), not exactly one value (`NO_BOX`) or a message over 1500 UTF-16 units, which the platforms may have cut when reading (`TOO_LONG`), refuses. `whatsapp::open_chat` reads the chat name from the topmost row of text in the message box's column, inside the page area (`Frame.document`, or the window outside a browser; a browser without one gives no name), in its top fifth, skipping WhatsApp's banners and header buttons; more than one name on that row gives none. List approval (mode C) reuses it. `whatsapp::url_gate` treats a link to wa.me or a whatsapp.com page with `text=`, or any `whatsapp://send`, as a draft: a card naming the number and showing the text when `draft` is on, otherwise a refusal (`NO_PREFILL`). `whatsapp::dress` puts the card's label, the whole message in its details, and a pointer to the details in its collapsed summary; a card the redactor would mask (an email address, a private value, a long dash) refuses (`MASKED`). Send and draft cards open expanded in the console (`displayReview` matches `Send in ` and `Type in `). The `text` and `phone` parameters match in any case. After a card, the usual identity check discards the step if the open chat changed.[^whatsapp-rs]

Mode C (`send_list`, with `patient_text`) sends a follow-up list. The entry is `Runtime::send_list(id, items, origin)`, a direct tool that takes `grant::Item`s (chat name, message). Native voice reaches it through the `whatsapp_follow_up_list` catalogue tool, which calls `Runtime::start_list`. That function spawns the list as its own `Origin::Voice` run, so the voice tool deadline (85 s) never cuts it. The run has the usual ticket, Stop and events. The call returns "List card shown; approve it to start." once the card is pending, or returns the list's refusal; the call itself approves nothing. Only one list runs at a time (`LIST_BUSY`). Spawning needs the runtime's own `Arc`, recorded by `Runtime::shared`; a runtime that was not shared refuses (`NOT_WIRED`). A run whose origin is `Origin::Mcp` refuses (`NO_MCP`), and the tool has no MCP or bridge form. Typed chat has no route to it (mode C is voice-only in this release). `grant::approve_list` refuses an empty list, a blank chat or message, a message with a line break, a message longer than a send can check (`whatsapp::MAX_MESSAGE`, 1500 UTF-16 units; `grant::TOO_LONG`), two items for one chat name, or more items than are left of today's `daily_cap`. Then one card (dressed by `whatsapp::dress`, so a masked value refuses) lists every chat with its whole message. After approval the run holds a `ListGrant` and runs the agent loop once per item, with a random gap from `Runtime::send_gap` (default `grant::HUMAN_GAP`, 20 to 90 s) between items. At the review seam, a send on a WhatsApp window in such a run goes to `Run::list_send`, not to mode B. That function applies `whatsapp::gate` with `send_each` on, so mode B's refusals hold, and takes the chat and message from `whatsapp::outgoing`, the helper the mode B card uses. The send is covered only when the chat equals the current item's chat and the message equals its text exactly, on a full accessibility scan; a covered send is counted before input and held; it becomes sent only when `execute_agent_action` reports the dispatch (`Run::list_dispatched`), and a held item whose input never left is reported as skipped "not sent: <reason>". An item covers one send. It passes without a card only when the guard's verdict was a plain send (Allow, "Enter may submit a form" or "Insert text in another application"). Any other guard concern (an external effect, money or access words, a sensitive app) shows that item's own card. Anything not covered ends that item unsent ("skipped") and the list goes on. Before each gap and after it, the run checks the control mode (`check_drive_mode`) and the tenant permissions against those the list was approved under, and stops at once on a change (`LIST_CHANGED`). The counter is `whatsapp-sends.json` in the data folder (local day and count). The local day comes from the C library's `localtime_r` on Unix (`time::UtcOffset` on Windows); a day that cannot be read refuses (`NO_DAY`), never UTC. A file that cannot be read refuses, so the count never starts again at 0. The cap is a per-machine guard against bulk sending, not a tamper-proof limit: deleting the file or moving the clock back resets it. A stop or a declined card ends the run and the grant with it.[^grant-rs][^engine-rs]

# Kommo in the browser

Kommo / amoCRM is used only through the browser, on the same desktop path; no Rust code calls a Kommo host. `tenant::parse` refuses a document with a source on `kommo.com`, `amocrm.com` or `amocrm.ru` (`tenant::kommo_host`), and `kommo.rs` has no HTTP client.[^tenant-rs] In a tenant build, `Run::whatsapp_card` first calls `Run::kommo_card`, so both input paths (`Run::desktop` and the agent loop) reach it after `guard::judge`. A direct shortcut (reload, back and the like) that the guard allows calls it too, and shows its card before it dispatches. `guard::judge` is unchanged.[^engine-rs] `tenant::kommo_window` says whether a window shows Kommo (the app or title names it, or the page is on a Kommo domain). A browser page whose address cannot be read counts as Kommo when its text names Kommo or amoCRM (`kommo::signs`). If its text does not, WhatsApp's unknown-page rule runs first. Then `kommo::gate_unknown` refuses, with `kommo::NO_ADDRESS`, any step that could change a lead: typing, a double click, a drag, a key that does not only move (Space excepted), a keep button, a delete or trash label, a checkbox, radio, option, menu item or list control, and an OCR or grid cell. A link follows the link rule below. Scrolling, keys that only move, a click into a field, Space and ordinary buttons behave as in a plain build, which WhatsApp's unknown-page tests require. While this run has an unsaved Kommo change or an unchecked Type, any step on a window that is not Kommo, and any OpenUrl or OpenApp (also through `Run::launch`), refuses with `kommo::NO_LEAVE`. An OpenUrl to a Kommo host gets a card that names the URL.[^tenant-rs]

On a Kommo window every input step gets a card, and a guard Allow becomes one ("Every step in Kommo is reviewed"); only an OpenUrl or OpenApp keeps today's path.[^kommo-rs] `kommo::lead` takes the lead from a `/leads/detail/<id>` address ("Lead #4521"). The page title adds a name hint, marked "(name from title, unconfirmed)", only when it ends in a Kommo marker ("Ayşe Yılmaz - Kommo"); a "(3)" count is stripped and browser names after the marker are ignored. A name that holds `#` or a quote is dropped, so the title can never supply or spoof the id. Any other page has no lead. `kommo::field_name` is the nearest text left of the control on its row (the field name in Kommo's two columns); without one, it is the control's own label, never "Text field". `kommo::gate` sorts a step:

- No field changes: a scroll, a key that only moves or leaves (`find`, `copy`, `escape`, `tab`, `select_all`, browser navigation), a click into a field, and a click on a list control (`AXPopUpButton`, `AXComboBox` and the like), which remembers the list as the field. A link or tab counts as navigation only when it is the only link on screen with its label, exactly one page link (from `browser_page(true)`, which has no positions) has that label, that link sits in a navigation landmark or goes to another page (its host and path differ from this lead's address), and the label is not a change word. Other links and tabs refuse: a stage on the stage bar is one.
- A change, card naming lead, field and value: a Type into a field, whose card says it adds the text after any text the field already holds, and the next click after a list was opened (field = that list, new value = the choice's label). Each change is kept in the run's `kommo::Ledger`. While a change on the lead is unsaved, every later card except a keep lists it as "may also save", because Kommo may keep a value when the focus leaves its field. A card is used rather than a refusal so that leaving the page stays possible and the approval sees exactly which values may be stored. A Type is checked right after it is dispatched, by `Run::kommo_typed` in both loops: the window's field values, read again, must differ from those read before the Type by exactly one new value, the typed text, which means the field was empty. Empty values are ignored, because Windows lists empty fields. If the check fails, the run stops with `NOT_EXACT` before any other input. The next step's gate checks again if anything is still pending.
- Keep: a click labelled Save, Send, Add, Set, Create (or the Turkish and Russian words). A keep button with a field to its left on its row posts that composer. Its mode is read again from the page at that moment, and a mode other than note or task sends to the patient's chat: that needs `patient_text` and `send_each` (`NO_RELAY`). Any other keep button lists every field change this run made on the lead, and says it also stores other unsaved changes. Both refuse with nothing to keep (`NOTHING_TO_SAVE`).
- Refused before any input: Enter, a type-and-send and the `enter` key (`NO_ENTER`); text with a line break or tab (`NO_LINES`, any control character); every other key, `left` and `right` included (`NO_KEY`); a drag (`NO_DRAG`); a double click, and a click on any other control, unlabelled ones included (`UNKNOWN_CONTROL`); a change with no lead (`NO_LEAD`) or no field name (`NO_FIELD`); and a card the redactor would mask (`kommo::MASKED`).

The ledger keeps the address the Kommo card used. `Run::kommo_same_page` reads it again right after the pre-dispatch observation and before `platform::validate`, in `Run::desktop`, in the agent loop and on the direct-shortcut path, and discards the step if it differs (`PAGE_CHANGED`). `NO_LEAD`, `NO_FIELD` and `UNKNOWN_CONTROL` start "This Kommo screen looks different from what I know". A control the planner names that is not on the screen stops the run with the existing "Target is still ambiguous. No action taken." (desktop path) or "The requested target wasn’t confirmed. No input sent." (agent loop). A page that changed after its card stops with the usual identity check, and nothing else is clicked in its place.[^kommo-rs] The admin's `notes` tell the planner where Kommo lives and how its lead screen is laid out.

# Packaging on macOS

Build Sohi on macOS with `scripts/build-macos-app.sh --pack sohi`, Myra Agent with `--pack myra`.[^readme-md][^build-macos] Non-default packs write their output under `release/<pack>/` (so `release/sohi/Sohi.app`) and never touch `release/` used by the default `hover` pack.[^build-macos] The script refuses to overwrite a running copy of the app and selects a signing identity through `scripts/macos-signing.py --pack "$pack" select`.[^build-macos]

[^brand-rs]: src-rust/src/brand.rs — `brand!()`, `NAME`, `heard()`, and tests ensuring visible strings take the pack name.
[^sohi-pack]: packs/sohi/pack.json — Sohi product name, bundle identifier, and icon.
[^build-macos]: scripts/build-macos-app.sh — `--pack` flag, output directory isolation, running-process guard, and signing selection.
[^readme-md]: README.md — Sohi section build command.
[^pack-loader]: packs/load.mjs — `loadPack()` tenant and admin checks, `adminUrl()`.
[^myra-pack]: packs/myra/pack.json — Myra Agent name, identifier, icon, tenant and admin.
[^settings-rs]: src-rust/src/settings.rs — `data_dir()` and `data_folder()`.
[^tenant-rs]: src-rust/src/tenant.rs — `Tenant::from_build`, `refresh`, `status`, `parse`, `CACHE`, `Permissions::refusal`, `patient_window`, `whatsapp_window`, `kommo_window`, `kommo_host`.
[^engine-rs]: src-rust/src/engine.rs — `Runtime::set_tenant`, `tenant`, the patient gate in `observe_on`, the refusal in `run_inner`, `whatsapp_card` and `kommo_card` (with `kommo_links`, `kommo_leave`, `kommo_same_page` and `kommo_typed`) in `desktop` and the direct-shortcut path, in `engine/agent.rs` `execute_agent_action` and in `engine/launch.rs` `launch`; `Runtime::send_list`, `Run::send_list` and `Run::list_send` for mode C.
[^kommo-rs]: src-rust/src/kommo.rs — `gate`, `gate_unknown`, `Page`, `lead`, `field_name`, `keeps`, `reads_links`, `signs`, `masked`, `Ledger`, the refusal sentences.
[^whatsapp-rs]: src-rust/src/whatsapp.rs — `gate`, `outgoing`, `gate_unknown`, `url_gate`, `sends`, `message_box`, `open_chat`, `dress`, the refusal sentences.
[^grant-rs]: src-rust/src/grant.rs — `Item`, `ListGrant`, `approve_list`, `covers`, `Counter`, `gap`, `HUMAN_GAP`, the refusal sentences.
