//! Carries out a memory route on the runtime. Reads ask the decided owner
//! (and a second source the route names); writes go to the owner, or to the
//! local store when the owner cannot take them, and say so. A read the
//! route asks to keep is summarised and saved after the answer. Forgets and
//! refusals keep their old paths for now.
use super::route::{
    decide, fold, lang, policy, rules, By, Classifier, Context, Lang, Op, Owner, Route, Verdict,
};
use super::{cut, interleave, Access, Hit, MemorySource};
use crate::{engine::Runtime, guard};
use anyhow::{ensure, Result};
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

/// The write route for words an entry point already knows are a save. The
/// owner a rule finds in the words wins; else the entry point's hint, else the
/// local store. What policy refuses (a knowledge write, a change to a note)
/// is kept on the device, as every save was before the router.
fn save_route(said: &str, ctx: &Context<'_>, default: By) -> (Route, By) {
    let (route, by) = match rules(said, ctx) {
        // The entry point already knows it is a save: a question mark or
        // "list" inside the fact does not make it a read.
        Verdict::Memory(route, rule) if matches!(route.op, Op::Write | Op::Read) => {
            (Route::new(route.owner, Op::Write, said), By::Rule(rule))
        }
        _ => (
            Route::new(ctx.hint.unwrap_or(Owner::Local), Op::Write, said),
            default,
        ),
    };
    let route = policy(route);
    if route.op == Op::Write {
        (route, by)
    } else {
        (Route::new(Owner::Local, Op::Write, said), default)
    }
}

/// The result "remember this" keeps: the last chat turn's reply, if that
/// turn was an answer. A studio or desktop status line is not a result.
pub(crate) fn last_result(turns: &[Value]) -> Option<&str> {
    turns
        .last()
        .filter(|turn| turn["kind"] == "reply")
        .and_then(|turn| turn["reply"].as_str())
}

/// "This", "that", "bunu": words that point at the last result.
fn points_back(payload: &str) -> bool {
    static BACK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)^(?:this|that|it|bunu|şunu|onu)(?:\s+(?:for later|for me|too|sonra için|daha sonra için|sonrası için))?[.!]?$",
        )
        .unwrap()
    });
    BACK.is_match(payload.trim())
}

/// "rule" or "model", and its name, as the route event shows them.
fn parts(by: By) -> (&'static str, &'static str) {
    match by {
        By::Rule(name) => ("rule", name),
        By::Model(name) => ("model", name),
    }
}

/// How a source is named in a sentence, and its Turkish dative.
fn shown_in(owner: Owner) -> (&'static str, &'static str) {
    match owner {
        Owner::Honcho => ("Honcho", "Honcho'ya"),
        Owner::Notes => ("Obsidian", "Obsidian'a"),
        Owner::Knowledge => ("project knowledge", "proje bilgisine"),
        Owner::Local => ("this device", "bu cihaza"),
    }
}

/// Characters a read's summary may have.
const SUMMARY_CHARS: usize = 600;

/// What a read found, to save after it, built without a model: a line with
/// the projects the hits name and the date, then each hit's first line.
/// `None` when nothing was found.
fn summary(hits: &[Hit], date: &str) -> Option<String> {
    let mut projects: Vec<&str> = Vec::new();
    let mut lines = Vec::new();
    for hit in hits {
        let first = hit.body.lines().next().unwrap_or_default().trim();
        // A knowledge hit starts "Project <name>: <title>".
        let line = match first
            .strip_prefix("Project ")
            .and_then(|rest| rest.split_once(": "))
        {
            Some((project, rest)) => {
                if !projects.contains(&project) {
                    projects.push(project);
                }
                rest
            }
            None => first,
        };
        if !line.is_empty() {
            lines.push(format!("- {line}"));
        }
    }
    if lines.is_empty() {
        return None;
    }
    let head = match projects.as_slice() {
        [] => format!("Summary, {date}:"),
        [one] => format!("Project {one}, {date}:"),
        many => format!("Projects {}, {date}:", many.join(", ")),
    };
    Some(cut(&format!("{head}\n{}", lines.join("\n")), SUMMARY_CHARS))
}

/// The project a knowledge hit belongs to, from its "Project <name>:" line.
fn project_of(hit: &Hit) -> Option<&str> {
    let first = hit.body.lines().next()?;
    Some(first.strip_prefix("Project ")?.split_once(": ")?.0)
}

