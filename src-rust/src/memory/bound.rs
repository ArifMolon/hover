//! Bound folders: the folders Sohi searches under for OKF knowledge bundles
//! and Obsidian vaults, set in `memory-sources.json` in the data folder.
use serde::Deserialize;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub const FILE: &str = "memory-sources.json";

/// Arif's own build binds these when the file is missing. A tenant pack
/// will ship its own `memory-sources.json` instead.
const DEFAULT_FOLDERS: &[&str] = &["~/Projects", "~/Documents/R&D"];

/// Arif's own Honcho, read when the file does not name one. A tenant pack
/// ships its own `memory-sources.json`.
const DEFAULT_HONCHO: [&str; 3] = ["http://localhost:8000", "hermes", "arif"];

/// Arif's own vault and the folder in it where Sohi writes new notes.
const DEFAULT_NOTES: [&str; 2] = ["my-brain", "Sohi"];

/// Folders the scanner never opens, besides hidden ones.
const SKIPPED: &[&str] = &["node_modules", "target", "dist", "build"];

/// How often a finished scan may run again.
const FRESH: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    /// Searched for bundles and vaults, `limits.depth` levels down.
    pub folders: Vec<PathBuf>,
    /// A bundle (`docs/knowledge` or the folder holding `docs`) or a vault.
    pub include: Vec<PathBuf>,
    /// Never scanned or read, including anything below.
    pub exclude: Vec<PathBuf>,
    /// The Honcho memory read as the `honcho` source; `None` is off.
    pub honcho: Option<Honcho>,
    /// Where new notes are written; `None` keeps the notes read-only.
    pub notes: Option<NotesTarget>,
}

/// New notes go into `folder` of the found vault named `vault`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotesTarget {
    /// The vault's folder name, as found by the scan.
    pub vault: String,
    #[serde(default = "sohi")]
    pub folder: String,
}

fn sohi() -> String {
    DEFAULT_NOTES[1].into()
}

impl NotesTarget {
    /// Both are one plain, visible folder name.
    fn usable(&self) -> bool {
        [&self.vault, &self.folder].iter().all(|name| {
            !name.trim().is_empty() && !name.starts_with('.') && !name.contains(['/', '\\'])
        })
    }
}

/// Where Sohi reads the user's Honcho memory: the peer's conclusions in one
/// workspace of the server at `url`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Honcho {
    pub url: String,
    pub workspace: String,
    pub peer: String,
}

impl Honcho {
    fn usable(&self) -> bool {
        let web = reqwest::Url::parse(&self.url)
            .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host());
        web && !self.workspace.trim().is_empty() && !self.peer.trim().is_empty()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    folders: Vec<String>,
    #[serde(default)]
    include: Vec<String>,
    #[serde(default)]
    exclude: Vec<String>,
    /// Missing is `None`; `null` is `Some(None)`, which turns Honcho off.
    #[serde(default, deserialize_with = "present")]
    honcho: Option<Option<Honcho>>,
    /// Missing is `None`; `null` is `Some(None)`, which turns note writing off.
    #[serde(default, deserialize_with = "present")]
    notes: Option<Option<NotesTarget>>,
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

impl Config {
    /// Reads `dir/memory-sources.json`. A missing file binds `defaults`; a
    /// broken one is logged and binds nothing. The file is never written.
    pub fn load(dir: &Path, home: &Path, defaults: bool) -> Self {
        let path = dir.join(FILE);
        let file = match std::fs::read_to_string(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => File {
                folders: if defaults {
                    DEFAULT_FOLDERS.iter().map(|f| (*f).to_owned()).collect()
                } else {
                    vec![]
                },
                include: vec![],
                exclude: vec![],
                honcho: None,
                notes: None,
            },
            Err(e) => {
                eprintln!("{FILE}: {e}; no outside folders are read");
                return Self::default();
            }
            // Only an object: serde would also take a list as the struct.
            Ok(text) => match serde_json::from_str::<serde_json::Value>(&text).and_then(|v| match v
            {
                serde_json::Value::Object(_) => serde_json::from_value::<File>(v),
                _ => Err(serde::de::Error::custom("expected an object")),
            }) {
                Ok(file) => file,
                Err(e) => {
                    eprintln!("{FILE}: {e}; no outside folders are read");
                    return Self::default();
                }
            },
        };
        let honcho = match file.honcho {
            Some(honcho) => honcho,
            None if defaults => Some(Honcho {
                url: DEFAULT_HONCHO[0].into(),
                workspace: DEFAULT_HONCHO[1].into(),
                peer: DEFAULT_HONCHO[2].into(),
            }),
            None => None,
        };
        if honcho.as_ref().is_some_and(|h| !h.usable()) {
            eprintln!("{FILE}: honcho needs an http(s) url, a workspace and a peer; no outside folders are read");
            return Self::default();
        }
        let notes = match file.notes {
            Some(notes) => notes,
            None if defaults => Some(NotesTarget {
                vault: DEFAULT_NOTES[0].into(),
                folder: DEFAULT_NOTES[1].into(),
            }),
            None => None,
        };
        if notes.as_ref().is_some_and(|n| !n.usable()) {
            eprintln!("{FILE}: notes needs a vault and a folder that are plain folder names; no outside folders are read");
            return Self::default();
        }
        let paths = |list: Vec<String>| -> Vec<PathBuf> {
            list.iter().filter_map(|p| expand(p, home)).collect()
        };
        Self {
            folders: paths(file.folders),
            include: paths(file.include),
            exclude: paths(file.exclude),
            honcho,
            notes,
        }
    }

