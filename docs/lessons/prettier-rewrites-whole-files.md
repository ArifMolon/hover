---
type: Lesson
title: Do not run prettier --write on the JS files
description: prettier --write on public/app.js and scripts/memory.test.mjs rewrote about 2,700 lines the task never touched; the repo's JS is not prettier-formatted. Restore the files and edit only the lines the task owns.
x-when: ["path: public/app.js", "path: scripts/memory.test.mjs"]
tags: [javascript, formatting, diffs]
status: stable
generated: { by: "claude/opus-5.5", at: "2026-12-20T15:00:00Z" }
sources:
  - id: app-js
    resource: ../../public/app.js
    title: Widget shell
---

# What happened

A two-line fix in `noteMemoryOwner` was followed by `npx prettier --write` on the two files it touched. The diff grew to 1,726 insertions and 1,308 deletions.[^app-js]

# Why

The repo has no prettier config and its JS is not formatted by prettier; check.sh does not run it. A brief's "format only your own files" means your own lines here.

# Do instead

Match the surrounding style by hand. If a formatter already ran, `git checkout HEAD -- <file>` and apply the edit again. Read `git diff --stat` before every commit.

[^app-js]: public/app.js — voice receipt and memory route handling.