/// Whether the words name the project: its words, in order, among theirs
/// ("Proje A'da" names `A` and `Proje A`).
fn names_project(said: &str, project: &str) -> bool {
    let words = |text: &str| -> Vec<String> {
        fold(text)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let (said, project) = (words(said), words(project));
    !project.is_empty() && said.windows(project.len()).any(|w| w == project.as_slice())
}

/// Today in local time, as `YYYY-MM-DD`.
fn today() -> String {
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    now.format(time::macros::format_description!("[year]-[month]-[day]"))
        .unwrap_or_default()
}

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
        let (by_kind, by_name) = parts(by);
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
        let Some(target) = route.and_then(|r| r.then_save) else {
            return Ok(json!({"matches":matches,"route":shown}));
        };
        // Row 60: after the answer, a summary of it goes to the target with
        // no card, and the reply says it was saved or where it fell back.
        // Only the project the words name is answered and summarised.
        let tr = lang(said) == Lang::Tr;
        let mut matches = matches;
        let named = |hit: &Hit| project_of(hit).is_some_and(|p| names_project(said, p));
        if matches.iter().any(named) {
            matches.retain(named);
        } else if !matches.is_empty() {
            shown["then_save"] = json!({"owner":target.name(),"saved":false});
            let message = if tr {
                format!(
                    "{} sonuç buldum. Hangi projeye ait olduklarını bilemedim, {} bir şey kaydetmedim.",
                    matches.len(),
                    shown_in(target).1
                )
            } else {
                format!(
                    "Found {} matches. I could not tell which project they belong to, so nothing was saved to {}.",
                    matches.len(),
                    shown_in(target).0
                )
            };
            return Ok(json!({"matches":matches,"message":message,"route":shown}));
        }
        let Some(text) = summary(&matches, &today()) else {
            shown["then_save"] = json!({"owner":target.name(),"saved":false});
            let message = if tr {
                format!(
                    "Bir şey bulamadım, {} bir şey kaydetmedim.",
                    shown_in(target).1
                )
            } else {
                format!(
                    "I found nothing, so nothing was saved to {}.",
                    shown_in(target).0
                )
            };
            return Ok(json!({"matches":matches,"message":message,"route":shown}));
        };
        let save = Route {
            payload: text,
            ..Route::new(target, Op::Write, said)
        };
        // A summary saved nowhere still leaves the answer.
        let Ok(mut saved) = self.write_memory(&save, by, said, None).await else {
            shown["then_save"] = json!({"owner":target.name(),"saved":false});
            let message = if tr {
                format!("{} sonuç buldum, ama özeti kaydedemedim.", matches.len())
            } else {
                format!(
                    "Found {} matches, but I could not save the summary.",
                    matches.len()
                )
            };
            return Ok(json!({"matches":matches,"message":message,"route":shown}));
        };
        let found = if tr {
            format!("{} sonuç buldum.", matches.len())
        } else {
            format!("Found {} matches.", matches.len())
        };
        let message = format!("{found} {}", saved["message"].as_str().unwrap_or_default());
        if let Some(write) = saved.as_object_mut().and_then(|s| s.remove("route")) {
            shown["then_save"] = write;
        }
        Ok(json!({"matches":matches,"saved":true,"message":message,"route":shown}))
    }

    /// Route words an entry point knows are a save, and carry it out.
    pub(crate) async fn save_memory(
        &self,
        said: &str,
        ctx: Context<'_>,
        default: By,
        last: Option<&str>,
    ) -> Result<Value> {
        let (route, by) = save_route(said, &ctx, default);
        self.write_memory(&route, by, said, last).await
    }

    /// Save a route's words to its owner. An owner that is off, cannot take
    /// a write, fails or is slow leaves the words in the local store, and the
    /// message says so in the words' language. "Remember this" saves the
    /// last result, or asks when there is none. The result carries the route;
    /// callers strip it before a model sees it.
    pub(crate) async fn write_memory(
        &self,
        route: &Route,
        by: By,
        said: &str,
        last: Option<&str>,
    ) -> Result<Value> {
        let k = self.secrets();
        let tr = lang(said) == Lang::Tr;
        let back = points_back(&route.payload);
        let text = if back {
            last.unwrap_or_default().trim()
        } else {
            route.payload.trim()
        };
        let mut shown_route =
            json!({"owner":route.owner.name(),"op":"write","by":parts(by).0,"name":parts(by).1});
        if text.is_empty() {
            crate::trace::memory(&format!(
                "{} · write · {} · nothing to save",
                route.owner.name(),
                by.note()
            ));
            let message = if tr {
                "Neyi kaydedeyim? Önceki bir sonuç yok."
            } else {
                "What should I save? There is no previous result yet."
            };
            return Ok(json!({"message":message,"route":shown_route}));
        }
        ensure!(
            !k.redactor.secret(said)
                && !k.redactor.secret(text)
                && !guard::injected(said)
                && !guard::injected(text),
            "Sensitive or untrusted text cannot be stored or searched"
        );
        let local = self.local_memory(&k, self.preferences().embedding);
        let name = route.owner.name();
        let (id, failed) = if route.owner == Owner::Local {
            (local.save(text).await?, None)
        } else {
            match self.sources.save_to(&local, name, text).await {
                Ok(id) => (id, None),
                // The fallback is the local store itself, never a configured
                // write source, which may be the one that failed.
                Err(_) => (local.save(text).await?, Some(self.sources.access(name))),
            }
        };
        let (en, dative) = shown_in(route.owner);
        let message = match failed {
            Some(None) if tr => format!("{en} kapalı, bu cihaza kaydettim."),
            Some(None) => format!("{en} is off, so I kept it on this device."),
            Some(Some(Access::ReadOnly)) if tr => {
                format!("{dative} yazamadım, bu cihaza kaydettim.")
            }
            Some(Some(Access::ReadOnly)) => {
                format!("I could not write to {en}, so I kept it on this device.")
            }
            Some(_) if tr => format!("{dative} ulaşamadım, bu cihaza kaydettim."),
            Some(_) => format!("{en} was unreachable, so I kept it on this device."),
            None if back && tr => format!("Son sonucu kaydettim: {}", cut(text, 120)),
            None if back => format!("I saved the last result: {}", cut(text, 120)),
            None if route.owner == Owner::Local => {
                (if tr { "Kaydettim." } else { "Saved." }).into()
            }
            None if tr => format!("{dative} kaydettim."),
            None => format!("Saved to {en}."),
        };
        crate::trace::memory(&format!(
            "{name} · write · {}{}",
            by.note(),
            if failed.is_some() {
                " · local store fallback"
            } else {
                ""
            }
        ));
        if failed.is_some() {
            shown_route["fallback"] = json!("local");
        }
        Ok(json!({"id":id,"saved":true,"message":message,"route":shown_route}))
    }
}

