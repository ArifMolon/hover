//! Obsidian notes: the vaults found under the bound folders, read straight
//! from disk. Recall matches query words against each note's title,
//! frontmatter `tags` and `aliases`, and body. A save writes a new note into
//! one folder of one vault; an existing note is never changed.
use super::{
    bound::{Config, Found, Index, Limits, NotesTarget},
    Access, Hit, MemorySource,
};
use anyhow::{bail, Result};
use async_trait::async_trait;
use serde_json::Value;
use std::{
    io::Write,
    path::{Path, PathBuf},
};
use unicode_normalization::UnicodeNormalization;

pub const NAME: &str = "notes";

const MAX_HITS: usize = 5;
const FILES_PER_VAULT: usize = 2000;
const FILE_BYTES: u64 = 256 * 1024;
const VAULT_DEPTH: usize = 10;
const READ_ONLY: &str = "Obsidian notes are read-only";
const NO_DELETE: &str = "Sohi never deletes an Obsidian note";
/// Characters of a note's file name, before a collision suffix.
const NAME_CHARS: usize = 80;
/// Bytes of the same; file systems stop at 255.
const NAME_BYTES: usize = 200;
/// Words of a note's first line that name it when it has no `# ` title.
const TITLE_WORDS: usize = 8;
const STOP: &[&str] = &[
    "the", "and", "for", "what", "how", "with", "about", "from", "that", "this", "are", "was",
    "does", "did", "which", "who", "when", "where", "why", "our", "its", "bir", "için", "ile",
];

/// One note. The `*_folded` fields are what recall matches.
struct Note {
    id: String,
    vault: String,
    path: String,
    title: String,
    body: String,
    head_folded: String,
    body_folded: String,
    at: String,
}

#[derive(Default)]
struct Vaults {
    notes: Vec<Note>,
    /// Every vault found, for writing.
    roots: Vec<PathBuf>,
}

pub struct Notes {
    index: Index<Vaults>,
    target: Option<NotesTarget>,
}

impl Notes {
    /// Starts the first scan in the background.
    pub fn new(config: Config) -> Self {
        let notes = Self {
            target: config.notes.clone(),
            index: Index::new(config, Limits::default(), load),
        };
        notes.index.current();
        notes
    }

    /// Scans and reads the vaults now; returns how many notes are indexed.
    pub fn refresh(&self) -> usize {
        self.index.refresh().notes.len()
    }
}

#[async_trait]
impl MemorySource for Notes {
    fn name(&self) -> &str {
        NAME
    }
    fn access(&self) -> Access {
        if self.target.is_some() {
            Access::Append
        } else {
            Access::ReadOnly
        }
    }
    async fn recall(&self, query: &str) -> Result<Vec<Hit>> {
        Ok(search(&self.index.current().notes, query))
    }
    /// Writes `text` as a new note; the vault must have been found by the
    /// last scan.
    async fn save(&self, text: &str) -> Result<Value> {
        let Some(target) = self.target.clone() else {
            bail!(READ_ONLY)
        };
        let vaults = self.index.current();
        let mut named = vaults
            .roots
            .iter()
            .filter(|root| root.file_name().is_some_and(|n| *n == *target.vault));
        let (Some(vault), None) = (named.next(), named.next()) else {
            bail!("No single Obsidian vault named {}", target.vault)
        };
        let vault = vault.clone();
        let text = text.to_owned();
        let id = tokio::task::spawn_blocking(move || write_note(&vault, &target, &text)).await??;
        self.index.stale();
        Ok(id.into())
    }
    async fn forget(&self, _: &Value) -> Result<bool> {
        bail!(NO_DELETE)
    }
}

