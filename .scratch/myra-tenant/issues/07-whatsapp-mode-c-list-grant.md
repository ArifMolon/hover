# 07 WhatsApp mode C: follow-up list with one approval and a daily cap
Status: ready-for-agent
Blocked by: 06
Spec stories: 29, 30, 31, 32

## What
One card lists up to daily_cap items (chat, message); approving it makes a one-run grant. At each review the grant passes a step only if the chat on screen matches and the text is unchanged; else the item is skipped. Human-paced random gaps; stop cancels the rest; per-day counter in the data folder. guard::judge untouched.

## Acceptance
- [ ] grant tests: one approval covers matching items, mismatched chat skipped, edited text not covered, cap stops and survives restart, stop cancels rest.
- [ ] Live: a 2-item list to test chats.
