//! Project knowledge: the OKF bundles found under the bound folders, read
//! only. Recall matches query words against each concept file's title,
//! description and body.
use super::{
    bound::{Config, Found, Index, Limits},
    Access, Hit, MemorySource,
};
use anyhow::{bail, Result};
use async_trait::async_trait;
use serde_json::Value;
use std::path::Path;

pub const NAME: &str = "knowledge";

const MAX_HITS: usize = 5;
const FILES_PER_BUNDLE: usize = 400;
const FILE_BYTES: u64 = 256 * 1024;
const BUNDLE_DEPTH: usize = 4;
const STOP: &[&str] = &[
    "the", "and", "for", "what", "how", "with", "about", "from", "that", "this", "are", "was",
    "does", "did", "which", "who", "when", "where", "why", "our", "its",
];

/// One concept file. The `*_lower` fields are what recall matches.
struct Doc {
    id: String,
    project: String,
    path: String,
    title: String,
    description: String,
    lines: Vec<String>,
    head_lower: String,
    body_lower: String,
    at: String,
}

/// The concept files, and the projects their bundles are in, in the order
/// the bundles were found, each once.
#[derive(Default)]
pub struct Docs(Vec<Doc>, Vec<String>);

pub struct Knowledge {
    index: Index<Docs>,
}

impl Knowledge {
    /// Starts the first scan in the background.
    pub fn new(config: Config) -> Self {
        let knowledge = Self {
            index: Index::new(config, Limits::default(), load),
        };
        knowledge.index.current();
        knowledge
    }

    /// Scans and reads the bundles now; returns how many files are indexed.
    pub fn refresh(&self) -> usize {
        self.index.refresh().0.len()
    }
}

#[async_trait]
impl MemorySource for Knowledge {
    fn name(&self) -> &str {
        NAME
    }
    fn access(&self) -> Access {
        Access::ReadOnly
    }
    /// The projects of the last scan, kept with it: asked on every typed
    /// request, so it starts no rescan.
    fn projects(&self) -> Vec<String> {
        self.index.last().1.clone()
    }
    async fn recall(&self, query: &str) -> Result<Vec<Hit>> {
        Ok(search(&self.index.current().0, query))
    }
    async fn save(&self, _: &str) -> Result<Value> {
        bail!("Project knowledge is read-only")
    }
    async fn forget(&self, _: &Value) -> Result<bool> {
        bail!("Project knowledge is read-only")
    }
}

fn terms(query: &str) -> Vec<String> {
    let mut terms: Vec<String> = query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.chars().count() >= 3 && !STOP.contains(t))
        .map(str::to_owned)
        .collect();
    terms.sort();
    terms.dedup();
    terms
}

/// Files with more query words in the title or description come first,
/// then those with more in the body. An empty query finds nothing.
fn search(docs: &[Doc], query: &str) -> Vec<Hit> {
    let terms = terms(query);
    let mut ranked: Vec<_> = docs
        .iter()
        .filter_map(|doc| {
            let count = |text: &str| terms.iter().filter(|t| text.contains(t.as_str())).count();
            let rank = (count(&doc.head_lower), count(&doc.body_lower));
            (rank != (0, 0)).then_some((rank, doc))
        })
        .collect();
    ranked.sort_by(|(a, x), (b, y)| b.cmp(a).then_with(|| x.path.cmp(&y.path)));
    ranked
        .into_iter()
        .take(MAX_HITS)
        .map(|((head, body), doc)| Hit {
            id: doc.id.clone().into(),
            body: describe(doc, &terms),
            at: doc.at.clone(),
            score: (head * 100 + body) as f64,
            read_only: false,
        })
        .collect()
}

/// Nothing is cut here: the seam checks the whole text for secrets and
/// injection, then cuts it.
fn describe(doc: &Doc, terms: &[String]) -> String {
    let snippet = doc
        .lines
        .iter()
        .filter(|line| !line.starts_with('#'))
        .find(|line| {
            let line = line.to_lowercase();
            terms.iter().any(|t| line.contains(t.as_str()))
        })
        .map(String::as_str)
        .unwrap_or_default();
    let mut text = format!("Project {}: {}", doc.project, doc.title);
    if !doc.description.is_empty() {
        text += &format!(". {}", doc.description);
    }
    text += &format!("\nFile: {}", doc.path);
    if !snippet.is_empty() {
        text += &format!("\n{snippet}");
    }
    text
}

