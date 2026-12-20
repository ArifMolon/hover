# Change log

## 2026-12-20

- Bootstrapped the OKF v0.3 `docs/lessons/` bundle with four lessons drawn from verified fix commits (`ef27e75`, `071b106`, `09bdadb`, `e3342b9`, `37ef8b7`).

- Added `no-prettier-config.md` (Myra ticket 01).

- Added `fresh-worktree-needs-dist.md` (Myra ticket 05).
- Added `approval-card-takes-run-lock.md`: taught-flow executor held the run lock while asking for approval.
- Added `check-log-path-after-cd.md`: a relative check.sh log path broke after the script's cd into src-rust.
- Added `merge-resolution-skips-fmt.md`: a hand-resolved conflict in tools.rs failed cargo fmt --check after the main merge (Myra Close).
- Added `check-run-sees-later-edits.md`: edits during a check.sh run reach only its later cargo stages (Myra Close).
