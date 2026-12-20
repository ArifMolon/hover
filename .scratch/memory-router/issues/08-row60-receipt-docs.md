# 08: Read-then-save to Honcho (row 60), voice receipt, docs

**What to build:** "Proje A'da bu hafta hangi kararları aldık, Honcho'ya da kaydet." reads the project's knowledge, answers, saves a summary to Honcho without a card and says it was saved (or where it fell back). The voice receipt shows the owner from the `memory_route` event. Knowledge docs and the glossary match the new behaviour.

**Blocked by:** 03, 06

**Owner:** agent

**Status:** ready-for-agent

Spec stories: 11, 26. Decision quote (AMB row 60): "A: split: read OKF, answer, write the summary to Honcho without a confirm card, say it was written."

- [ ] `then_save` route: summary = first lines of the clean hits, ≤~600 chars, with project and date, built without a model.
- [ ] Voice receipt shows "Searched Memory · <owner>"; run trace line in the activity view.
- [ ] `docs/knowledge/architecture/memory-sources.md` updated (Honcho read-write, notes Append, router); `okf-validate.sh` clean; GLOSSARY gains owner and router.
- [ ] Test `row_60_reads_knowledge_then_saves_to_honcho`; `no_existing_note_changes_after_all_60_rows` (vault hash before/after running every eval row through the actor with fake sources).