fn load(found: &Found) -> Docs {
    let (mut docs, mut projects) = (vec![], Vec::<String>::new());
    for bundle in &found.bundles {
        let project = bundle
            .parent()
            .and_then(Path::parent)
            .and_then(Path::file_name)
            .map_or_else(|| "?".into(), |n| n.to_string_lossy().into_owned());
        if !projects.contains(&project) {
            projects.push(project.clone());
        }
        let mut files = vec![];
        collect(bundle, 0, &mut files);
        files.sort();
        for file in files.into_iter().take(FILES_PER_BUNDLE) {
            if let Some(doc) = read(bundle, &project, &file) {
                docs.push(doc);
            }
        }
    }
    Docs(docs, projects)
}

/// Markdown files below a bundle, not its index files and not hidden ones.
fn collect(dir: &Path, depth: usize, files: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        if kind.is_dir() && depth < BUNDLE_DEPTH {
            collect(&entry.path(), depth + 1, files);
        } else if kind.is_file() && name.ends_with(".md") && name != "index.md" {
            files.push(entry.path());
        }
    }
}

fn read(bundle: &Path, project: &str, file: &Path) -> Option<Doc> {
    let meta = std::fs::metadata(file).ok()?;
    if meta.len() > FILE_BYTES {
        return None;
    }
    let text = std::fs::read_to_string(file).ok()?;
    let (front, body) = split_front(&text);
    let field = |key: &str| field(front, key).unwrap_or_default();
    let lines: Vec<String> = body
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect();
    let stem = file.file_stem()?.to_string_lossy().into_owned();
    let mut title = field("title");
    if title.is_empty() {
        title = lines
            .iter()
            .find_map(|l| l.strip_prefix("# "))
            .map_or(stem, str::to_owned);
    }
    let description = field("description");
    let inner = file.strip_prefix(bundle).ok()?.to_string_lossy();
    let at = meta
        .modified()
        .ok()
        .and_then(|t| {
            time::OffsetDateTime::from(t)
                .format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_default();
    Some(Doc {
        id: doc_id(bundle, project, &inner),
        project: project.to_owned(),
        path: file.to_string_lossy().into_owned(),
        head_lower: format!("{title}\n{description}").to_lowercase(),
        body_lower: body.to_lowercase(),
        title,
        description,
        lines,
        at,
    })
}

/// `<project>-<hash of the bundle path>/<path in bundle>`, so two projects
/// whose folders share a name differ. An id over the seam's limit hashes
/// the path in the bundle too.
fn doc_id(bundle: &Path, project: &str, inner: &str) -> String {
    let project = plain(project);
    let bundle = fnv(bundle.to_string_lossy().as_bytes());
    let id = format!("{project}-{bundle:08x}/{}", plain(inner));
    if id.len() <= super::ID_CHARS {
        return id;
    }
    let short = &project[..project.len().min(100)];
    format!("{short}-{bundle:08x}/{:08x}", fnv(inner.as_bytes()))
}

/// 32-bit FNV-1a: short and the same on every build, unlike `DefaultHasher`.
fn fnv(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5, |hash, byte| {
        (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
    })
}

/// Characters an id may carry; anything else becomes `-`.
fn plain(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._/-".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect()
}

/// The YAML frontmatter and the rest. No frontmatter is an empty one.
fn split_front(text: &str) -> (&str, &str) {
    let Some(rest) = text.strip_prefix("---\n") else {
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

/// A top-level `key: value`, unquoted; a folded `>` or `|` value is joined.
fn field(front: &str, key: &str) -> Option<String> {
    let mut lines = front.lines();
    let prefix = format!("{key}:");
    let value = lines.find_map(|l| l.strip_prefix(&prefix))?.trim();
    let value = if matches!(value, ">" | "|" | ">-" | "|-") {
        lines
            .take_while(|l| l.starts_with(' '))
            .map(str::trim)
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        value.to_owned()
    };
    let value = value.trim();
    let unquoted = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
        .unwrap_or(value);
    Some(unquoted.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{super::cut, *};
    use std::fs;

    fn write(root: &Path, file: &str, text: &str) {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn knowledge(root: &Path) -> Knowledge {
        let knowledge = Knowledge::new(Config {
            folders: vec![root.to_owned()],
            ..Config::default()
        });
        knowledge.refresh();
        knowledge
    }

    fn bundle(root: &Path) {
        write(
            root,
            "shop/docs/knowledge/index.md",
            "---\ntitle: Shop\n---\n",
        );
        write(
            root,
            "shop/docs/knowledge/decisions/payments.md",
            "---\ntitle: \"Payment provider\"\ndescription: >\n  Why checkout uses\n  one provider.\n---\n\n# Payments\n\nThe ledger is kept in Postgres.\n",
        );
        write(
            root,
            "shop/docs/knowledge/architecture/storage.md",
            "---\ntitle: Storage\ndescription: Where data lives.\n---\n\nInvoices name the payment provider in a column.\n",
        );
        write(
            root,
            "shop/docs/knowledge/notes.md",
            "# Loose note\n\nNothing about money.\n",
        );
    }

    /// The router's project names are the bundles' project folders, each
    /// once.
    #[test]
    fn projects_are_the_bundles_folders_each_once() {
        let root = tempfile::tempdir().unwrap();
        bundle(root.path());
        write(
            root.path(),
            "Proje A/docs/knowledge/index.md",
            "---\ntitle: A\n---\n",
        );
        write(
            root.path(),
            "Proje A/docs/knowledge/glossary.md",
            "---\ntitle: Glossary\n---\n\nSeam.\n",
        );
        let mut projects = knowledge(root.path()).projects();
        projects.sort();
        assert_eq!(projects, ["Proje A", "shop"]);
    }

    #[tokio::test]
    async fn a_title_hit_ranks_above_a_body_hit_and_names_project_and_file() {
        let root = tempfile::tempdir().unwrap();
        bundle(root.path());
        let knowledge = knowledge(root.path());
        let hits = knowledge.recall("which payment provider?").await.unwrap();
        assert_eq!(hits.len(), 2);
        let file = root
            .path()
            .join("shop/docs/knowledge/decisions/payments.md");
        let id = |hit: &Hit| hit.id.as_str().unwrap().to_owned();
        assert!(id(&hits[0]).starts_with("shop-"));
        assert!(id(&hits[0]).ends_with("/decisions/payments.md"));
        assert_eq!(
            hits[0].body,
            format!(
                "Project shop: Payment provider. Why checkout uses one provider.\nFile: {}",
                file.display()
            )
        );
        assert!(id(&hits[1]).ends_with("/architecture/storage.md"));
        assert!(hits[1]
            .body
            .ends_with("\nInvoices name the payment provider in a column."));
        assert!(hits[0].score > hits[1].score);
        assert!(!hits[0].at.is_empty());
    }

    #[tokio::test]
    async fn a_heading_names_a_file_without_frontmatter_and_index_files_are_skipped() {
        let root = tempfile::tempdir().unwrap();
        bundle(root.path());
        let knowledge = knowledge(root.path());
        assert_eq!(knowledge.refresh(), 3);
        let hits = knowledge.recall("money").await.unwrap();
        assert!(hits[0].body.starts_with("Project shop: Loose note\n"));
        for query in ["", "the and", "shop"] {
            assert!(knowledge.recall(query).await.unwrap().is_empty(), "{query}");
        }
    }

    #[tokio::test]
    async fn save_and_forget_are_refused() {
        let root = tempfile::tempdir().unwrap();
        let knowledge = knowledge(root.path());
        assert_eq!(knowledge.access(), Access::ReadOnly);
        let refused = "Project knowledge is read-only";
        assert_eq!(knowledge.save("x").await.unwrap_err().to_string(), refused);
        let forget = knowledge.forget(&"shop/a.md".into()).await;
        assert_eq!(forget.unwrap_err().to_string(), refused);
    }

    #[tokio::test]
    async fn projects_with_the_same_folder_name_get_different_ids() {
        let root = tempfile::tempdir().unwrap();
        for parent in ["odoo", "repos"] {
            let bundle = format!("{parent}/agency/docs/knowledge");
            write(root.path(), &format!("{bundle}/index.md"), "# Agency\n");
            write(
                root.path(),
                &format!("{bundle}/rules.md"),
                "# Agency rule\n",
            );
        }
        let knowledge = knowledge(root.path());
        let hits = knowledge.recall("agency").await.unwrap();
        let ids: Vec<&str> = hits.iter().map(|h| h.id.as_str().unwrap()).collect();
        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1]);
        for id in ids {
            assert!(
                id.starts_with("agency-") && id.ends_with("/rules.md"),
                "{id}"
            );
        }
    }

    #[test]
    fn a_long_id_stays_within_the_seams_limit() {
        let bundle = Path::new("/a/docs/knowledge");
        let project = "p".repeat(150);
        let one = doc_id(bundle, &project, &format!("{}/one.md", "d".repeat(150)));
        let two = doc_id(bundle, &project, &format!("{}/two.md", "d".repeat(150)));
        assert_ne!(one, two);
        for id in [one, two] {
            assert!(id.len() <= 200, "{}", id.len());
            assert_eq!(plain(&id), id);
        }
    }

    #[test]
    fn the_seams_cut_and_ids_keep_plain_characters() {
        assert_eq!(cut("abcdef", 3), "abc…");
        assert_eq!(cut("abc", 3), "abc");
        assert_eq!(plain("R&D notes/Ürün.md"), "R-D-notes/-r-n.md");
    }
}
