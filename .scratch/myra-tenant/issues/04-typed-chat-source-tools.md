# 04 Typed chat can use read-only source tools
Status: ready-for-agent (coordinate with hover · sohi-orchestration before merge)
Blocked by: 03
Spec stories: 15, 16, 17, 18

## What
The typed planner is offered source tools marked read-only (`readOnlyHint`), so 'which of my leads are late?' works in typed chat as in voice. Write tools stay voice-only or ask through the card.

## Acceptance
- [ ] Engine test: typed planner sees read-only source tools, not write tools.
- [ ] Live: typed 'bugün geciken lead'ler' answers from the panel with links.