/// Creates `<vault>/<folder>/<title>.md` and returns its id. The folder is
/// made when missing and must be a real folder right inside the vault; the
/// file is only ever created, with " 2".." 99" added when the name is taken.
fn write_note(vault: &Path, target: &NotesTarget, text: &str) -> Result<String> {
    let dir = vault.join(&target.folder);
    match std::fs::symlink_metadata(&dir) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => bail!("{} is not a folder", target.folder),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => std::fs::create_dir(&dir)?,
        Err(e) => return Err(e.into()),
    }
    let real = dir.canonicalize()?;
    anyhow::ensure!(
        real.parent() == Some(vault.canonicalize()?.as_path()),
        "{} is not inside the vault",
        target.folder
    );
    let stem = stem(text);
    for n in 1..100 {
        let name = if n == 1 {
            format!("{stem}.md")
        } else {
            format!("{stem} {n}.md")
        };
        let file = real.join(&name);
        let open = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&file);
        match open {
            Ok(mut out) => {
                let written = out.write_all(format!("{}\n", text.trim_end()).as_bytes());
                if let Err(e) = written.and_then(|()| out.sync_all()) {
                    // Only the file made just now; the words go to the local store.
                    let _ = std::fs::remove_file(&file);
                    return Err(e.into());
                }
                let vault_name = vault.file_name().unwrap_or_default().to_string_lossy();
                let inner = format!("{}/{name}", target.folder);
                return Ok(note_id(&vault_name, &dir.join(&name), &inner));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    bail!("Too many notes named {stem}")
}

/// The file name before ".md": the title's slug, the dated name when the
/// slug is empty, and "Not " before a Windows device name such as `CON`.
fn stem(text: &str) -> String {
    let stem = slug(&title(text));
    if stem.is_empty() {
        return dated();
    }
    let upper = stem.to_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&upper.as_str())
        || ["COM", "LPT"].iter().any(|port| {
            upper
                .strip_prefix(port)
                .is_some_and(|n| n.chars().count() == 1 && "123456789¹²³".contains(n))
        });
    if device {
        format!("Not {stem}")
    } else {
        stem
    }
}

/// A first `# ` line, else the first words of the first line.
fn title(text: &str) -> String {
    let first = text.lines().map(str::trim).find(|l| !l.is_empty());
    let first = first.unwrap_or_default();
    match first.strip_prefix("# ") {
        Some(heading) => heading.to_owned(),
        None if first == "#" => String::new(),
        None => first
            .split_whitespace()
            .take(TITLE_WORDS)
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// Letters, digits, single spaces, `-` and `_`; anything else is a space.
/// So no separator, no dot and no hidden name survive. Composed first, so a
/// decomposed letter's mark is not taken for a separator.
fn slug(title: &str) -> String {
    let kept: String = title
        .nfc()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                ' '
            }
        })
        .collect();
    let mut name = String::new();
    for word in kept.split_whitespace() {
        let next = if name.is_empty() {
            word.to_owned()
        } else {
            format!(" {word}")
        };
        for c in next.chars() {
            if name.chars().count() == NAME_CHARS || name.len() + c.len_utf8() > NAME_BYTES {
                return name.trim_end().to_owned();
            }
            name.push(c);
        }
    }
    name
}

/// "Not YYYY-MM-DD HHmm" in local time, for a note with no usable title.
fn dated() -> String {
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    let format = time::macros::format_description!("[year]-[month]-[day] [hour][minute]");
    format!("Not {}", now.format(&format).unwrap_or_default())
}

/// Lowercase for matching. `İ` lowercases to `i` and a combining dot, which
/// is dropped so it meets a plain `i`.
fn fold(text: &str) -> String {
    text.to_lowercase().replace('\u{307}', "")
}

fn terms(query: &str) -> Vec<String> {
    let mut terms: Vec<String> = fold(query)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.chars().count() >= 3 && !STOP.contains(t))
        .map(str::to_owned)
        .collect();
    terms.sort();
    terms.dedup();
    terms
}

fn count(text: &str, terms: &[String]) -> usize {
    terms.iter().filter(|t| text.contains(t.as_str())).count()
}