    fn excluded(&self, path: &Path) -> bool {
        self.exclude.iter().any(|e| path.starts_with(e))
    }
}

/// `~` is the home folder. A relative path is logged and left out.
fn expand(raw: &str, home: &Path) -> Option<PathBuf> {
    let path = match raw.strip_prefix('~') {
        Some("") => home.to_owned(),
        Some(rest) if rest.starts_with('/') => home.join(&rest[1..]),
        _ => PathBuf::from(raw),
    };
    if path.is_absolute() {
        Some(path)
    } else {
        eprintln!("{FILE}: {raw:?} is not an absolute path; left out");
        None
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Folder levels opened below a bound folder.
    pub depth: usize,
    /// The whole scan; what was found by then is kept.
    pub budget: Duration,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            depth: 5,
            budget: Duration::from_secs(3),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// `docs/knowledge` folders holding an `index.md`.
    pub bundles: Vec<PathBuf>,
    /// Folders holding `.obsidian/`.
    pub vaults: Vec<PathBuf>,
    /// The config's `exclude`, for a source that walks below what was found.
    pub excluded: Vec<PathBuf>,
    /// The time budget ran out before every folder was opened.
    pub partial: bool,
}

/// Walks the bound folders and the included paths. Symbolic links, hidden
/// folders, build output and linked git worktrees are never opened; an
/// included path is read even when it is a worktree.
pub fn scan(config: &Config, limits: Limits) -> Found {
    let deadline = Instant::now() + limits.budget;
    let mut found = Found {
        excluded: config.exclude.clone(),
        ..Found::default()
    };
    let mut queue: Vec<(PathBuf, usize)> = config.folders.iter().map(|f| (f.clone(), 0)).collect();
    while let Some((dir, depth)) = queue.pop() {
        if Instant::now() >= deadline {
            found.partial = true;
            break;
        }
        if config.excluded(&dir) || worktree(&dir) {
            continue;
        }
        classify(&dir, &mut found);
        if depth >= limits.depth {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let open = entry.file_type().is_ok_and(|t| t.is_dir())
                && !name.starts_with('.')
                && !SKIPPED.contains(&name.as_ref());
            if open {
                queue.push((entry.path(), depth + 1));
            }
        }
    }
    for path in &config.include {
        if path.ends_with("docs/knowledge") {
            if path.join("index.md").is_file() {
                found.bundles.push(path.clone());
            }
        } else {
            classify(path, &mut found);
        }
    }
    for list in [&mut found.bundles, &mut found.vaults] {
        list.retain(|p| !config.excluded(p));
        list.sort();
        list.dedup();
    }
    found
}

/// A linked worktree is another checkout of a project bound elsewhere: its
/// `.git` is a file pointing into the main repo's `.git/worktrees/`. A
/// submodule's points into `.git/modules/` and is a project of its own.
fn worktree(dir: &Path) -> bool {
    let git = dir.join(".git");
    if !std::fs::symlink_metadata(&git).is_ok_and(|m| m.is_file() && m.len() <= 4096) {
        return false;
    }
    std::fs::read_to_string(git).is_ok_and(|text| {
        text.lines()
            .filter_map(|line| line.strip_prefix("gitdir:"))
            .any(|dir| dir.trim().replace('\\', "/").contains(".git/worktrees/"))
    })
}

fn classify(dir: &Path, found: &mut Found) {
    let bundle = dir.join("docs/knowledge");
    if bundle.join("index.md").is_file() {
        found.bundles.push(bundle);
    }
    if dir.join(".obsidian").is_dir() {
        found.vaults.push(dir.to_owned());
    }
}

/// What a source builds from a scan, kept for recall. The scan runs on its
/// own thread, at most once a minute; a reader gets the last finished build
/// at once, the empty value before the first.
pub struct Index<T> {
    inner: Arc<Inner<T>>,
}

struct Inner<T> {
    config: Config,
    limits: Limits,
    build: fn(&Found) -> T,
    state: Mutex<State<T>>,
}

struct State<T> {
    value: Arc<T>,
    built: Option<Instant>,
    busy: bool,
    /// Bumped by `stale`; a build that saw an older one stays stale.
    generation: u64,
}

impl<T: Default + Send + Sync + 'static> Index<T> {
    pub fn new(config: Config, limits: Limits, build: fn(&Found) -> T) -> Self {
        Self {
            inner: Arc::new(Inner {
                config,
                limits,
                build,
                state: Mutex::new(State {
                    value: Arc::default(),
                    built: None,
                    busy: false,
                    generation: 0,
                }),
            }),
        }
    }

    /// The last build; starts a new one in the background when it is stale.
    pub fn current(&self) -> Arc<T> {
        let mut state = self.inner.state.lock().unwrap();
        let stale = state.built.is_none_or(|at| at.elapsed() >= FRESH);
        if stale && !state.busy {
            state.busy = true;
            let inner = self.inner.clone();
            let spawned = std::thread::Builder::new()
                .name("memory-scan".into())
                .spawn(move || inner.refresh());
            if spawned.is_err() {
                state.busy = false;
            }
        }
        state.value.clone()
    }

    /// Marks the last build stale, so the next reader starts a new one, even
    /// when a build is running now.
    pub fn stale(&self) {
        let mut state = self.inner.state.lock().unwrap();
        state.built = None;
        state.generation += 1;
    }

    /// The last build as it is, starting no scan: for a reader on every
    /// request that must not cost a rescan.
    pub fn last(&self) -> Arc<T> {
        self.inner.state.lock().unwrap().value.clone()
    }

    /// Scans and builds now, on this thread.
    pub fn refresh(&self) -> Arc<T> {
        self.inner.refresh();
        self.inner.state.lock().unwrap().value.clone()
    }
}

/// Clears `busy` however a build ends, a panic included, so the next
/// reader can start another.
struct Release<'a, T>(&'a Mutex<State<T>>);
impl<T> Drop for Release<'_, T> {
    fn drop(&mut self) {
        let mut state = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.busy = false;
    }
}

