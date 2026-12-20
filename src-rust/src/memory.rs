//! The memory source seam: recall asks every source, a write goes to one.
use crate::{engine::Runtime, guard, guard::Redactor, settings, settings::Keys};
use anyhow::{bail, ensure, Context, Result};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashSet, path::Path, sync::Arc, time::Duration};

mod act;
pub mod bound;
pub mod honcho;
mod local;
pub mod obsidian;
pub mod okf;
pub mod route;
pub(crate) use local::Local;

/// Every source the recall tool can name. Only those that are on answer.
pub const SOURCE_NAMES: &[&str] = &[local::NAME, okf::NAME, obsidian::NAME, honcho::NAME];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    ReadOnly,
    ReadWrite,
}

/// One match. `score` only means something inside the source that gave it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Hit {
    /// An integer in the local store, a string in every other source.
    pub id: Value,
    pub body: String,
    pub at: String,
    pub score: f64,
    /// Set by the seam on a hit from a read-only source; never on local ones.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
}

/// How long recall waits for one outside source.
const SOURCE_LIMIT: Duration = Duration::from_secs(2);
/// Characters kept of an outside hit's body.
const BODY_CHARS: usize = 1200;
/// Characters an outside source's own id may have.
const ID_CHARS: usize = 200;

/// `save` and `forget` are only called on a `ReadWrite` source.
#[async_trait]
pub trait MemorySource: Send + Sync {
    fn name(&self) -> &str;
    fn access(&self) -> Access;
    /// Best match first. An empty query lists the latest facts. The seam's
    /// time limit only cuts a recall that yields: file or network I/O must be
    /// asynchronous or run in `spawn_blocking`.
    async fn recall(&self, query: &str) -> Result<Vec<Hit>>;
    /// Returns the new fact's id.
    async fn save(&self, text: &str) -> Result<Value>;
    /// `false` if the source has no such fact.
    async fn forget(&self, id: &Value) -> Result<bool>;
}

/// The sources that are on besides the local store, which is always read.
///
/// `Runtime::new` builds this with `for_dir`: the app's data folder adds
/// project knowledge, Obsidian notes and Honcho, any other folder nothing. A
/// customer package or admin setting will pick the sources there later.
#[derive(Default)]
pub struct Sources {
    outside: Vec<Arc<dyn MemorySource>>,
    /// The index in `outside` that takes writes; `None` is the local store.
    write: Option<usize>,
}

impl Sources {
    /// The app's own data folder reads project knowledge and Obsidian notes
    /// under the folders bound in its `memory-sources.json`, and the Honcho it
    /// names. Any other folder (a test's) binds none, and an isolated profile
    /// has no default folders and no default Honcho.
    pub(crate) fn for_dir(dir: &Path) -> Self {
        if dir == settings::data_dir() {
            if let Some(home) = dirs::home_dir() {
                let defaults = settings::isolated_dir().is_none();
                return Self::with_config(bound::Config::load(dir, &home, defaults));
            }
        }
        Self::default()
    }

    /// The sources that read what a loaded config binds.
    fn with_config(config: bound::Config) -> Self {
        let honcho = config.honcho.clone();
        let notes = obsidian::Notes::new(config.clone());
        let mut outside: Vec<Arc<dyn MemorySource>> =
            vec![Arc::new(okf::Knowledge::new(config)), Arc::new(notes)];
        if let Some(honcho) = honcho {
            outside.push(Arc::new(honcho::Honcho::new(honcho)));
        }
        Self {
            outside,
            write: None,
        }
    }

    pub fn add(&mut self, source: Arc<dyn MemorySource>) -> Result<()> {
        let name = source.name();
        ensure!(
            !name.is_empty()
                && !name.contains(':')
                && name != local::NAME
                && self.find(name).is_none(),
            "Memory source names must be unique, without ':'"
        );
        self.outside.push(source);
        Ok(())
    }

    pub fn write_to(&mut self, name: &str) -> Result<()> {
        let index = self.find(name).context("Unknown memory source")?;
        writable(self.outside[index].as_ref())?;
        self.write = Some(index);
        Ok(())
    }

    /// Whether the named source is on. The local store always is.
    pub(crate) fn has(&self, name: &str) -> bool {
        name == local::NAME || self.find(name).is_some()
    }

    fn find(&self, name: &str) -> Option<usize> {
        self.outside.iter().position(|s| s.name() == name)
    }

    pub(crate) async fn save(&self, local: &Local<'_>, text: &str) -> Result<Value> {
        match self.write {
            Some(index) => {
                let source = &self.outside[index];
                qualify(source.name(), &source.save(text).await?)
                    .context("The memory source returned an unusable id")
            }
            None => local.save(text).await,
        }
    }

