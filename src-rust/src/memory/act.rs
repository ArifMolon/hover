//! Carries out a memory route on the runtime. This version reads: the
//! decided owner (and a second source the route names) through the existing
//! seam. Writes, forgets and refusals keep their old paths for now.
use super::route::{decide, By, Classifier, Context, Op, Owner, Route};
use super::{interleave, Hit};
use crate::{engine::Runtime, guard};
use anyhow::{ensure, Result};
use serde_json::{json, Value};

impl Runtime {
    /// Route a memory read and carry it out. Words that decide no read keep
    /// the entry point's hint, or ask every source, as recall did before.
    pub(crate) async fn handle_memory(
        &self,
        said: &str,
        ctx: Context<'_>,
        classifier: &dyn Classifier,
    ) -> Result<Value> {
        let (route, by) = match decide(said, &ctx, classifier).await {
            Some((route, by)) if route.op == Op::Read => (Some(route), by),
            // A write, forget or refusal is not carried out here yet; the
            // recall tool still reads, and the trace keeps who decided.
            decided => (
                ctx.hint.map(|owner| Route::new(owner, Op::Read, said)),
                decided.map_or(By::Model("voice tool"), |(_, by)| by),
            ),
        };
        self.read_memory(route.as_ref(), by, said).await
    }

    /// Read the route's owner and its second source; `None` reads every
    /// source. An owner that is not on falls back to the local store. The
    /// result carries the route; callers strip it before a model sees it.
    pub(crate) async fn read_memory(
        &self,
        route: Option<&Route>,
        by: By,
        said: &str,
    ) -> Result<Value> {
        let k = self.secrets();
        let query = route.map_or(said, |r| r.payload.as_str());
        ensure!(
            !k.redactor.secret(said)
                && !k.redactor.secret(query)
                && !guard::injected(said)
                && !guard::injected(query),
            "Sensitive or untrusted text cannot be stored or searched"
        );
        let local = self.local_memory(&k, self.preferences().embedding);
        let mut fallback = false;
        let matches = match route.filter(|r| !r.everywhere) {
            None => {
                self.sources
                    .recall(&local, &k.redactor, query, None)
                    .await?
            }
            Some(route) => {
                let mut lists: Vec<Vec<Hit>> = Vec::new();
                let mut names: Vec<&str> = Vec::new();
                for owner in std::iter::once(route.owner).chain(route.also_read) {
                    let name = if self.sources.has(owner.name()) {
                        owner.name()
                    } else {
                        fallback = true;
                        Owner::Local.name()
                    };
                    // Two sources that are both off read the local store once.
                    if names.contains(&name) {
                        continue;
                    }
                    names.push(name);
                    let hits = self
                        .sources
                        .recall(&local, &k.redactor, query, Some(name))
                        .await?;
                    lists.push(hits);
                }
                interleave(lists)
            }
        };
        let owner = match route {
            Some(r) if !r.everywhere => r.owner.name(),
            _ => "all",
        };
        let (by_kind, by_name) = match by {
            By::Rule(name) => ("rule", name),
            By::Model(name) => ("model", name),
        };
        crate::trace::memory(&format!(
            "{owner} · read · {}{}",
            by.note(),
            if fallback {
                " · local store fallback"
            } else {
                ""
            }
        ));
        let mut shown = json!({"owner":owner,"op":"read","by":by_kind,"name":by_name});
        if let Some(second) = route.and_then(|r| r.also_read) {
            shown["also_read"] = json!(second.name());
        }
        if fallback {
            shown["fallback"] = json!("local");
        }
        Ok(json!({"matches":matches,"route":shown}))
    }
}
