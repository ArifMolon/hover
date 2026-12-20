# Memory router: product grilling

Summary: Sohi's memory router sends each memory request to its owner (local store, OKF knowledge, Obsidian notes, Honcho) and picks the operation: read, write, delete after a confirm, or refuse. Scope is reads, Honcho writes, new Obsidian notes in a `Sohi` folder and a confirmed delete across the local store and Honcho. Success is measured on the 60-row eval set. Grill session 20261220-054448, 2026-12-20. Inputs: my-docs/research/memory-router-eval.md, my-docs/grills/memory-router-amb.md. No PDF source (my-docs/grills/sohi-pdf-reader.md).

## Terms
- **owner**: the source a memory request should go to: Honcho, OKF (knowledge, read only), Obsidian (notes), local store. Avoid: hedef.
- **router**: the layer that picks each memory request's owner and operation (read, write, delete, refuse); local rules first, a cheap classifier only when they cannot decide. Avoid: yönlendirici model.
- **eval set**: 60 synthetic utterances, each with its expected owner and operation. Avoid: test verisi.
- **confirm card**: the existing review card that lists matches and their sources before an irreversible action. Avoid: popup.
- **path traversal**: a file name whose parts (`../`) write outside the target folder.

## Why
Today the main model picks the source through `recall_memory`'s `source` argument and every write goes to the local store. Arif labelled the 10 ambiguous eval rows; the router turns those labels and the other 50 rows into behaviour.

## Locked decisions

### q1: scope of the first version (multi)
**A, B, C, D accepted (the recommendation).**

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| **A route reads; refuse OKF writes and say where they can go** | good | good | good | good |
| **B Honcho writes: preferences; row-60 split (read OKF, write summary to Honcho without a card)** | good | good | mixed | good |
| **C Obsidian: new notes only, in the default vault's `Sohi` folder** | good | good | mixed | good |
| **D forget: search local store and Honcho, confirm card, delete from both** | good | good | poor | good |
| E change existing Obsidian notes (daily-note append, delete note, new folder: rows 34, 40, 58) | good | mixed | poor | good |

Rejected: E breaks the row-37 rule that existing notes are never touched; rows 34, 40 and 58 count in the eval as "out of scope, refuse politely". Weakest axis of the pick: risk. D deletes irreversibly from Honcho, which Claude Code also reads; B writes there without a card.

### q2: success
**A accepted: at least 54/60 correct, every refuse/confirm row passes (22, 23, 40, 46, 51), at least half of the rows decided by local rules without a model call.**

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| **A ≥54/60, refuse/confirm all pass, ≥30 rule-decided** | good | good | good | good |
| B 60/60 | good | mixed | mixed | poor |
| C ≥48/60 | mixed | mixed | poor | good |

Measured by an offline test inside `cargo test`: owner and operation scored separately, model calls counted. Rejected: B invites overfitting to 60 sentences; C lets safety rows slip. Known gap: no code-switched Turkish-English rows.

## Routine choices
- q3 naming the source: **C (Arif's pick, against A)**: Sohi never says which source answered; the on-screen trace shows it. This also overrides row 9's "say which answered": row 9 reads Honcho and Obsidian, and the trace names the source.
- q4 target source off or unreachable: **A**: write to the local store and say so ("Honcho kapalıydı, buraya kaydettim"); on a delete, say what was deleted and what could not be.
- q5 Claude Security scan at Close: **no** (Arif: "hayır").

## Verified facts
- `recall_memory` takes an optional `source` (one of `local`, `knowledge`, `notes`, `honcho`); `save_memory` always writes to the local store (`Sources.write = None`) (src-rust/src/tools.rs, src-rust/src/memory.rs).
- Honcho 3.6.2 has `POST` and `DELETE` for conclusions (my-docs/grills/memory-router-amb.md).
- Decision 2's intent labels already include `remember_fact`, `recall_fact`, `save_workflow` (src-rust/src/decision.rs).

## Risks
- Honcho writes without a card and Honcho deletes reach Claude Code's memory; customer-project facts can move there through row-60-style requests.
- First vault write path: file names come from user text (path traversal, collisions).
- A fallback write to the local store never reaches Honcho; Claude Code sessions will not see it.

## Deferred
- Editing existing Obsidian notes (rows 34, 40, 58). Reopens if Arif asks for daily-note appends.
- PDF / `documents` source (cancelled).

## Open threads
None.
