# 07: Forget shows every match from local and Honcho, deletes after yes

**What to build:** "Forget the fact about the old API key." searches the local store and Honcho, shows every match with its source on the existing confirm card (secret-bearing facts found and shown masked), deletes from both only after yes, and reports what was deleted, not found or failed per source. Declining deletes nothing. The console forget dialog names the source.

**Blocked by:** 03, 06

**Owner:** agent

**Status:** ready-for-agent

Spec stories: 18, 19, 20, 21, 23, 36. Decision quote (AMB row 46): "C (Arif's pick, against the recommendation A): search local store and Honcho, show matches, confirm, then delete from both, the Honcho conclusion included."

- [ ] New voice tool `forget_memory` (`about`, irreversible) using the existing confirm; catalogue golden updated.
- [ ] Run path: `memory.forget` route; approval through the job's own review (not `Runtime::confirm`).
- [ ] Card: one line per match with source ("Bu cihaz: …", "Honcho: …"), within the card's detail limit; a failed Honcho search is stated.
- [ ] Row 51 (delete workflow): confirm, then "not supported yet".
- [ ] Console forget dialog text names the hit's source.
- [ ] Tests: `forget_card_lists_both_sources_and_deletes_after_yes`, `forget_declined_deletes_nothing`, `forget_reports_partial_failure`, `forget_finds_a_secret_bearing_honcho_fact_masked`.
- [ ] (added after ticket 02) The actor carries out `Refuse`: a write the policy refuses (rows 22, 23, row 6 with "bu projede", rows 34, 40, 58) is not saved anywhere; the reply is the router's where-to sentence (TR/EN, from ticket 06). Test per row family.
- [ ] (added after ticket 02) "Forget X" said to `save_memory` goes to the forget flow, not stored as a fact.
- [ ] (added after ticket 02) The console's "memory" save (shell.rs) goes through the actor like voice and typed saves.
- [ ] (from R06 review L2) A bare "forget" inside a non-memory sentence ("Forget it, just close the window.") never deletes: the card shows no match or the route is not memory; test.
- [ ] (from R06 review I1) The typed run path's old `memory_command` no longer saves "Remember to <task>" (a to-do, not a fact); route it like `rules` does; test.