#[cfg(test)]
mod tests {
    use super::super::route::{By, Context};
    use crate::{engine::Runtime, platform::Native, settings::Prefs};
    use std::sync::Arc;

    fn runtime() -> (Runtime, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let rt = Runtime::new(
            dir.path().to_owned(),
            Arc::new(Native),
            Default::default(),
            Prefs::default(),
            Arc::new(crate::engine::Network),
            Arc::new(|_, _| {}),
        )
        .unwrap();
        (rt, dir)
    }

    /// Only an answer is a result to keep: a studio or desktop status line
    /// is not, and an older answer is not "this".
    #[test]
    fn the_last_result_is_the_last_turn_only_when_it_is_an_answer() {
        use serde_json::json;
        let answer = json!({"kind":"reply","request":"q","reply":"42 seconds"});
        let studio =
            json!({"kind":"studio","request":"draw","reply":"Generated and loaded in Studio"});
        let done = json!({"kind":"verified_action","request":"mute","reply":"Muted"});
        assert_eq!(
            super::last_result(std::slice::from_ref(&answer)),
            Some("42 seconds")
        );
        assert_eq!(super::last_result(&[answer.clone(), studio]), None);
        assert_eq!(super::last_result(&[answer, done]), None);
        assert_eq!(super::last_result(&[]), None);
    }

    /// "Remember this for later." keeps the last result on the device and
    /// says what it kept; with none it asks.
    #[tokio::test]
    async fn remember_this_saves_the_last_result_or_asks() {
        let (rt, _dir) = runtime();
        let by = By::Rule("save command");
        let last = "The build took 42 seconds on the M3.";
        for said in ["Remember this for later.", "remember that"] {
            let reply = rt
                .save_memory(said, Context::default(), by, None)
                .await
                .unwrap();
            assert_ne!(reply["saved"], true, "{said}");
            assert!(reply["message"]
                .as_str()
                .unwrap()
                .contains("What should I save"));
        }
        assert!(rt.store.recall("", &[]).unwrap().is_empty());
        let reply = rt
            .save_memory(
                "Remember this for later.",
                Context::default(),
                by,
                Some(last),
            )
            .await
            .unwrap();
        assert_eq!(reply["saved"], true);
        assert_eq!(
            reply["message"],
            "I saved the last result: The build took 42 seconds on the M3."
        );
        assert_eq!(rt.store.recall("", &[]).unwrap()[0]["body"], last);
        // Words that are not "this" are saved as they are, not the last result.
        rt.save_memory(
            "remember the gate code is blue",
            Context::default(),
            by,
            Some(last),
        )
        .await
        .unwrap();
        assert_eq!(
            rt.store.recall("gate", &[]).unwrap()[0]["body"],
            "the gate code is blue"
        );
    }
}