/// Notes with more query words in the title or frontmatter come first, then
/// those with more in the body. An empty query finds nothing.
fn search(notes: &[Note], query: &str) -> Vec<Hit> {
    let terms = terms(query);
    let mut ranked: Vec<_> = notes
        .iter()
        .filter_map(|note| {
            let rank = (
                count(&note.head_folded, &terms),
                count(&note.body_folded, &terms),
            );
            (rank != (0, 0)).then_some((rank, note))
        })
        .collect();
    ranked.sort_by(|(a, x), (b, y)| b.cmp(a).then_with(|| x.path.cmp(&y.path)));
    ranked
        .into_iter()
        .take(MAX_HITS)
        .map(|((head, body), note)| Hit {
            id: note.id.clone().into(),
            body: describe(note, &terms),
            at: note.at.clone(),
            score: (head * 100 + body) as f64,
            read_only: false,
        })
        .collect()
}

/// The vault, title and file, then the first of the lines with the most
/// query words. Nothing is cut here: the seam checks the whole text for
/// secrets and injection, then cuts it.
fn describe(note: &Note, terms: &[String]) -> String {
    let mut best = (0, "");
    for line in note.body.lines().map(str::trim) {
        let found = count(&fold(line), terms);
        if found > best.0 {
            best = (found, line);
        }
    }
    let mut text = format!("Vault {}: {}\nFile: {}", note.vault, note.title, note.path);
    if best.0 > 0 {
        text += &format!("\n{}", best.1);
    }
    text
}

fn load(found: &Found) -> Vaults {
    let mut notes = vec![];
    for vault in &found.vaults {
        let name = vault
            .file_name()
            .map_or_else(|| "?".into(), |n| n.to_string_lossy().into_owned());
        let mut files = vec![];
        collect(vault, &found.excluded, 0, &mut files);
        files.sort();
        if files.len() > FILES_PER_VAULT {
            eprintln!("Obsidian notes: vault {name} is read up to {FILES_PER_VAULT} files");
        }
        for file in files.into_iter().take(FILES_PER_VAULT) {
            if let Some(note) = read(vault, &name, &file) {
                notes.push(note);
            }
        }
    }
    Vaults {
        notes,
        roots: found.vaults.clone(),
    }
}

/// Markdown files of one vault. Hidden entries (`.obsidian`, `.trash`),
/// links, excluded paths and vaults inside this one are left out.
fn collect(dir: &Path, excluded: &[PathBuf], depth: usize, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if name.starts_with('.') || excluded.iter().any(|e| path.starts_with(e)) {
            continue;
        }
        if kind.is_dir() {
            let open =
                depth < VAULT_DEPTH && name != "node_modules" && !path.join(".obsidian").is_dir();
            if open {
                collect(&path, excluded, depth + 1, files);
            }
        } else if kind.is_file() && name.ends_with(".md") {
            files.push(path);
        }
    }
}

