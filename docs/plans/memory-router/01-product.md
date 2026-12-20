# Product: memory router

## Problem
"Bir şey hatırlamasını ya da bulmasını istediğimde Sohi doğru yere bakmalı: tercihim Honcho'da, proje kararı knowledge'da, notum Obsidian'da, kendi yaptığı iş kendi kaydında. Yazmamı istediğimi de doğru yere yazmalı, silmeden önce bana göstermeli." Today the main model guesses the source and every save lands in Sohi's own store, so a preference never reaches Honcho and a note never reaches the vault.

## Success metric
On the 60-row eval set (my-docs/research/memory-router-eval.md, expected column with Arif's labels), an offline `cargo test` scores the owner and the operation of each row: at least 54/60 correct, all refuse/confirm rows (22, 23, 40, 46, 51) pass, and at least 30 rows are decided by local rules with no model call.

## Announcement
Sohi now knows where each memory belongs. Ask about your preferences and it reads Honcho; ask about a project decision and it reads that project's knowledge; ask for a note and it writes a new one into the `Sohi` folder of your vault. Tell it a preference and it saves it to Honcho, where your other assistants see it too. Ask it to forget something and it shows every match, in its own store and in Honcho, and deletes only after you confirm. If Honcho or the vault is offline, it keeps the fact locally and tells you.

## Screens
No new screen. The existing confirm card lists the matches of a forget; the existing trace names the source that answered.
