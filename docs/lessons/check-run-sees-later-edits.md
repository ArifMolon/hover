---
type: Lesson
title: Do not edit the tree while check.sh runs
description: check.sh compiles again for each cargo stage, so an edit made while it runs reaches only the later stages and the log no longer describes one commit; wait for rc= or stop the run, edit, and start it again.
x-when: ["path: scripts/check.sh"]
tags: [checks, shell]
status: stable
generated: { by: "claude/opus-5.5", at: "2026-12-20T11:30:00Z" }
sources:
  - id: check-sh
    resource: ../../scripts/check.sh
    title: The full check suite
---

# What happened

During the Myra Close a review finding arrived while check.sh was in its npm stages. Fixing it then would have sent the old code through clippy and the first `cargo test`, and the new code through the Sohi-brand and fresh-HOME runs. The run was stopped twice and started again.[^check-sh]

# Why

check.sh runs `cargo clippy`, `cargo test`, `HOVER_BRAND=Sohi cargo test --lib` and a fresh-HOME `cargo test` one after another, each compiling the working tree as it is at that moment. It reads no commit.

# Do instead

Wait for `rc=` in the run's output before editing. To change code mid-run, stop the run, make the change, commit, and start check.sh again; read its log against that commit.

[^check-sh]: scripts/check.sh
