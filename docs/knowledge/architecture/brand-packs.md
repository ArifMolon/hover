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
---

A build pack defines the visible brand shipped in an app bundle without renaming internal identifiers.[^brand-rs] The Sohi pack lives at `packs/sohi/pack.json` with `productName: "Sohi"`, `identifier: "com.semroi.sohi"`, and `icon: "icon.png"`.[^sohi-pack]

# Compile-time wiring

`build.rs` reads `HOVER_BRAND` from the selected pack and injects it as `env!("BRAND")`; a build without one defaults to `Hover`.[^brand-rs] `src-rust/src/brand.rs` exposes the `brand!()` macro, `NAME`, and `heard(brand)`, which builds a case-insensitive matcher accepting either `Hover` or the configured brand in user input.[^brand-rs]

# Tenant packs

A pack may add `tenant` (`^[a-z0-9-]{1,40}$`) and `admin` (https, or http to `127.0.0.1` only); `packs/load.mjs` refuses one without the other.[^pack-loader] The Myra pack is `Myra Agent`, `com.semroi.myra-agent`, tenant `myra-dental`, admin `http://127.0.0.1:8787` until the real host is named.[^myra-pack] `scripts/build-macos-app.sh` exports both as `HOVER_TENANT` and `HOVER_ADMIN` (empty for a plain pack), and `build.rs` compiles them into `brand::TENANT` and `brand::ADMIN`.[^build-macos]

# Data folder rule

`settings::data_dir()` is `ReflexDesk` for every plain pack (Hover and Sohi keep their folder) and `ReflexDesk-<tenant>` for a tenant pack; `HOVER_DATA_DIR` still overrides both.[^settings-rs] A tenant pack starts empty, so no `Prefs` migration is involved. The Keychain service for model keys stays shared across packs.

# Tenant settings

`tenant::Tenant` asks `GET <admin>/v1/tenants/<tenant>/settings` with the installation token as bearer, validates the v1 document (`tenant::parse`: unknown top-level keys ignored and listed, unknown permission keys refused, another tenant's document refused), caches it as `tenant-settings.json` in the data folder, and falls back to that cache, then to safe defaults.[^tenant-rs] The token comes from the login keychain (service `<tenant>`, account `token`) or, in an isolated profile, `HOVER_TENANT_TOKEN`; it is never cached or put in an error. The shell refreshes once at start and the console's Connections page shows one status row (admin / cache / defaults, fetch time, reason).

# Tenant permissions in the engine

A tenant build's `Runtime` starts gated on safe defaults; the shell then hands it the cache or defaults (`Runtime::set_tenant`) and the admin's answer (`Runtime::refresh_tenant`). `Runtime::tenant()` is the engine's read-only view, `None` in a plain build, where nothing below applies.[^engine-rs] With `permissions.patient_text` off, `Runtime::observe_on` refuses a patient chat window the way a driver refuses a private window, so no frame of it reaches a model; `guard::judge` is unchanged. `tenant::patient_window` decides: "WhatsApp", "Kommo" or "amoCRM" in the app or title; and for a browser window, its page address (read with `browser_page_on(display)` for a display read) on `whatsapp.com`, `wa.me`, `kommo.com`, `amocrm.com` or `amocrm.ru` or their subdomains, or not readable for that same window (fails closed). Captures are one window (a desktop-independent window filter), so other windows on the display are not checked. The link-tab procedure refuses a gated page before reading its link labels; the screen list (`displays::describe`) names apps only, never titles. A request to draft or send a WhatsApp message stops at once with `tenant::NO_PATIENT_TEXT` (`Permissions::refusal`, one regex pair). The admin's `notes`, cut to 2000 characters, reach the planner prompt as `PlanningContext.tenant_notes`, one JSON-quoted string marked as data. The `whatsapp` mode flags are read by the send modes (ticket 06).[^tenant-rs]

# Packaging on macOS

Build Sohi on macOS with `scripts/build-macos-app.sh --pack sohi`, Myra Agent with `--pack myra`.[^readme-md][^build-macos] Non-default packs write their output under `release/<pack>/` (so `release/sohi/Sohi.app`) and never touch `release/` used by the default `hover` pack.[^build-macos] The script refuses to overwrite a running copy of the app and selects a signing identity through `scripts/macos-signing.py --pack "$pack" select`.[^build-macos]

[^brand-rs]: src-rust/src/brand.rs — `brand!()`, `NAME`, `heard()`, and tests ensuring visible strings take the pack name.
[^sohi-pack]: packs/sohi/pack.json — Sohi product name, bundle identifier, and icon.
[^build-macos]: scripts/build-macos-app.sh — `--pack` flag, output directory isolation, running-process guard, and signing selection.
[^readme-md]: README.md — Sohi section build command.
[^pack-loader]: packs/load.mjs — `loadPack()` tenant and admin checks, `adminUrl()`.
[^myra-pack]: packs/myra/pack.json — Myra Agent name, identifier, icon, tenant and admin.
[^settings-rs]: src-rust/src/settings.rs — `data_dir()` and `data_folder()`.
[^tenant-rs]: src-rust/src/tenant.rs — `Tenant::from_build`, `refresh`, `status`, `parse`, `CACHE`, `Permissions::refusal`, `patient_window`.
[^engine-rs]: src-rust/src/engine.rs — `Runtime::set_tenant`, `tenant`, the patient gate in `observe_on`, the refusal in `run_inner`.
