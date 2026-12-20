---
type: Lesson
title: Give check.sh a log path that survives its cd
description: scripts/check.sh changed into src-rust halfway, so a relative log path like my-docs/x.log stopped resolving after the audit and the run failed with exit 1 though nothing was broken; the script now makes the path absolute before it moves.
x-when: ["path: scripts/check.sh"]
tags: [checks, shell]
status: stable
generated: { by: "claude/opus-5.5", at: "2026-12-20T06:45:00Z" }
sources:
  - id: check-sh
    resource: ../../scripts/check.sh
    title: The full check suite
---

# What happened

`scripts/check.sh my-docs/chk-main-merge.log` passed build, npm test and the audit, then every later line said `my-docs/chk-main-merge.log: No such file or directory` and the script exited 1. The cargo steps never logged.[^check-sh]

# Why

The script `cd`s to the repo root, then to `src-rust/` before the cargo steps. The log path was kept as given, so after the second `cd` it pointed at `src-rust/my-docs/`, which does not exist.

# Do instead

The script resolves a relative log path against the caller's directory before its first `cd`. A script that changes directory resolves every path argument first.

[^check-sh]: scripts/check.sh
