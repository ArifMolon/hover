# Change log

## 2026-12-20

- Bootstrapped the OKF v0.3 `docs/knowledge/` bundle covering architecture overview, brand packs, execution providers, tool catalogue and sources, memory sources, and checks/workflow, grounded in the code on `main`.
- Added `architecture/taught-flows.md` for the Record feature (branch `feat/taught-flows`).
- Merged taught flows to `main`; added `guides/teach-sohi-a-flow.md` (user guide Sohi reads to explain Record) and `operations/adding-ops-and-voice-tools.md` (checklist from the taught-flows retro).
- Rewrote `architecture/memory-sources.md` for the memory router (tickets 01-08): router and actor, owners, Honcho read-write (1 s save plus 0.7 s check, forget by id), notes `Append` into the vault's `Sohi` folder, local fallback, read-then-save (row 60), forget card, refusals, `memory_route` event and trace note.
- `architecture/memory-sources.md`: the classifier chain (ticket 05) is described as built; Refuse and the forget card are marked ticket 07 with what happens today; row 60 keeps only the named project's hits.
- `architecture/memory-sources.md` (close-out fixes): the run path's `memory.write` and story 9 refusal, `need = project` acted on ("Hangi proje?") with `Context.projects` filled from the bound bundles, one `SOURCE_NAMES` list and whole-word `names_project`, model forgets on the job's card, the forget receipt, note names without their lead-in.
- `architecture/memory-sources.md` (close-out review follow-up): typed memory writes leave words that hold a task to the task, a bare project name is a word and the assistant's name is never a project, typed story 6 asks which project, project names are kept with the index build, the typed answer names the memory step done; `OWNER_NAMES` is described as the list it is.
- `architecture/memory-sources.md` (close-out review round 2): project forms (brand as a project, "my X's" never one, a form loses to save and preference cues, record words next to the name) and the answer-shaped and note-words carve-outs of the task gate.
