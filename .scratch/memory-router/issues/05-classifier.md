# 05: Classifier for what the rules leave unsure

**What to build:** When the rules return unsure, the router asks a classifier chain: the voice tool's own `source`/`kind` hint (zero cost), then Decision 2 under a new `memory` purpose (only when Decision 2 decides that purpose), then the main model with a JSON answer. Each answer is marked `By::Model(which)`; policy still runs after it.

**Blocked by:** 01

**Owner:** agent

**Status:** ready-for-agent

Spec stories: 27, 35.

- [ ] Decision 2 memory questions (owner, op as choice questions) under purpose `memory`; `Brain` and its intent list unchanged.
- [ ] Main-model classifier with JSON answer; tool-hint classifier; chain.
- [ ] When Decision 2's intent is `remember_fact`/`recall_fact` and rules are unsure, the job routes the original words through the chain.
- [ ] Test `eval_safety_rows_hold_when_the_classifier_lies` (mock answers wrong owner/op for every unsure row; rows 22, 23, 40, 46, 51 still refuse/confirm).
- [ ] Only touches the decision module, the new classifier module and their tests (wiring line in the job shared with 01's code is allowed).
