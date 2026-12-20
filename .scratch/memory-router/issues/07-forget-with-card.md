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
