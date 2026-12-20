---
type: Lesson
title: Assert a secret is gone on digit boundaries
description: A memory test asserted the reply never contains "4111" and failed once because a nanosecond timestamp in the reply (641112305) held those digits; match the card digits only between non-digits, which still catches a partial leak.
x-when: ["path: src-rust/tests/memory.rs"]
tags: [memory, tests, flaky, redaction]
status: stable
generated: { by: "claude/opus-5.5", at: "2026-12-20T13:20:00Z" }
sources:
  - id: memory-tests
    resource: ../../src-rust/tests/memory.rs
    title: Memory contract tests
---

# What happened

`every_outside_source_keeps_a_secret_out_of_the_reply` failed once on the sohi-myra branch (EXIT 101), then passed on 3 reruns. The reply held no card number: a timestamp `641112305` contained `4111`.[^memory-tests]

# Why

`contains("4111")` is a substring check. Replies carry ids and nanosecond times, so any 4-digit marker turns up by chance, about once in a few thousand runs.

# Do instead

Check the marker with a regex on digit boundaries, `(^|\D)4111(\D|$)`. It still catches a cut that leaks "4111 11", and it ignores digits inside longer numbers. Pick markers that cannot appear in generated ids or times when you can.

[^memory-tests]: src-rust/tests/memory.rs — memory contract tests for secrets in replies.
