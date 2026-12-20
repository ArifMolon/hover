# 04: New notes land in the vault's Sohi folder, nothing else changes

**What to build:** "Make a note of …" / "Yeni bir not oluştur: …" creates a new Markdown file in `<default vault>/Sohi`; existing notes are never edited, overwritten or deleted; file names from user text cannot escape the folder or collide.

**Blocked by:** 02

**Owner:** agent

**Status:** ready-for-agent

Spec stories: 12, 13, 14, 32, 33. Decision quote (AMB row 37): "A: a new Obsidian note in the default vault's `Sohi` folder (default my-brain, set in memory-sources.json); existing notes are never edited."

- [ ] Notes source access is `Append`; `save` writes a new file; title from a first `# ` line, else first words.
- [ ] Slug: letters, digits, space, `-`, `_`; no separators, no `..`, no leading dot, ≤80 chars; empty → "Not YYYY-MM-DD HHmm". `Sohi` created if missing and must not be a symlink; canonical parent must be `<vault>/Sohi`; create-new open, suffix " 2".." 99" on collision.
- [ ] Notes index marked stale after a write so the new note is found.
- [ ] `memory-sources.json` gains optional `notes: {vault, folder}`; missing → my-brain/Sohi when defaults are on; `null` → note writing off (falls back to local with a message via ticket 02).
- [ ] Tests: `a_note_is_a_new_file_in_sohi`, `note_names_never_escape_or_overwrite` (`../x`, `/etc/x`, `.h`, empty, 300 chars), `old_file_without_notes_still_loads`, `notes_null_turns_writes_off`, `notes_defaults_to_my_brain_sohi`.
- [ ] Only touches the notes source, the bound config and their tests.