fn read(vault: &Path, name: &str, file: &Path) -> Option<Note> {
    let meta = std::fs::metadata(file).ok()?;
    if meta.len() > FILE_BYTES {
        return None;
    }
    let text = std::fs::read_to_string(file).ok()?.replace("\r\n", "\n");
    let (front, body) = split_front(&text);
    let title = file.file_stem()?.to_string_lossy().into_owned();
    let inner = file.strip_prefix(vault).ok()?.to_string_lossy();
    let at = meta
        .modified()
        .ok()
        .and_then(|t| {
            time::OffsetDateTime::from(t)
                .format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_default();
    Some(Note {
        id: note_id(name, file, &inner),
        vault: name.to_owned(),
        path: file.to_string_lossy().into_owned(),
        head_folded: fold(&format!("{title}\n{}", tags_and_aliases(front))),
        body_folded: fold(body),
        body: body.to_owned(),
        title,
        at,
    })
}

/// The YAML frontmatter and the rest. No frontmatter is an empty one.
fn split_front(text: &str) -> (&str, &str) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = text.strip_prefix("---").filter(|r| r.starts_with('\n')) else {
        return ("", text);
    };
    match rest.find("\n---") {
        Some(end) => {
            let after = &rest[end + 4..];
            (&rest[..end], after.split_once('\n').map_or("", |(_, b)| b))
        }
        None => ("", text),
    }
}

/// The text of the `tags`, `tag`, `aliases` and `alias` keys, inline or as a block list.
fn tags_and_aliases(front: &str) -> String {
    let mut wanted = false;
    let mut text = String::new();
    for line in front.lines() {
        if !line.starts_with([' ', '\t', '-']) {
            let value = ["tags:", "tag:", "aliases:", "alias:"]
                .iter()
                .find_map(|key| line.strip_prefix(key));
            wanted = value.is_some();
            text += value.unwrap_or_default();
        } else if wanted {
            text += line;
        }
        text.push('\n');
    }
    text
}

/// `<vault>/<hash of the file path>/<path in vault>`. Only plain characters
/// survive, so the hash keeps `Ürün.md` and `Örün.md` apart. An id over the
/// seam's limit drops the path.
fn note_id(vault: &str, file: &Path, inner: &str) -> String {
    let vault = plain(vault);
    let hash = fnv(file.to_string_lossy().as_bytes());
    let id = format!("{vault}/{hash:08x}/{}", plain(inner));
    if id.len() <= super::ID_CHARS {
        return id;
    }
    format!("{}/{hash:08x}", &vault[..vault.len().min(100)])
}

/// 32-bit FNV-1a, as in `okf`.
fn fnv(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5, |hash, byte| {
        (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
    })
}

/// Characters an id may carry; anything else becomes `_`. A `-` would turn
/// a folder such as `Vault Drafts` into what the seam takes for a secret.
fn plain(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._/-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(root: &Path, file: &str, text: &str) {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn vault(root: &Path, name: &str) {
        fs::create_dir_all(root.join(name).join(".obsidian")).unwrap();
    }

    fn notes(root: &Path) -> Notes {
        let notes = Notes::new(Config {
            folders: vec![root.to_owned()],
            ..Config::default()
        });
        notes.refresh();
        notes
    }

    fn id(hit: &Hit) -> &str {
        hit.id.as_str().unwrap()
    }

    /// The seam's id rule.
    fn passes_the_guard(id: &str) -> bool {
        (1..=200).contains(&id.len())
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._/-".contains(c))
    }

    #[tokio::test]
    async fn vaults_are_read_without_hidden_folders_or_excluded_paths() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        vault(root, "brain");
        for file in [
            "brain/kept.md",
            "brain/sub/also.md",
            "brain/.obsidian/plugin.md",
            "brain/.trash/old.md",
            "brain/.hidden/x.md",
            "brain/.dot.md",
            "brain/private/diary.md",
            "brain/picture.txt",
            "outside/loose.md",
        ] {
            write(root, file, "walrus\n");
        }
        let notes = Notes::new(Config {
            folders: vec![root.to_owned()],
            exclude: vec![root.join("brain/private")],
            ..Config::default()
        });
        assert_eq!(notes.refresh(), 2);
        let hits = notes.recall("walrus").await.unwrap();
        let files: Vec<_> = hits
            .iter()
            .map(|h| h.body.lines().nth(1).unwrap().to_owned())
            .collect();
        let expected = ["brain/kept.md", "brain/sub/also.md"]
            .map(|f| format!("File: {}", root.join(f).display()));
        assert_eq!(files, expected);
    }

    #[tokio::test]
    async fn a_vault_inside_a_vault_is_read_once() {
        let root = tempfile::tempdir().unwrap();
        vault(root.path(), "outer");
        vault(root.path(), "outer/inner");
        write(root.path(), "outer/inner/a.md", "walrus\n");
        let notes = notes(root.path());
        assert_eq!(notes.refresh(), 1);
        let hits = notes.recall("walrus").await.unwrap();
        assert!(hits[0].body.starts_with("Vault inner: a\n"));
    }

    #[tokio::test]
    async fn a_title_hit_ranks_above_a_body_hit_with_the_best_line() {
        let root = tempfile::tempdir().unwrap();
        vault(root.path(), "brain");
        write(
            root.path(),
            "brain/a-body.md",
            "The pricing page.\nOur pricing plan is monthly.\nPricing later.\n",
        );
        write(root.path(), "brain/Pricing plan.md", "Nothing else here.\n");
        let notes = notes(root.path());
        let hits = notes.recall("pricing plan").await.unwrap();
        let title = root.path().join("brain/Pricing plan.md");
        assert_eq!(
            hits[0].body,
            format!("Vault brain: Pricing plan\nFile: {}", title.display())
        );
        assert!(hits[1].body.ends_with("\nOur pricing plan is monthly."));
        assert!(hits[0].score > hits[1].score);
        assert!(!hits[0].at.is_empty());
        assert!(notes.recall("").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn frontmatter_tags_and_aliases_rank_like_a_title() {
        let root = tempfile::tempdir().unwrap();
        vault(root.path(), "brain");
        write(root.path(), "brain/a.md", "walrus okapi\n");
        write(
            root.path(),
            "brain/b.md",
            "---\ntags:\n  - walrus\nother: x\n---\nText.\n",
        );
        write(
            root.path(),
            "brain/c.md",
            "---\r\naliases: [okapi]\r\n---\r\nText.\r\n",
        );
        write(
            root.path(),
            "brain/d.md",
            "---\nstatus: walrus\n---\nText.\n",
        );
        let notes = notes(root.path());
        let hits = notes.recall("walrus okapi").await.unwrap();
        let titles: Vec<_> = hits
            .iter()
            .map(|h| h.body.lines().next().unwrap().to_owned())
            .collect();
        assert_eq!(
            titles,
            ["Vault brain: b", "Vault brain: c", "Vault brain: a"]
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn linked_files_and_folders_are_not_read() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        vault(root.path(), "brain");
        write(outside.path(), "secret.md", "walrus\n");
        let link = |from: &str, to: &str| {
            std::os::unix::fs::symlink(outside.path().join(from), root.path().join(to)).unwrap();
        };
        link("secret.md", "brain/file.md");
        link("", "brain/folder");
        assert_eq!(notes(root.path()).refresh(), 0);
    }

    #[tokio::test]
    async fn empty_frontmatter_closes_at_once_and_singular_keys_count() {
        let root = tempfile::tempdir().unwrap();
        vault(root.path(), "brain");
        write(
            root.path(),
            "brain/a.md",
            "---\n---\nwalrus\n\n---\nlater\n",
        );
        write(root.path(), "brain/b.md", "---\ntag: okapi\n---\nText.\n");
        write(root.path(), "brain/c.md", "---\nalias: tapir\n---\nText.\n");
        let notes = notes(root.path());
        for query in ["walrus", "okapi", "tapir"] {
            assert_eq!(notes.recall(query).await.unwrap().len(), 1, "{query}");
        }
    }

    #[tokio::test]
    async fn turkish_capitals_match_small_letters() {
        let root = tempfile::tempdir().unwrap();
        vault(root.path(), "brain");
        write(root.path(), "brain/İstanbul.md", "Text.\n");
        let notes = notes(root.path());
        for query in ["istanbul", "İSTANBUL"] {
            assert_eq!(notes.recall(query).await.unwrap().len(), 1, "{query}");
        }
    }

    #[tokio::test]
    async fn ids_pass_the_seams_guard_and_stay_unique() {
        let root = tempfile::tempdir().unwrap();
        for parent in ["R&D", "Ev işleri"] {
            vault(root.path(), &format!("{parent}/my brain"));
            for name in ["Ürün & plan.md", "Örün & plan.md"] {
                write(
                    root.path(),
                    &format!("{parent}/my brain/Çalışma notları/{name}"),
                    "walrus\n",
                );
            }
        }
        let long = format!("{}/{}.md", "d".repeat(150), "n".repeat(150));
        write(root.path(), &format!("R&D/my brain/{long}"), "walrus\n");
        let notes = notes(root.path());
        let hits = notes.recall("walrus").await.unwrap();
        let mut ids: Vec<_> = hits.iter().map(id).collect();
        assert_eq!(ids.len(), 5);
        for id in &ids {
            assert!(passes_the_guard(id), "{id}");
            assert!(id.starts_with("my_brain/"), "{id}");
        }
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 5);
    }

    #[tokio::test]
    async fn caps_hold_for_files_bytes_and_hits() {
        let root = tempfile::tempdir().unwrap();
        vault(root.path(), "brain");
        for i in 0..=FILES_PER_VAULT {
            write(root.path(), &format!("brain/{i:05}.md"), "x\n");
        }
        assert_eq!(notes(root.path()).refresh(), FILES_PER_VAULT);

        let root = tempfile::tempdir().unwrap();
        vault(root.path(), "brain");
        let limit = FILE_BYTES as usize;
        write(root.path(), "brain/big.md", &"a".repeat(limit + 1));
        write(root.path(), "brain/fits.md", &"a".repeat(limit));
        for i in 0..7 {
            write(root.path(), &format!("brain/{i}.md"), "walrus\n");
        }
        let notes = notes(root.path());
        assert_eq!(notes.refresh(), 8);
        let hits = notes.recall("walrus").await.unwrap();
        assert_eq!(hits.len(), 5);
    }

    #[test]
    fn titles_keep_turkish_letters_and_fit_a_file_name() {
        assert_eq!(
            slug(&title("# Çalışma planı: İş/özel\nx")),
            "Çalışma planı İş özel"
        );
        assert_eq!(
            title("\n  Bugün gördüğümüz rate limit dakikada 100 istekti, not al"),
            "Bugün gördüğümüz rate limit dakikada 100 istekti, not"
        );
        assert_eq!(title("## Two\nx"), "## Two");
        assert_eq!(slug("## Two"), "Two");
        // Four-byte letters stop at the byte cap, not the character cap.
        let wide = slug(&"𝐀".repeat(80));
        assert!(wide.len() <= NAME_BYTES && wide.chars().count() == NAME_BYTES / 4);
        assert_eq!(slug(&format!("{} tail", "a".repeat(79))), "a".repeat(79));
        assert_eq!(slug(" .. / \\ "), "");
        // Decomposed letters (a base and a combining mark) come out whole.
        let nfd = title("# C\u{327}al\u{131}s\u{327}ma plan\u{131}\nx");
        assert_eq!(slug(&nfd), "\u{c7}al\u{131}\u{15f}ma plan\u{131}");
    }

    #[test]
    fn a_windows_device_name_is_never_a_note_name() {
        for (text, name) in [
            ("# CON\nx", "Not CON"),
            ("# nul\nx", "Not nul"),
            ("Aux", "Not Aux"),
            ("# PRN\nx", "Not PRN"),
            ("# com1\nx", "Not com1"),
            ("# LPT9\nx", "Not LPT9"),
            ("# COM\u{b9}\nx", "Not COM\u{b9}"),
            ("# CON fig\nx", "CON fig"),
            ("# COM10\nx", "COM10"),
            ("# LPT0\nx", "LPT0"),
            ("# Console\nx", "Console"),
        ] {
            assert_eq!(stem(text), name, "{text}");
        }
        assert!(stem("!!!").starts_with("Not 20"));
    }

    /// A target built in code skips the config's name check; the folder
    /// must still resolve right inside the vault.
    #[tokio::test]
    async fn a_folder_that_resolves_outside_the_vault_takes_nothing() {
        let root = tempfile::tempdir().unwrap();
        vault(root.path(), "my-brain");
        let notes = Notes::new(Config {
            folders: vec![root.path().to_owned()],
            notes: Some(NotesTarget {
                vault: "my-brain".into(),
                folder: "..".into(),
            }),
            ..Config::default()
        });
        notes.refresh();
        let error = notes.save("# Up\nx").await.unwrap_err();
        assert_eq!(error.to_string(), ".. is not inside the vault");
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn save_and_forget_are_refused() {
        let root = tempfile::tempdir().unwrap();
        let notes = notes(root.path());
        assert_eq!(notes.access(), Access::ReadOnly);
        let refused = "Obsidian notes are read-only";
        assert_eq!(notes.save("x").await.unwrap_err().to_string(), refused);
        let forget = notes.forget(&"brain/a.md".into()).await;
        let never = "Sohi never deletes an Obsidian note";
        assert_eq!(forget.unwrap_err().to_string(), never);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    }
}
