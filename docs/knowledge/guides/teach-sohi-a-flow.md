---
type: Guide
title: Teach Sohi a Flow (Record)
description: User guide for taught flows, also called Sohi Record (Türkçe - akış öğretme, kayıt, öğretilmiş akış, Sohi'ye göster, kaydet, tekrar çalıştır). How to record a demonstration, review it, save it and run it again by voice or from the Memory page, and what it cannot do yet.
tags: [taught-flows, record, guide, user, öğret, kayıt, akış]
status: draft
generated: { by: "claude/opus-5.5", at: "2026-12-20T06:30:00Z" }
sources:
  - id: concept
    resource: ../architecture/taught-flows.md
    title: How taught flows work inside Sohi
  - id: ui-js
    resource: ../../../public/taught-flows.js
    title: Memory page section
---

This is the guide Sohi reads when someone asks how to teach it a flow ("akış nasıl öğretilir", "Sohi Record nedir"). Sohi explains it in the asker's language. How it works inside is in [Taught Flows](../architecture/taught-flows.md).[^concept]

# What it is

You show Sohi a task once, across one or more apps (for example: read an email in Mail, then start an agent in Orca). Sohi turns the recording into a **taught flow**: a list of activities, each in one app. An activity either repeats your clicks and typing (mechanical) or makes one small decision with the model (decision). Later you say "Run <flow name>" and Sohi does it again.

# Before the first recording

- macOS only. In System Settings, Privacy & Security, give Sohi **Accessibility** and **Input Monitoring**. Without both, recording does not start.
- Sohi never records its own windows, password fields or private browser windows.

# Record, review, save

1. Open the console, Memory page, Taught flows section, and press **Record**. The bar shows REC, the time and how many events were caught.
2. Do the task normally. Press **Pause** while you do something that should not be part of it, then **Resume**.
3. Press **Stop**. Sohi asks "What did you just show?" (optional, one or two sentences help the draft), then press **Review**.
4. Sohi sends the recording to the selected execution provider and shows the review card ("Review the taught flow"): every activity and step, which steps are irreversible (sending, deleting, closing), and text that was typed literally rather than as a `{{placeholder}}`.
5. Fix names, mark steps irreversible, turn fixed text into inputs, then **Save flow**. Nothing is saved before this. **Discard** deletes the recording.

# Run it again

- By voice: "Run <exact flow name>". Sohi asks one "Run <flow>?" card first when the flow clicks, types or calls a tool.
- From the Memory page: the flow's **Run** button.
- During the run Sohi brings each activity's app to the front and finds controls by their role and title, never by screen position. Irreversible steps, Return/Enter, Cmd+W and Cmd+Q ask a card first. If the wrong app is in front, Sohi stops without typing anything.

# What it cannot do yet

- Spoken narration during recording is not transcribed; write the summary after Stop instead.
- Typed text is captured only when you press Return or Tab; text typed and then clicked away from is lost.
- When a control is gone, its activity is marked stale and the flow stops; there is no re-teach button yet, record it again.
- Only common shortcuts replay (copy, paste, find, save, new tab, close tab and a few more).
- Recording controls are on the console Memory page; there is no floating record bar.
- Not yet tried on a live Sohi.app by a person (first live test planned with Arif).

[^concept]: docs/knowledge/architecture/taught-flows.md
[^ui-js]: public/taught-flows.js
