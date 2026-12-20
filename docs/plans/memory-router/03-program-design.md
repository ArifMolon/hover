# Program Design: memory router

## Files
- `src-rust/src/memory/route.rs` (new): pure router: rules, policy, classifier trait, `decide`.
- `src-rust/src/memory/act.rs` (new): carries out a route on `Runtime` (read, write+fallback, forget+approve, refuse, row-60 split).
- `src-rust/src/memory/classify.rs` (new): Decision 2, main model, tool hint, chain.
- `src-rust/src/memory.rs`: `Access::Append`, `save_to`, `search_each`; mod lines.
- `src-rust/src/memory/honcho.rs`: ReadWrite, POST/DELETE conclusions, errors returned; `fake::serve_status`.
- `src-rust/src/memory/obsidian.rs`, `memory/bound.rs`: Append writer in `<vault>/Sohi`; `notes` config key; `Index::stale`.
- `src-rust/src/decision.rs`: `memory` purpose questions.
- `src-rust/src/tools.rs` + `tests/fixtures/tool-catalogue.json`: recall/save through actor, `kind`, new `forget_memory`.
- `src-rust/src/engine.rs`, `engine/preview.rs`, `trace.rs`: run path uses `route::rules`; `memory.forget/refuse`; trace note.
- `public/console.js`, `public/voice-receipts.js`, `public/layout.js`: forget dialog names the source; receipt owner; trace line.
- `tests/memory_router.rs` + `tests/fixtures/memory-router-eval.json` (+ held-out fixture).
- Docs: `docs/knowledge/architecture/memory-sources.md`, `GLOSSARY.md`.

## Types & signatures
```rust
pub enum Owner { Local, Knowledge, Notes, Honcho }
pub enum Op { Read, Write, Delete, Refuse }
pub enum By { Rule(&'static str), Model(&'static str) }
pub struct Route { pub owner: Owner, pub op: Op, pub kind: Kind, pub payload: String,
  pub also_read: Option<Owner>, pub then_save: Option<Owner>, pub need: Option<Need> }
pub enum Verdict { Memory(Route, &'static str), NotMemory, Unsure }
#[async_trait] pub trait Classifier: Send + Sync {
  async fn classify(&self, text: &str, ctx: &Context<'_>) -> Option<(Owner, Op)>; }
pub fn rules(text: &str, ctx: &Context) -> Verdict;
pub async fn decide(text: &str, ctx: &Context<'_>, c: &dyn Classifier) -> Option<(Route, By)>;
impl Runtime { pub(crate) async fn handle_memory(&self, said: &str, ctx: Context<'_>,
  c: &dyn Classifier, approve: &dyn sources::Approve) -> Result<Value>; }
impl Sources { pub(crate) async fn save_to(&self, local: &Local<'_>, name: &str, text: &str) -> Result<Value>;
  pub(crate) async fn search_each(&self, local: &Local<'_>, r: &Redactor, q: &str, names: &[&str])
    -> Vec<(String, Result<Vec<Hit>>)>; }
```

## Call stack
- Voice: `run_voice` → `recall`/`save`/`forget` handler → `Runtime::handle_memory(hint)` → `route::decide` → `act` → `Sources::{recall, save_to, search_each, forget}`; route stripped → `memory_route` event.
- Run: `run_inner` → `preview` (`route::rules`) → `Job::process` → `handle_memory(Hint::Intent)` with `Job::review` as approver → trace note.
- Console: `forget` by id → `Sources::forget` (dialog names source).

## Test plan
See spec Testing Decisions; key: `eval_scores_54_safety_rows_pass_30_by_rule`, `eval_safety_rows_hold_when_the_classifier_lies`, `note_names_never_escape_or_overwrite`, `no_existing_note_changes_after_all_60_rows`, `forget_card_lists_both_sources_and_deletes_after_yes`, `honcho_down_keeps_it_locally_and_says_so_tr_en`, `old_file_without_notes_still_loads`.

## Least confident
1. `Access::Append` for notes instead of ReadWrite (ReadWrite would let console forget delete notes).
2. Honcho observer = observed = configured peer (body verified; observer choice not).
3. Voice `memory_route` event has no callId; UI attaches to the latest memory receipt.
4. A second Decision 2 call in the run path after `remember_fact`/`recall_fact` when rules are unsure.
5. Rule coverage target (~45 rows) risks overfitting; held-out fixture watches it.
6. Row-60 summary built without a model.
7. Vault found by name depends on a finished scan; cold start falls back to local.
