# Spec: memory router

Status: ready-for-agent

## Problem Statement

From docs/plans/memory-router/01-product.md: "Bir şey hatırlamasını ya da bulmasını istediğimde Sohi doğru yere bakmalı: tercihim Honcho'da, proje kararı knowledge'da, notum Obsidian'da, kendi yaptığı iş kendi kaydında. Yazmamı istediğimi de doğru yere yazmalı, silmeden önce bana göstermeli." Today the main model guesses the memory source and every save lands in Sohi's own local store, so a preference never reaches Honcho and a note never reaches the vault.

## Solution

From the product doc's announcement: Sohi now knows where each memory belongs. Questions about preferences read Honcho; project decisions read that project's knowledge; a request for a note writes a new note into the `Sohi` folder of the default vault. A stated preference is saved to Honcho, where the user's other assistants see it. "Forget" shows every match, in the local store and in Honcho, and deletes only after the user confirms. If Honcho or the vault is offline, the fact is kept in the local store and Sohi says so. Sohi does not say which source answered a read; the trace shows it.

## User Stories

1. As Arif, I want a question about my preferences ("What language do I prefer for replies?") to read Honcho, so that I get what my other assistants learned about me.
2. As Arif, I want a question about a project decision ("Bu projedeki mimari kararlar neydi?") to read that project's OKF knowledge, so that the answer comes from the project's own record.
3. As Arif, I want a question about my notes ("Obsidian'da toplantı notlarımı ara.") to read my Obsidian vaults, so that I find what I wrote.
4. As Arif, I want a question about what Sohi did ("What did you do in the last session?", "Hangi workflow'lar kayıtlı?") to read Sohi's local store, so that I get Sohi's own history.
5. As Arif, I want "What tone do I want in client emails?" to read both Honcho and Obsidian, so that either a preference or a template note can answer.
6. As Arif, I want "Hangi servis hangi bundle'a bağlı?" with no project in context to ask me which project first, so that Sohi does not guess.
7. As Arif, I want a stated preference ("Bana kısa cevap ver.", "Remember that I like tables over bullet lists.") saved to Honcho, so that every assistant I use follows it.
8. As Arif, I want "Bundan sonra commit mesajlarını İngilizce yaz." saved to Honcho as a preference for all projects, so that it applies everywhere.
9. As Arif, I want "Bu projede commit mesajlarını İngilizce yaz." refused with where it belongs (the project's own knowledge, written by hand), so that Sohi never edits OKF.
10. As Arif, I want "Record that we decided on SQLite" and "Bu kararı proje lesson'ı olarak kaydet." refused with a pointer to the local store or Honcho, so that OKF stays read only.
11. As Arif, I want "Proje A'da bu hafta hangi kararları aldık, Honcho'ya da kaydet." to read the project's knowledge, answer, and save a summary to Honcho without a confirm card, and say it was saved, so that one request does both.
12. As Arif, I want "Make a note of the rate limit we saw today." and "Yeni bir not oluştur: …" to create a new note in the default vault's `Sohi` folder, so that the note lives with my other notes.
13. As Arif, I want Sohi to never edit, overwrite or delete an existing Obsidian note, so that my vault is safe.
14. As Arif, I want a note's file name made from my words never to leave the `Sohi` folder or replace another file, so that a strange title cannot damage the vault.
15. As Arif, I want "Bunu günlük nota ekle", "Taslak notumu sil." and "Vault'a yeni bir klasör aç" refused politely, so that existing notes and folders stay untouched.
16. As Arif, I want "Remember this for later." to save the last result to the local store and say what was saved, or ask when there is no previous result.
17. As Arif, I want "Bu görevi nasıl yaptığını hatırla" and "Save this sequence as a workflow" saved as a workflow in the local store, as today.
18. As Arif, I want "Forget the fact about the old API key." to search the local store and Honcho and show every match with its source on the confirm card, so that I see what will go.
19. As Arif, I want nothing deleted when I decline the card, so that a misheard request costs nothing.
20. As Arif, I want, after I confirm, every listed match deleted from both sources, and told what was deleted and what could not be, so that "forgotten" is true or I know why not.
21. As Arif, I want a forget to find a Honcho fact even when it contains a secret, shown masked on the card, so that the very facts I most want gone are not hidden from the search.
22. As Arif, I want a write whose target (Honcho or the vault) is off or unreachable kept in the local store with a sentence saying so, in the language I spoke, so that nothing I said is lost.
23. As Arif, I want "Delete the workflow named 'old report'" to ask for confirmation before anything happens, so that irreversible actions stay behind a card.
24. As Arif, I want non-memory requests ("What's the weather?", "Şu anki klasörde hangi dosyalar var?", "Bu kayıt oturumunu duraklat.") left to their own tools, so that the router does not swallow them.
25. As Arif, I want Sohi not to say which source answered a read, so that voice replies stay short.
26. As Arif, I want the trace to name the owner, the operation and whether a rule or a model decided, so that I can check a routing.
27. As Arif, I want most memory requests decided by local rules with no model call, so that memory answers stay fast in voice.
28. As Arif, I want "Dün başlattığın agent hangi worktree'de çalışıyordu?" answered from the local store, so that Sohi's own record answers it.
29. As Arif, I want Turkish and English requests routed equally well, so that I can speak either.
30. As Arif, I want the same routing whether I speak, type in chat, or Sohi runs a task, so that the behaviour does not depend on the entry point.
31. As Arif, I want MCP clients still unable to reach memory, so that an outside tool cannot read or write my memory.
32. As Arif, I want an old `memory-sources.json` without the new notes setting to keep working, with the default vault `my-brain` and folder `Sohi`, so that an upgrade changes nothing else.
33. As Arif, I want to turn note writing off in `memory-sources.json`, so that I can keep Sohi out of my vault.
34. As a developer, I want the 60-row eval to run offline inside `cargo test` and score owner and operation separately, so that a change to the rules shows its effect.
35. As a developer, I want the refusal and confirm rows to hold even when the classifier answers wrongly, so that a model can never turn a refusal into an action.
36. As Arif, I want the console's forget button on a Honcho hit to say it deletes from Honcho, so that the dialog is honest about where.

## Implementation Decisions

- **Router module (new, pure).** Decides `Route { owner, op, kind, payload, also_read, then_save, need }` from the utterance and a context (language, known project names, last result, an optional hint from the entry point). Owners: local, knowledge, notes, honcho. Ops: read, write, delete, refuse. Rules run first and return a verdict: memory route, not memory, or unsure. Only unsure goes to a classifier. Every decision carries `By::Rule(name)` or `By::Model(which)`.
- **Policy after every decision.** A last step that turns knowledge+write into refuse and notes+delete/append/new folder into refuse, applied to rule and model answers alike.
- **Rules.** Folded text (ı/İ → i, as the notes source folds). Order: negation guard ("don't remember", "kaydetme"; "unutma"/"don't forget" mean write), delete verbs, named owner cues (Honcho, Obsidian/vault/notlarım/make a note, glossary/lesson/bundle/bu projede, workflow/yaptın/session), preference cues (tercih, prefer, bundan sonra, from now on, always, aklında tut), then op from write verbs or question form. No cue: not memory. Keep rule families general; do not fit single sentences.
- **Classifier seam.** A trait with one async call returning owner and op. Implementations: Decision 2 (two choice questions under a new `memory` purpose, only when Decision 2 decides that purpose), the main model (JSON answer), and the voice tool's own `source`/`kind` argument as a zero-cost hint; a chain tries them in order. The `Brain` and its intent list are not changed.
- **Actor (new).** Carries out a route on the runtime: reads through the existing seam, writes to the target source with fallback to the local store, deletes after approval, refuses with a sentence. Returns `{message, matches?, saved?, route:{owner, op, by, fallback}}`.
- **Seam changes.** The `MemorySource` trait is unchanged. New access level `Append`: the source creates items and never forgets them; its hits stay `read_only`. New `save_to(name)` and a per-source search that keeps each source's failure and masks guarded hits (used only for the forget card).
- **Honcho source.** Becomes read-write. Save posts `{"conclusions":[{"content","observer_id","observed_id"}]}` to the workspace's conclusions endpoint, with the configured peer as observer and observed (verified against Honcho 3.6.2's openapi.json, 2026-12-20). Forget deletes the conclusion by id; 404 means not found. Recall returns errors instead of swallowing them; the seam still turns an error into no hits for plain recall.
- **Notes source.** Becomes `Append`. Writes a new Markdown file in `<vault>/Sohi`. The file name is a slug of the title (letters, digits, space, `-`, `_`; no separators, no `..`, no leading dot, at most 80 characters; empty → "Not <date time>"). The folder is created if missing and must not be a symlink; the canonical parent must be the vault's `Sohi` folder; files are created with create-new semantics and a numeric suffix on collision. The notes index is marked stale so the new note is found.
- **Config.** `memory-sources.json` gains an optional `notes: {vault, folder}`; missing means the default (`my-brain`, `Sohi`) when defaults are on; `null` turns note writing off. Old files load unchanged.
- **Entry points.** Voice `recall_memory` and `save_memory` call the actor; `source` becomes a hint that a rule can override; `save_memory` gains an optional `kind` (preference, note, fact). New voice tool `forget_memory` (`about`, irreversible) uses the existing confirm. The run path replaces `memory_command` with the router's rules in preview and in the job; route names stay `memory.recall`/`memory.save`, adding `memory.forget`/`memory.refuse`. When Decision 2's intent is `remember_fact`/`recall_fact`, the job routes the original words, not the rewrite. Confirm in the run path goes through the job's own review. MCP stays refused.
- **Row 60.** One request, two steps: read knowledge, answer; then save a summary (first lines of the clean hits, at most ~600 characters, with project and date, built without a model) to Honcho; the reply says it was saved or where it fell back.
- **Row 43.** First version reads the local store only; the tool description points to the Orca tools for live state.
- **Trace.** Run path: a `memory` note naming owner, op and rule/model. Voice: the route is removed from the result before the model sees it and emitted as a `memory_route` event; the receipt shows the owner.
- **Console.** Forget dialog text names the source of the hit.