impl<T> Inner<T> {
    fn refresh(&self) {
        let _release = Release(&self.state);
        let generation = self.state.lock().unwrap().generation;
        let found = scan(&self.config, self.limits);
        if found.partial {
            eprintln!("Memory folder scan stopped at its time limit");
        }
        let value = Arc::new((self.build)(&found));
        let mut state = self.state.lock().unwrap();
        state.value = value;
        if state.generation == generation {
            state.built = Some(Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn bundle(root: &Path, project: &str) -> PathBuf {
        let path = root.join(project).join("docs/knowledge");
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("index.md"), "---\ntitle: x\n---\n").unwrap();
        path
    }

    fn config(dir: &Path, text: &str) -> Config {
        fs::write(dir.join(FILE), text).unwrap();
        Config::load(dir, Path::new("/home/me"), true)
    }

    #[test]
    fn a_missing_file_binds_the_defaults_only_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let home = Path::new("/home/me");
        let config = Config::load(dir.path(), home, true);
        assert_eq!(
            config.folders,
            [home.join("Projects"), home.join("Documents/R&D")]
        );
        assert!(config.include.is_empty() && config.exclude.is_empty());
        assert_eq!(Config::load(dir.path(), home, false), Config::default());
    }

    #[test]
    fn the_file_sets_folders_include_and_exclude() {
        let dir = tempfile::tempdir().unwrap();
        let config = config(
            dir.path(),
            r#"{"folders":["~/Work","/srv/repos","relative/path"],
                "include":["~/Vault"],"exclude":["~/Work/client"]}"#,
        );
        assert_eq!(
            config.folders,
            [PathBuf::from("/home/me/Work"), PathBuf::from("/srv/repos")]
        );
        assert_eq!(config.include, [PathBuf::from("/home/me/Vault")]);
        assert_eq!(config.exclude, [PathBuf::from("/home/me/Work/client")]);
        // A missing key is an empty list, not the defaults.
        assert_eq!(config_folders(dir.path(), "{}"), Vec::<PathBuf>::new());
    }

