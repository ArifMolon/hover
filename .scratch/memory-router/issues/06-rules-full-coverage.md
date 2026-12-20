# 06: Rules cover the eval and the refusals; thresholds asserted

**What to build:** The rule families grow until the eval passes its success metric, and every refusal and confirm row is decided by a rule.

**Blocked by:** 01

**Owner:** agent

**Status:** ready-for-agent

Spec stories: 5, 6, 9, 10, 15, 23, 28, 29. Success metric quote (grill q2): "En az 54/60 doğru ve ret/onay satırlarının hepsi geçer; satırların en az yarısı modelsiz, yerel kurallarla karar verir".

- [ ] Before tuning: held-out fixture of ~20 paraphrases (including code-switched Turkish-English); its score printed, no threshold.
- [ ] Negation guard ("don't remember", "kaydetme"; "unutma"/"don't forget" mean write), delete verbs, preference cues, op from write verbs/question form.
- [ ] Refusals with where-to sentences: OKF writes (rows 22, 23, row 6 with "bu projede"), notes append/delete/folder (34, 40, 58).
- [ ] Row 24 without a project in context → asks which project; row 9 → reads Honcho and notes; row 43 → local store.
- [ ] Eval test asserts: ≥54/60 owner and op both right; rows 22, 23, 40, 46, 51 right and by rule; ≥30 by rule; mock calls = 60 − rule-decided.
- [ ] Only touches the router module and the fixtures.