    /// Asks the named source, or every source when `only` is `None`. An
    /// outside source that fails, takes longer than `SOURCE_LIMIT` or returns
    /// guarded text is left out, so it cannot take the local answer down.
    pub(crate) async fn recall(
        &self,
        local: &Local<'_>,
        redactor: &Redactor,
        query: &str,
        only: Option<&str>,
    ) -> Result<Vec<Hit>> {
        let asked: Vec<&Arc<dyn MemorySource>> = match only {
            None => self.outside.iter().collect(),
            Some(local::NAME) => vec![],
            Some(name) => {
                let index = self.find(name).context("This memory source is not on")?;
                vec![&self.outside[index]]
            }
        };
        let own = async {
            match only {
                None | Some(local::NAME) => local.recall(query).await,
                Some(_) => Ok(vec![]),
            }
        };
        let outside = futures_util::future::join_all(asked.into_iter().map(|source| async {
            let hits = tokio::time::timeout(SOURCE_LIMIT, source.recall(query)).await;
            let read_only = source.access() == Access::ReadOnly;
            let hits = hits.ok().and_then(Result::ok).unwrap_or_default();
            hits.into_iter()
                .filter_map(|mut hit| {
                    hit.id = qualify(source.name(), &hit.id)?;
                    let id = hit.id.as_str().unwrap_or_default();
                    let clean = [id, &hit.body, &hit.at]
                        .iter()
                        .all(|text| !redactor.secret(text) && !guard::injected(text));
                    hit.body = cut(&hit.body, BODY_CHARS);
                    hit.read_only = read_only;
                    clean.then_some(hit)
                })
                .collect::<Vec<_>>()
        }));
        let (own, outside) = futures_util::future::join(own, outside).await;
        let mut lists = vec![own?];
        lists.extend(outside);
        Ok(interleave(lists))
    }

    async fn forget(&self, local: &Local<'_>, id: &Value) -> Result<()> {
        let removed = if id.is_i64() {
            local.forget(id).await?
        } else {
            let (name, own) = id
                .as_str()
                .and_then(|id| id.split_once(':'))
                .context("Missing memory")?;
            let Some(index) = self.find(name) else {
                bail!("Missing memory");
            };
            let source = self.outside[index].as_ref();
            writable(source)?;
            source.forget(&Value::from(own)).await?
        };
        ensure!(removed, "Memory not found");
        Ok(())
    }
}

fn writable(source: &dyn MemorySource) -> Result<()> {
    ensure!(
        source.access() == Access::ReadWrite,
        "This memory source is read-only"
    );
    Ok(())
}

/// Ids from outside sources carry the source's name, so `forget` can find
/// it. An id that is not a short run of plain characters is refused.
fn qualify(source: &str, id: &Value) -> Option<Value> {
    let own = match id {
        Value::String(id) => id.clone(),
        Value::Number(n) if n.is_i64() || n.is_u64() => n.to_string(),
        _ => return None,
    };
    let plain = |c: char| c.is_ascii_alphanumeric() || "._/-".contains(c);
    let fits = (1..=ID_CHARS).contains(&own.len()) && own.chars().all(plain);
    fits.then(|| format!("{source}:{own}").into())
}

/// The first `chars` characters, with `…` when something was cut.
pub(crate) fn cut(text: &str, chars: usize) -> String {
    match text.char_indices().nth(chars) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// Every source's best hit, then every source's second, and so on. Of two
/// identical bodies the first stays.
pub(crate) fn interleave(lists: Vec<Vec<Hit>>) -> Vec<Hit> {
    let mut seen = HashSet::new();
    let mut merged = Vec::new();
    let mut lists: Vec<_> = lists.into_iter().map(Vec::into_iter).collect();
    loop {
        let rank: Vec<_> = lists.iter_mut().filter_map(Iterator::next).collect();
        if rank.is_empty() {
            return merged;
        }
        merged.extend(rank.into_iter().filter(|h| seen.insert(h.body.clone())));
    }
}

impl Runtime {
    pub(crate) fn local_memory<'a>(&'a self, keys: &'a Keys, embedding: bool) -> Local<'a> {
        Local {
            store: &self.store,
            http: &self.http,
            keys,
            embedding,
        }
    }

    pub async fn forget_memory(&self, id: &Value) -> Result<()> {
        let keys = self.secrets();
        let local = self.local_memory(&keys, false);
        self.sources.forget(&local, id).await
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_folder_other_than_the_data_folder_binds_no_outside_source() {
        let dir = tempfile::tempdir().unwrap();
        assert!(super::Sources::for_dir(dir.path()).outside.is_empty());
    }

    #[test]
    fn a_loaded_config_turns_on_knowledge_and_notes() {
        let sources = super::Sources::with_config(Default::default());
        let names: Vec<_> = sources.outside.iter().map(|s| s.name()).collect();
        assert_eq!(names, ["knowledge", "notes"]);
        let config = super::bound::Config {
            honcho: Some(super::bound::Honcho {
                url: "http://127.0.0.1:9".into(),
                workspace: "w".into(),
                peer: "p".into(),
            }),
            ..Default::default()
        };
        let sources = super::Sources::with_config(config);
        let names: Vec<_> = sources.outside.iter().map(|s| s.name()).collect();
        assert_eq!(names, ["knowledge", "notes", "honcho"]);
    }
}
