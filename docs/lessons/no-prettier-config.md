---
type: Lesson
title: Do not run prettier on the interface files
description: "`npx prettier --write` on one JS file rewrote hundreds of unrelated lines: the repo has no prettier config and its JS is not prettier-clean; edit JS by hand in the house style."
x-when: ["path: public/*.js", "path: packs/*.mjs", "path: scripts/*.mjs"]
tags: [formatting, javascript, tooling]
status: stable
generated: { by: "claude-code/claude-opus-5-5", at: "2026-12-20T00:00:00Z" }
sources:
  - id: package-json
    resource: ../../package.json
    title: prettier is a dev dependency, with no config file beside it
---

# What happened

Myra ticket 01: `npx prettier --write public/console.js packs/load.mjs scripts/pack.test.mjs` turned an 11-line change into a 1200-line diff (double quotes, semicolons). Even `--no-semi --single-quote --print-width 120` still re-wrapped about 100 unrelated lines in `console.js`.[^package-json]

# Why

`prettier` is installed but the repo has no `.prettierrc`, and the committed JS was never formatted by it. `scripts/check.sh` checks only `cargo fmt`, never prettier.

# Do instead

Do not run prettier on `public/`, `packs/` or `scripts/` JS. Match the house style by hand: no semicolons, single quotes, about 120 columns. `cargo fmt -- <files>` is safe for Rust: the tree is fmt-clean and checked.

[^package-json]: package.json — `devDependencies.prettier`; no prettier config in the repo root.