    fn config_folders(dir: &Path, text: &str) -> Vec<PathBuf> {
        config(dir, text).folders
    }

    #[test]
    fn honcho_is_arifs_by_default_off_with_null_and_set_by_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let home = Path::new("/home/me");
        let arif = Some(Honcho {
            url: "http://localhost:8000".into(),
            workspace: "hermes".into(),
            peer: "arif".into(),
        });
        // No file and no key: Arif's own Honcho, unless defaults are off.
        assert_eq!(Config::load(dir.path(), home, true).honcho, arif);
        assert_eq!(Config::load(dir.path(), home, false).honcho, None);
        assert_eq!(config(dir.path(), r#"{"folders":[]}"#).honcho, arif);
        assert_eq!(config(dir.path(), r#"{"honcho":null}"#).honcho, None);
        let custom = config(
            dir.path(),
            r#"{"honcho":{"url":"https://memory.example","workspace":"clinic","peer":"ayse"}}"#,
        );
        assert_eq!(
            custom.honcho,
            Some(Honcho {
                url: "https://memory.example".into(),
                workspace: "clinic".into(),
                peer: "ayse".into(),
            })
        );
        assert_eq!(custom.folders, Vec::<PathBuf>::new());
        // A bad Honcho value breaks the file like any other bad value.
        for text in [
            r#"{"honcho":{"url":"ftp://x","workspace":"w","peer":"p"}}"#,
            r#"{"honcho":{"url":"not a url","workspace":"w","peer":"p"}}"#,
            r#"{"honcho":{"url":"http://x","workspace":"","peer":"p"}}"#,
            r#"{"honcho":{"url":"http://x","workspace":"w"}}"#,
            r#"{"honcho":{"url":"http://x","workspace":"w","peer":"p","key":"k"}}"#,
            r#"{"folders":["~/Projects"],"honcho":"on"}"#,
        ] {
            assert_eq!(config(dir.path(), text), Config::default(), "{text}");
        }
    }

    fn my_brain() -> Option<NotesTarget> {
        Some(NotesTarget {
            vault: "my-brain".into(),
            folder: "Sohi".into(),
        })
    }

    #[test]
    fn notes_defaults_to_my_brain_sohi() {
        let dir = tempfile::tempdir().unwrap();
        let home = Path::new("/home/me");
        // No file: my-brain/Sohi, unless defaults are off.
        assert_eq!(Config::load(dir.path(), home, true).notes, my_brain());
        assert_eq!(Config::load(dir.path(), home, false).notes, None);
        let custom = config(dir.path(), r#"{"notes":{"vault":"work","folder":"Inbox"}}"#);
        assert_eq!(
            custom.notes,
            Some(NotesTarget {
                vault: "work".into(),
                folder: "Inbox".into(),
            })
        );
        // The folder alone may be left out.
        let vault_only = config(dir.path(), r#"{"notes":{"vault":"work"}}"#);
        assert_eq!(vault_only.notes.unwrap().folder, "Sohi");
        // A name that is not one plain folder breaks the file.
        for text in [
            r#"{"notes":{"vault":"","folder":"Sohi"}}"#,
            r#"{"notes":{"vault":"a/b","folder":"Sohi"}}"#,
            r#"{"notes":{"vault":"work","folder":"../x"}}"#,
            r#"{"notes":{"vault":"work","folder":".hidden"}}"#,
            r#"{"notes":{"vault":"work","folder":"a/b"}}"#,
            r#"{"notes":{"vault":"work","folder":" "}}"#,
            r#"{"notes":{"folder":"Sohi"}}"#,
            r#"{"notes":{"vault":"work","path":"/x"}}"#,
            r#"{"notes":"on"}"#,
        ] {
            assert_eq!(config(dir.path(), text), Config::default(), "{text}");
        }
    }

    #[test]
    fn old_file_without_notes_still_loads() {
        let dir = tempfile::tempdir().unwrap();
        // A file written before the notes key, with every older key.
        let old = config(
            dir.path(),
            r#"{"folders":["~/Work"],"include":["~/Vault"],"exclude":["~/Work/x"],
                "honcho":{"url":"http://localhost:8000","workspace":"hermes","peer":"arif"}}"#,
        );
        assert_eq!(old.folders, [PathBuf::from("/home/me/Work")]);
        assert_eq!(old.include, [PathBuf::from("/home/me/Vault")]);
        assert_eq!(old.exclude, [PathBuf::from("/home/me/Work/x")]);
        assert!(old.honcho.is_some());
        assert_eq!(old.notes, my_brain());
        // Without defaults (an isolated profile) an old file writes no notes.
        fs::write(dir.path().join(FILE), r#"{"folders":[]}"#).unwrap();
        assert_eq!(Config::load(dir.path(), Path::new("/h"), false).notes, None);
    }

    #[test]
    fn notes_null_turns_writes_off() {
        let dir = tempfile::tempdir().unwrap();
        let off = config(dir.path(), r#"{"folders":["~/Work"],"notes":null}"#);
        assert_eq!(off.notes, None);
        // Only note writing: the folders are still read.
        assert_eq!(off.folders, [PathBuf::from("/home/me/Work")]);
    }

    #[test]
    fn a_broken_file_binds_nothing_and_stays_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        for text in ["{not json", r#"{"folder":["~/Projects"]}"#, "[]"] {
            assert_eq!(config(dir.path(), text), Config::default(), "{text}");
            assert_eq!(fs::read_to_string(dir.path().join(FILE)).unwrap(), text);
        }
    }

    #[test]
    fn the_scan_finds_bundles_and_vaults_within_its_depth() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let near = bundle(root, "a");
        let satellite = bundle(root, "a/apps/web");
        bundle(root, "1/2/3/4/5/6"); // the project folder is 6 levels down
        let at_limit = bundle(root, "1/2/3/4/5");
        fs::create_dir_all(root.join("notes/.obsidian")).unwrap();
        let found = scan(
            &Config {
                folders: vec![root.to_owned()],
                ..Config::default()
            },
            Limits::default(),
        );
        let mut bundles = vec![near, satellite, at_limit];
        bundles.sort();
        assert_eq!(found.bundles, bundles);
        assert_eq!(found.vaults, [root.join("notes")]);
        assert!(!found.partial);
    }

    #[test]
    fn the_scan_skips_build_output_hidden_folders_links_and_excludes() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        for skipped in ["node_modules", ".git", "target", "dist", "build", ".cache"] {
            bundle(&root.join(skipped), "p");
        }
        let kept = bundle(root, "kept");
        bundle(root, "client/secret");
        let outside = tempfile::tempdir().unwrap();
        bundle(outside.path(), "linked");
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), root.join("link")).unwrap();
        let found = scan(
            &Config {
                folders: vec![root.to_owned()],
                exclude: vec![root.join("client")],
                ..Config::default()
            },
            Limits::default(),
        );
        assert_eq!(found.bundles, [kept]);
    }

    #[test]
    fn a_linked_worktree_is_skipped_and_a_submodule_kept() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let main = bundle(root, "app");
        fs::create_dir_all(root.join("app/.git")).unwrap();
        bundle(root, "app-wt/feature");
        bundle(root, "app-wt/feature/apps/web");
        fs::write(
            root.join("app-wt/feature/.git"),
            format!("gitdir: {}/app/.git/worktrees/feature\n", root.display()),
        )
        .unwrap();
        let sub = bundle(root, "app/vendor/agency");
        fs::write(
            root.join("app/vendor/agency/.git"),
            "gitdir: ../../.git/modules/vendor/agency\n",
        )
        .unwrap();
        let config = Config {
            folders: vec![root.to_owned()],
            ..Config::default()
        };
        assert_eq!(scan(&config, Limits::default()).bundles, [main, sub]);
        // Naming a worktree in `include` still reads it.
        let config = Config {
            include: vec![root.join("app-wt/feature")],
            ..config
        };
        let found = scan(&config, Limits::default());
        assert!(found
            .bundles
            .contains(&root.join("app-wt/feature/docs/knowledge")));
    }

