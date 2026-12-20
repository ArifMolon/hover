# 05 Kommo work in the browser with a card per change
Status: ready-for-agent
Blocked by: 02
Spec stories: 21, 22, 23, 24, 25, 26

## What
Myra notes (from settings) tell the planner where Kommo lives and how its lead screen is laid out; Myra Agent fills a field, moves a stage or writes a note through the existing desktop path, with the guard's card before each Type/Enter showing lead, field and value. A screen that does not match stops the run. No Kommo API call anywhere (test: no Kommo host in the HTTP client allow list).

## Acceptance
- [ ] Card text names lead, field and new value (test at the review seam).
- [ ] Live on Arif's Mac: one field fill and one stage move on a test lead, recorded in the pilot doc.
- [ ] When taught flows merge: Kommo flows taught and replayed (follow-up ticket if not merged).
