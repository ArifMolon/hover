---
type: Architecture
title: Brand Packs
description: Build-time pack definitions that set the visible product name, bundle identifier, and icon while leaving internal identifiers unchanged.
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
---

A build pack defines the visible brand shipped in an app bundle without renaming internal identifiers.[^brand-rs] The Sohi pack lives at `packs/sohi/pack.json` with `productName: "Sohi"`, `identifier: "com.semroi.sohi"`, and `icon: "icon.png"`.[^sohi-pack]

# Compile-time wiring

`build.rs` reads `HOVER_BRAND` from the selected pack and injects it as `env!("BRAND")`; a build without one defaults to `Hover`.[^brand-rs] `src-rust/src/brand.rs` exposes the `brand!()` macro, `NAME`, and `heard(brand)`, which builds a case-insensitive matcher accepting either `Hover` or the configured brand in user input.[^brand-rs]

# Packaging on macOS

Build Sohi on macOS with `scripts/build-macos-app.sh --pack sohi`.[^readme-md][^build-macos] Non-default packs write their output under `release/<pack>/` (so `release/sohi/Sohi.app`) and never touch `release/` used by the default `hover` pack.[^build-macos] The script refuses to overwrite a running copy of the app and selects a signing identity through `scripts/macos-signing.py --pack "$pack" select`.[^build-macos]

[^brand-rs]: src-rust/src/brand.rs — `brand!()`, `NAME`, `heard()`, and tests ensuring visible strings take the pack name.
[^sohi-pack]: packs/sohi/pack.json — Sohi product name, bundle identifier, and icon.
[^build-macos]: scripts/build-macos-app.sh — `--pack` flag, output directory isolation, running-process guard, and signing selection.
[^readme-md]: README.md — Sohi section build command.