    #[test]
    fn a_build_that_panics_does_not_stop_later_builds() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static BUILDS: AtomicUsize = AtomicUsize::new(0);
        let build = |_: &Found| {
            assert!(
                BUILDS.fetch_add(1, Ordering::SeqCst) > 0,
                "first build fails"
            );
            7_usize
        };
        let index = Index::new(Config::default(), Limits::default(), build);
        let start = Instant::now();
        while *index.current() != 7 {
            assert!(start.elapsed() < Duration::from_secs(5), "never rebuilt");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(BUILDS.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn included_paths_are_read_unless_excluded() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let one = bundle(root, "one");
        let two = bundle(root, "two");
        let three = bundle(root, "three");
        fs::create_dir_all(root.join("vault/.obsidian")).unwrap();
        let found = scan(
            &Config {
                folders: vec![],
                include: vec![
                    one.clone(),
                    root.join("two"),
                    three,
                    root.join("vault"),
                    root.join("missing"),
                ],
                exclude: vec![root.join("three")],
                honcho: None,
                notes: None,
            },
            Limits::default(),
        );
        assert_eq!(found.bundles, [one, two]);
        assert_eq!(found.vaults, [root.join("vault")]);
    }

    #[test]
    fn the_scan_stops_at_its_time_limit() {
        let root = tempfile::tempdir().unwrap();
        bundle(root.path(), "a");
        let limits = Limits {
            depth: 5,
            budget: Duration::ZERO,
        };
        let config = Config {
            folders: vec![root.path().to_owned()],
            ..Config::default()
        };
        let found = scan(&config, limits);
        assert!(found.partial);
        assert!(found.bundles.is_empty());
    }

    #[test]
    fn a_stale_mark_during_a_build_still_brings_a_new_one() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static BUILDS: AtomicUsize = AtomicUsize::new(0);
        let build = |_: &Found| {
            let n = BUILDS.fetch_add(1, Ordering::SeqCst) + 1;
            if n == 2 {
                std::thread::sleep(Duration::from_millis(200));
            }
            n
        };
        let index = Index::new(Config::default(), Limits::default(), build);
        assert_eq!(*index.refresh(), 1);
        // Fresh: no new build.
        assert_eq!(*index.current(), 1);
        index.stale();
        // Starts build 2; marked stale again while it runs.
        index.current();
        std::thread::sleep(Duration::from_millis(50));
        index.stale();
        let start = Instant::now();
        while *index.current() < 3 {
            assert!(start.elapsed() < Duration::from_secs(5), "never rebuilt");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn the_index_is_built_in_the_background_and_kept() {
        let root = tempfile::tempdir().unwrap();
        bundle(root.path(), "a");
        let config = Config {
            folders: vec![root.path().to_owned()],
            ..Config::default()
        };
        let index = Index::new(config, Limits::default(), |found| found.bundles.len());
        // The first reader does not wait for the scan.
        let first = index.current();
        assert!(*first <= 1);
        let start = Instant::now();
        while *index.current() == 0 {
            assert!(start.elapsed() < Duration::from_secs(5), "never built");
            std::thread::sleep(Duration::from_millis(5));
        }
        bundle(root.path(), "b");
        // Fresh for a minute: a new bundle shows only after a refresh.
        assert_eq!(*index.current(), 1);
        assert_eq!(*index.refresh(), 2);
    }

    /// F-L1: the last build, read on every request, starts no scan.
    #[test]
    fn reading_the_last_build_starts_no_scan() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static BUILT: AtomicUsize = AtomicUsize::new(0);
        let root = tempfile::tempdir().unwrap();
        bundle(root.path(), "a");
        let config = Config {
            folders: vec![root.path().to_owned()],
            ..Config::default()
        };
        let index = Index::new(config, Limits::default(), |found| {
            BUILT.fetch_add(1, Ordering::SeqCst);
            found.bundles.len()
        });
        for _ in 0..3 {
            assert_eq!(*index.last(), 0);
        }
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(BUILT.load(Ordering::SeqCst), 0, "a scan started");
        assert_eq!(*index.refresh(), 1);
        assert_eq!(*index.last(), 1);
    }
}
