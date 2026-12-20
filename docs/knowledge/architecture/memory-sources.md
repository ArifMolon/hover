---
type: Architecture
title: Memory Sources
description: Memory router and actor over four sources - the local SQLite store, read-only project knowledge (OKF), Obsidian notes (new notes only, in the vault's Sohi folder) and read-write Honcho - with local fallback, refusals the actor carries out, and a forget card.
tags: [memory, router, okf, obsidian, honcho, seam]
status: stable
generated: { by: "claude-opus-5.5/arf", at: "2026-12-20T12:00:00Z" }
sources:
  - id: memory-rs
    resource: ../../../src-rust/src/memory.rs
    title: Memory source seam
  - id: route-rs
    resource: ../../../src-rust/src/memory/route.rs
    title: Memory router (rules, classifier seam, policy)
  - id: act-rs
    resource: ../../../src-rust/src/memory/act.rs
    title: Memory actor (read, write with fallback, read-then-save)
  - id: classify-rs
    resource: ../../../src-rust/src/memory/classify.rs
    title: Classifier chain for what the rules leave unsure
  - id: bound-rs
    resource: ../../../src-rust/src/memory/bound.rs
    title: Bound folder config and scanner
  - id: local-rs
    resource: ../../../src-rust/src/memory/local.rs
    title: Local SQLite memory adapter
  - id: okf-rs
    resource: ../../../src-rust/src/memory/okf.rs
    title: Project knowledge (OKF) adapter
  - id: obsidian-rs
    resource: ../../../src-rust/src/memory/obsidian.rs
    title: Obsidian notes adapter
  - id: honcho-rs
    resource: ../../../src-rust/src/memory/honcho.rs
    title: Honcho memory adapter
  - id: tools-rs
    resource: ../../../src-rust/src/tools.rs
    title: Voice memory tools and the memory_route event
  - id: probe
    resource: ../../../src-rust/examples/route_probe.rs
    title: Router probe example
  - id: spec
    resource: ../../../.scratch/memory-router/spec.md
    title: Memory router spec (forget card, stories 18-21 and 36)
---

A memory request is routed before it is carried out. The **router** (`src-rust/src/memory/route.rs`) decides a `Route { owner, op, kind, payload, also_read, then_save, need }` from the words; the **actor** (`src-rust/src/memory/act.rs`) carries it out on the runtime through the `MemorySource` seam in `src-rust/src/memory.rs`.[^route-rs][^act-rs][^memory-rs]

# Router

- **Owners**: `local` (what Sohi did, saved workflows, facts Sohi stored), `knowledge` (a project's OKF knowledge), `notes` (Obsidian vaults), `honcho` (what the user's assistants learned about the user). **Ops**: `read`, `write`, `delete`, `refuse`.[^route-rs]
- Local rules run first on folded text (`İ`/`ı` as `i`) and return memory, not memory, or unsure. Order: negation guard ("don't remember", "kaydetme"; "unutma"/"don't forget" mean write), delete verbs, named owner cues, preference cues, then the op from write verbs or question form. Only an unsure request goes to a `Classifier` chain (`src-rust/src/memory/classify.rs`), cheapest first; the first answer wins and "not memory" ends it. Voice: the tool's own hint, then Decision 2 (`memory` purpose, `2.2s`). Run path: Decision 2, then the main model (`8s`). A Decision 2 answer below `0.7` confidence passes to the next link.[^route-rs][^classify-rs]
- Every decision carries `By::Rule(name)` or `By::Model(name)`.[^route-rs]
- Probe a sentence before you change a rule: `cargo run -q --example route_probe -- [--projects "a,b"] "<sentence>"` (in `src-rust/`) prints the rules' owner, op and rule name and the run-path preview route, with no model.[^probe]
- Source names (`honcho`; `obsidian`, `vault`, `journal`, `note(s)`, `notlar`, `notum`, `notu`, `nota`; `glossary`, `lesson`, `bundle`, `okf`, `knowledge`) are one list, `OWNER_NAMES` in `route.rs`. The chain's guard (`named_sources`: a model may not move the words to a source they do not name), the run path's refusal and forget gates and the rules' `NAMED_SOURCE` (a named source with an unknown verb is unsure) use it; the rules' owner choice (`named_owner`) keeps its own cues (`HONCHO`, `KNOWLEDGE`, `NOTES`), so a new source word goes in both. A project is named by its words, whole and in order (`names_project`): "Proje A'da" names `Proje A`, "happen" does not name `app`. A bare project name is a word ("What do I prefer when I travel?"). It picks project knowledge with a knowledge cue, or as a project: next to "project"/"proje" ("travel projesinde", "in the travel project"), with `'s` before a knowledge noun ("örnek-app's deploy", "travel's glossary"), with a Turkish suffix ("Proje A'da"), or with a record word next to it and the user not the subject ("conventions documented for travel"). "My teacher's" is a person's, never a project form. A project form with no knowledge cue loses to a save command (save, remember, kaydet, hatırla, not al) and to preference and personal cues ("Remember that örnek-app's deploy is on Friday." is a local save). The assistant's own name (`sohi`, `hover`, the brand) bare or as an address ("Sohi, …", "Sohi'den … istiyorum") names no project; in a project form ("Sohi projesinde", "Hover'ın glossary'sinde", "hover's decisions") it names that project, and `sohi`/`hover` stay in the "Hangi proje?" list.[^route-rs][^classify-rs]
- **Context**: `projects` are the bound OKF bundles' project folders (`MemorySource::projects`, from `okf.rs`, kept with each index build and read without starting a scan; empty until the first scan ends), filled at every entry point (voice recall and save, the run path and its MCP refusal, the chain, the console save). A project knowledge read that names no project, with two or more projects in context, sets `need = project`.[^route-rs][^okf-rs]
- **Policy** runs last on rule and model answers alike: a knowledge write or delete, and a notes delete, append or new folder, become `refuse`, and the route carries a sentence in the language asked that says where the thing belongs (the project's own knowledge, written by hand; Obsidian itself; or a new note in `Sohi`). Who says it today: see **Refuse** below.[^route-rs]

# Actor

- **Read**: asks the owner and the route's `also_read` source; an owner that is not on reads the local store instead. A recall that names no source reads every source, as before the router. A route with `need = project` reads nothing while any project is bound: it answers "Hangi proje? <names>" / "Which project? <names>" (spec story 6), and the trace ends ` · asked which project`.[^act-rs]
- **Write**: goes to the owner with `Sources::save_to`. An owner that is off, cannot take a write, fails or is slow leaves the words in the local store itself (never a configured write source), and the message says so in the words' language ("Honcho'ya ulaşamadım, bu cihaza kaydettim." / "Honcho was unreachable, so I kept it on this device."). "Remember this" saves the last chat answer, or asks when there is none. A new note leaves its lead-in out ("Make a note of the rate limit we saw today." is the note "The rate limit we saw today").[^act-rs][^memory-rs][^route-rs]
- **Read, then save** (eval row 60, "Proje A'da bu hafta hangi kararları aldık, Honcho'ya da kaydet."): the router searches for the words without the save phrase. The read is answered, then a summary is saved to `then_save` (Honcho) with no confirm card. Only hits of the project the words name are kept (a project's words, in order, among the request's: "Proje A'da" names `A`); when the words name none of the hits' projects, the answer stays and nothing is saved. The summary is built without a model: a `Project <name>, <YYYY-MM-DD>:` line and the first line of each clean hit, at most `600` characters. The reply says how many matches it found and that the summary was saved, or where it fell back; a read that finds nothing saves nothing, and a save that fails everywhere keeps the answer; both say so.[^act-rs][^route-rs]
- **Forget** (spec stories 18-21 and 36): "forget" (voice `forget_memory`, a `save_memory` that opens with forget, or a typed delete that names a memory word) searches the local store and Honcho with `Sources::search_each`, which keeps each source's failure and masks a guarded hit instead of dropping it, so a fact holding a secret is still found and shown masked. The confirm card lists every match with its source ("Bu cihaz: …", "Honcho: …"), up to 6 per source at about 140 characters each, with "N more, not listed" and "could not be searched" lines first so the card fits its 2000-character limit. Declining, a timeout or an approver error deletes nothing; after a yes each listed match is deleted with `Sources::remove` and the reply says what was deleted, not found or failed per source. Before a Honcho delete the conclusion is read and refused unless its observer and observed are the configured peer. A bare "forget it" inside another request deletes and saves nothing. The console's forget dialog names the hit's source.[^spec][^memory-rs][^act-rs]
- **Refuse**: the actor carries out a refusal from a rule or a model: it writes nothing anywhere and says the policy's where-to sentence in the language spoken (writes to project knowledge, deletes or edits of existing notes, folders in a vault). Typed, "Bu projede commit mesajlarını İngilizce yaz." is refused like spoken; a file in the project ("README") stays the file tools' work.[^act-rs][^classify-rs]

# Entry points and trace

- Voice: `recall_memory` and `save_memory` call the actor; the model's `source` / `kind` is a hint a rule overrides. The route is removed from the tool result before the speech model sees it and emitted as a `memory_route` event (`owner`, `op`, `by`, `name`, optional `also_read`, `fallback`, `then_save`); the voice receipt in the widget and in the console shows the owner and a second source ("Searched Memory · Project knowledge · saved to Honcho", "Forget Memory · this device and Honcho"); every memory tool's result clears the pending route. Sohi does not say which source answered a read.[^tools-rs][^act-rs]
- Run path (typed or a task): the router's rules decide in preview and in the job; route names are `memory.recall`, `memory.save` (the old "remember …" command), `memory.write` (a rule-decided write whose words clearly ask memory: a stated preference such as "Bana kısa cevap ver.", a new note asked for by name, or a memory verb or named source; words that also hold a task stay the task's: an app or a setting as the target, a verb that does work, running, files, or another notes app such as "Notes.app"; "use"/"kullan" about answers ("use bullet lists in your answers", "cevaplarda emoji kullanma") and the words after "make a note to/that" or "not al", up to a second clause ("and"/"then"/"ve"/"sonra" + work), are not a task; a local save keeps the "remember …" command), `memory.forget` and `memory.refuse`. A project question that names none, with two or more projects bound and no task in it ("Hangi servis hangi bundle'a bağlı?"), is read on the run path too, so it asks which project. The typed answer's `route` names the memory step carried out, also for a step Decision 2 decided (a model forget is `memory.forget`). Words Decision 2 reads as a memory intent that the rules leave unsure go through the classifier chain; a read, write or refusal it decides is carried out, and a delete shows the forget card on the job's own review. Each step adds a trace `memory` note, `<owner> · <op> · local rule <name>` (or `model <name>`), with ` · local store fallback` when it fell back; the widget feed and the console's answer and history show these as a `Memory:` line under the reply, and a typed read that also saved shows its sentence after the hits.[^act-rs]
- MCP clients cannot reach memory.[^tools-rs]

# Seam Safeguards

- `SOURCE_NAMES` lists `local`, `knowledge`, `notes`, `honcho`. Access levels: `ReadWrite`, `ReadOnly`, and `Append` (creates new items, never forgets one; its hits stay read-only).[^memory-rs]
- Outside sources run with a `SOURCE_LIMIT` of `2s` for recall and save, `BODY_CHARS = 1200`, and `ID_CHARS = 200`.[^memory-rs]
- An outside source that fails, times out, or returns guarded text is omitted from a plain recall so it cannot break local recall.[^memory-rs]
- Outside hits from a source that is not `ReadWrite` are marked `read_only: true`.[^memory-rs]
- Only the app's own data folder enables bound outside sources (`Sources::for_dir`); tests and other folders bind none, and an isolated profile disables default folders and default Honcho.[^memory-rs]

# Configuration and Scanning

`src-rust/src/memory/bound.rs` loads `memory-sources.json` from the data folder (`deny_unknown_fields`).[^bound-rs] When missing in a non-isolated build, defaults are `~/Projects` and `~/Documents/R&D` for folders, `http://localhost:8000` (workspace `hermes`, peer `arif`) for Honcho, and vault `my-brain`, folder `Sohi` for new notes. An optional `notes: {vault, folder}` sets the note target; `notes: null` turns note writing off; an old file without `notes` loads unchanged.[^bound-rs]

The scanner skips symbolic links, hidden folders, `node_modules`, `target`, `dist`, `build`, excluded paths, and linked git worktrees (`.git` file whose `gitdir:` contains `.git/worktrees/`), while keeping git submodules (`.git/modules/`).[^bound-rs] Finished scans refresh at most once per `60s`.[^bound-rs]

# Adapters

- **`local`** (`src-rust/src/memory/local.rs`): `ReadWrite` adapter over Sohi's own SQLite store with optional embeddings; the fallback for every write that cannot reach its owner.[^local-rs]
- **`knowledge`** (`src-rust/src/memory/okf.rs`): read-only adapter over OKF bundles (`docs/knowledge/` containing `index.md`) under bound folders; caps at `400` files/bundle, `256 KiB`/file, depth `4`, returning up to `5` hits, each starting `Project <name>: <title>`. Sohi never writes OKF.[^okf-rs]
- **`notes`** (`src-rust/src/memory/obsidian.rs`): reads Obsidian vaults directly from disk (title, frontmatter `tags`/`aliases`, body; `2000` files/vault, `256 KiB`/file, depth `10`, up to `5` hits). With a note target it is `Append`: a save creates a new Markdown file in `<vault>/Sohi`, named by a slug of the title (at most `80` characters, no separators, `..` or leading dot; empty becomes `Not <date time>`), with create-new semantics and a numeric suffix on collision. The folder is created when missing, must not be a symlink and must sit right inside the vault. It never edits, overwrites or deletes an existing note. Without a target it is `ReadOnly`.[^obsidian-rs]
- **`honcho`** (`src-rust/src/memory/honcho.rs`): `ReadWrite` HTTP adapter over the peer's conclusions. Recall has a `1500 ms` limit and returns up to `5` hits (errors are returned; the seam turns them into no hits for a plain recall). Save posts one conclusion with the configured peer as observer and observed, within `SAVE_LIMIT = 1s`; a POST that times out is checked once with a `0.7s` query (`CHECK_LIMIT`) before it counts as failed. Forget deletes the conclusion by id; `404` means not found. A background peer card (`CARD_LIMIT = 5s`, refreshed every `600s`, capped at `PROFILE_CHARS = 400`) is the session profile summary.[^honcho-rs]

[^memory-rs]: src-rust/src/memory.rs — `SOURCE_NAMES`, `Access`, `MemorySource`, `Sources::{for_dir, recall, save_to, search_each, remove}`, `SOURCE_LIMIT`, and outside-source isolation.
[^route-rs]: src-rust/src/memory/route.rs — `Owner`, `Op`, `Route`, `Context`, `rules`, `decide`, `policy`, `Classifier`, `SOURCE_NAMES`, `named_sources`, `names_project`, `clear_write`.
[^act-rs]: src-rust/src/memory/act.rs — `handle_memory`, `read_memory` (with `then_save` and `summary`), `save_memory`, `write_memory`, `save_or_forget`, `forget_said`, `forget_route`, `refuse_memory`, trace notes.
[^bound-rs]: src-rust/src/memory/bound.rs — `memory-sources.json` schema, defaults (`DEFAULT_NOTES`), `SKIPPED`, `FRESH`, and `worktree()` filter.
[^local-rs]: src-rust/src/memory/local.rs — `Local` `ReadWrite` adapter over `Store`.
[^okf-rs]: src-rust/src/memory/okf.rs — `knowledge` adapter limits, matching behavior and `projects`.
[^obsidian-rs]: src-rust/src/memory/obsidian.rs — `notes` adapter limits, `write_note`, and note naming.
[^honcho-rs]: src-rust/src/memory/honcho.rs — `honcho` adapter limits (`RECALL_LIMIT`, `SAVE_LIMIT`, `CHECK_LIMIT`), save, forget, and background profile card.
[^classify-rs]: src-rust/src/memory/classify.rs — `Chain::voice`, `Chain::models`, `SURE`, `route_unsure` (forgets on the approver's card).
[^tools-rs]: src-rust/src/tools.rs — `recall_memory` / `save_memory` handlers and the `memory_route` event in `run_voice`.
[^spec]: .scratch/memory-router/spec.md — forget card behaviour (stories 18-21, 36).
[^probe]: src-rust/examples/route_probe.rs