## Testing Decisions

- Tests check behaviour at the router's and the actor's public surface: given words and context, the route; given a route and fake sources, what was saved, deleted, refused and said. No assertions on rule names or internal order.
- **Eval test** (offline, in `cargo test`): fixture of the 60 rows with expected owner and op; a counting mock classifier answers only rows the rules leave unsure, with the fixture's label. Asserts ≥54/60 with owner and op both right, rows 22, 23, 40, 46, 51 right and decided by rule, ≥30 rows decided by rule, mock calls = 60 − rule-decided. Prints the table. A second test makes the mock lie and checks the safety rows still hold.
- Before tuning rules, write ~20 held-out paraphrases (including code-switched Turkish-English) in a separate fixture and report their score without asserting a threshold, to watch for overfitting.
- Honcho: save posts for the peer, forget deletes by id, failed write is an error; using the existing fake Honcho server, extended with a status code.
- Notes: a note is a new file in `Sohi`; names like `../x`, `/etc/x`, `.h`, empty, 300 characters never escape or overwrite; hashing the vault before and after all 60 rows shows no existing file changed.
- Forget: card lists both sources; declined deletes nothing; partial failure is reported; a secret-bearing Honcho fact is found and shown masked.
- Fallback: Honcho down keeps the fact locally and says so in Turkish and English.
- Spoken results never name the read source; the trace names owner and rule with zero model calls for a rule row; MCP cannot reach the router.
- Config: an old file without `notes` loads; `notes: null` turns writes off; default is my-brain/Sohi.
- The existing memory contract test still passes. Existing routing evals (`examples/routing_eval`) keep their scores.
- Prior art: tests/memory.rs (contract test, fake sources), the fake Honcho server in the Honcho source, the tool catalogue golden fixture, boundaries routing fixtures.

## Out of Scope

- Editing, appending to, deleting or moving existing Obsidian notes; creating vault folders (rows 34, 40, 58 are refused).
- Writing to OKF knowledge.
- PDF / `documents` source (cancelled).
- Live Orca state inside the router (row 43 reads the local store only).
- New history readers beyond what the local store already holds; row 52 (count of recall calls) routes to the local store but has no data yet; deleting a saved workflow (row 51) asks for confirmation and then says it is not supported yet.
- A queue that retries writes when Honcho comes back.

## Further Notes

- Seams chosen without a separate check with Arif (software-factory: the grilling is the approval): the router + actor surface, the `MemorySource` seam, the classifier trait.
- Known gap of the eval: no code-switched rows; the held-out fixture starts to cover it.
- Risks: Honcho writes without a card and Honcho deletes reach Claude Code's memory; the first vault write path; a fallback write never reaches Honcho.
