//! Carries out a memory route on the runtime. Reads ask the decided owner
//! (and a second source the route names); writes go to the owner, or to the
//! local store when the owner cannot take them, and say so. A read the
//! route asks to keep is summarised and saved after the answer. A forget
//! shows every match from the local store and Honcho on the confirmation
//! card and deletes only after yes. What policy refuses is said, never
//! carried out.
use super::route::{
    decide, fold, lang, policy, rules, By, Classifier, Context, Kind, Lang, Need, Op, Owner, Route,
    Verdict,
};
use super::{cut, interleave, Access, Hit, MemorySource};
use crate::{
    engine::Runtime,
    guard,
    sources::{Approve, Ask},
};
use anyhow::{ensure, Result};
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

/// The write route for words an entry point already knows are a save. The
/// owner a rule finds in the words wins; else the entry point's hint, else the
/// local store. What policy refuses (a knowledge write, a change to a note)
/// comes back as a refusal and is saved nowhere.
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
    if matches!(route.op, Op::Write | Op::Refuse) {
        (route, by)
    } else {
        (Route::new(Owner::Local, Op::Write, said), default)
    }
}

/// Whether the words ask to forget or delete something: an entry point that
/// takes a save hands these to the forget flow instead.
fn forget_words(said: &str) -> bool {
    matches!(rules(said, &Context::default()), Verdict::Memory(route, _) if route.op == Op::Delete)
}

/// "Forget it, just close the window.": words that open with a forget the
/// router calls not memory. Said to a save tool they are neither a fact to
/// keep nor a forget. `Some(Lang)` of the reply when they are; an opening
/// "unut" makes it Turkish.
fn brushed_off(said: &str) -> Option<Lang> {
    static OPENS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^(?:(?:oh|ok|okay|well|just|never mind|neyse|tamam|boşver)[ ,]+)*(forget|unut)\b",
        )
        .unwrap()
    });
    let folded = fold(said);
    let verb = OPENS.captures(folded.trim_start())?.get(1)?.as_str();
    if !matches!(rules(said, &Context::default()), Verdict::NotMemory) {
        return None;
    }
    Some(if verb == "unut" { Lang::Tr } else { lang(said) })
}

/// The delete route for words an entry point already knows are a forget.
/// A rule's route wins (a note or knowledge delete is refused by policy);
/// anything else searches the local store and Honcho.
fn forget_route(said: &str, default: By) -> (Route, By) {
    match rules(said, &Context::default()) {
        Verdict::Memory(route, rule) if route.op == Op::Delete => (policy(route), By::Rule(rule)),
        _ => {
            let mut route = Route::new(Owner::Local, Op::Delete, said);
            route.also_read = Some(Owner::Honcho);
            (route, default)
        }
    }
}

/// The words a forget looks for: what the request is about, without the
/// forget verbs, the source it names ("Honcho", "bu cihaz", "what Honcho
/// knows") and filler. Folded as the router folds; a suffix after an
/// apostrophe inside a word goes ("Ayşe'yle" is "ayşe", "API'nin" "api").
fn about(payload: &str) -> Vec<String> {
    static FILLER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"^(?:forget\w*|unut\w*|delete\w*|remove\w*|erase\w*|wipe|sil\w*|kaldir\w*|temizle\w*|",
            r"the|and|for|about|that|this|what|said|told|you|your|mine|all|everything|anything|",
            r"facts?|memor\w*|things?|info|information|stuff|notes?|please|just|from|with|",
            r"bir|ile|ilgili|hakkinda\w*|bilgi\w*|şey\w*|olan|şunu|bunu|onu|her|hafiza\w*|",
            r"kayd\w*|kayit\w*|lütfen|benim|bana|",
            r"honcho\w*|cihaz\w*|devices?|local|knows?|bilir\w*|daki|deki)$"
        ))
        .unwrap()
    });
    static SUFFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\w)'\w+").unwrap());
    SUFFIX
        .replace_all(&fold(payload), "$1")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() >= 3 && !FILLER.is_match(word))
        .map(str::to_owned)
        .collect()
}

/// Whether a fact names every word the forget is about. A word matches a
/// word of the fact that starts with its first five letters, so
/// "anahtarıyla" finds "anahtarı" and "key" does not find "monkey". A
/// semantic search answers its nearest facts whatever they say: only these
/// go on the card.
fn mentions(body: &str, words: &[String]) -> bool {
    let body = fold(body);
    let said: Vec<&str> = body.split(|c: char| !c.is_alphanumeric()).collect();
    words.iter().all(|word| {
        let stem: String = word.chars().take(5).collect();
        said.iter().any(|w| w.starts_with(&stem))
    })
}

/// A source as a card line and a reply name it.
fn source_name(name: &str, tr: bool) -> String {
    match name {
        "local" if tr => "Bu cihaz".into(),
        "local" => "This device".into(),
        "honcho" => "Honcho".into(),
        other => other.into(),
    }
}

/// Why a write did not reach its owner.
#[derive(Clone, Copy)]
enum Miss {
    Off,
    ReadOnly,
    Down,
    /// Timed out: the owner may still keep it.
    Late,
}

/// A save that timed out, at the source or at the seam's limit.
fn maybe_landed(error: &anyhow::Error) -> bool {
    let text = format!("{error:#}");
    text.contains("may still keep") || text.contains("took too long")
}

/// Matches each source may put on the card, so the card stays inside its
/// 2000-character detail limit: two sources' six lines of `LINE_CHARS`,
/// their names and the summary lines come to under 1950.
const PER_SOURCE: usize = 6;
const LINE_CHARS: usize = 140;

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
    /// A refusal: nothing is read, saved or deleted; the reply is the
    /// router's sentence on where the thing belongs instead.
    pub(crate) fn refuse_memory(&self, route: &Route, by: By) -> Value {
        crate::trace::memory(&format!("{} · refuse · {}", route.owner.name(), by.note()));
        let message = route.refusal.unwrap_or(if route.lang == Lang::Tr {
            "Bunu yapamam."
        } else {
            "I can't do that."
        });
        let (by_kind, by_name) = parts(by);
        json!({"message":message,"refused":true,
            "route":{"owner":route.owner.name(),"op":"refuse","by":by_kind,"name":by_name}})
    }

    /// Words an entry point knows are a forget: routed, then carried out.
    pub(crate) async fn forget_said(
        &self,
        said: &str,
        default: By,
        approve: &dyn Approve,
    ) -> Result<Value> {
        let (route, by) = forget_route(said, default);
        self.forget_route(&route, by, said, approve).await
    }

    /// Search the local store and Honcho for what the words are about, show
    /// every match with its source on the confirmation card, and delete the
    /// listed matches only after yes. The reply says, per source, what was
    /// deleted, already gone or could not be deleted, and which source could
    /// not be searched. A saved workflow's delete asks, then says it is not
    /// supported yet. The result carries the route; callers strip it.
    pub(crate) async fn forget_route(
        &self,
        route: &Route,
        by: By,
        said: &str,
        approve: &dyn Approve,
    ) -> Result<Value> {
        if route.op == Op::Refuse {
            return Ok(self.refuse_memory(route, by));
        }
        let k = self.secrets();
        ensure!(
            !k.redactor.secret(said) && !guard::injected(said),
            "Sensitive or untrusted text cannot be stored or searched"
        );
        let tr = route.lang == Lang::Tr;
        let (by_kind, by_name) = parts(by);
        let mut shown_route =
            json!({"owner":route.owner.name(),"op":"delete","by":by_kind,"name":by_name});
        if let Some(second) = route.also_read {
            shown_route["also_read"] = json!(second.name());
        }
        let note = |end: &str| {
            crate::trace::memory(&format!(
                "{} · delete · {} · {end}",
                route.owner.name(),
                by.note()
            ))
        };
        let declined = if tr {
            "Hiçbir şey silinmedi."
        } else {
            "Nothing was deleted."
        };
        if route.owner == Owner::Local && route.kind == Kind::Workflow {
            let ask = Ask {
                label: (if tr {
                    "Kayıtlı bir workflow silinsin mi?"
                } else {
                    "Delete a saved workflow?"
                })
                .into(),
                details: cut(&route.payload, 300),
            };
            let yes = approve.approve(&ask).await?;
            note(if yes {
                "workflow not supported"
            } else {
                "declined"
            });
            let message = match (yes, tr) {
                (true, true) => {
                    "Kayıtlı workflow silmek henüz desteklenmiyor; hiçbir şey silinmedi."
                }
                (true, false) => {
                    "Deleting a saved workflow is not supported yet, so nothing was deleted."
                }
                (false, _) => declined,
            };
            return Ok(json!({"message":message,"deleted":0,"route":shown_route}));
        }
        let words = about(&route.payload);
        if words.is_empty() {
            note("nothing named");
            let message = if tr {
                "Neyi unutayım?"
            } else {
                "What should I forget?"
            };
            return Ok(json!({"message":message,"deleted":0,"route":shown_route}));
        }
        let query = words.join(" ");
        // Words, not meaning: every listed fact must name them anyway.
        let local = self.local_memory(&k, false);
        let mut names = vec![Owner::Local.name()];
        if self.sources.has(Owner::Honcho.name()) {
            names.push(Owner::Honcho.name());
        }
        let mut matches: Vec<(String, Hit)> = Vec::new();
        let mut unsearched: Vec<String> = Vec::new();
        // Matches past `PER_SOURCE` are not listed, so they are not deleted.
        let mut unlisted: Vec<(String, usize)> = Vec::new();
        for (name, hits) in self
            .sources
            .search_each(&local, &k.redactor, &query, &names, &|body| {
                mentions(body, &words)
            })
            .await
        {
            match hits {
                Err(_) => unsearched.push(name),
                Ok(hits) => {
                    let hits: Vec<Hit> = hits.into_iter().filter(|hit| !hit.read_only).collect();
                    if hits.len() > PER_SOURCE {
                        unlisted.push((name.clone(), hits.len() - PER_SOURCE));
                    }
                    matches.extend(
                        hits.into_iter()
                            .take(PER_SOURCE)
                            .map(|hit| (name.clone(), hit)),
                    );
                }
            }
        }
        let unsearched_line = unsearched
            .iter()
            .map(|name| {
                let name = source_name(name, tr);
                if tr {
                    format!(" {name} aranamadı.")
                } else {
                    format!(" {name} could not be searched.")
                }
            })
            .collect::<String>();
        let unsearched_line = unsearched_line
            + &unlisted
                .iter()
                .map(|(name, more)| {
                    let name = source_name(name, tr);
                    if tr {
                        format!(" {name}: {more} kayıt daha listede yoktu, silinmedi.")
                    } else {
                        format!(" {name}: {more} more were not listed and stay.")
                    }
                })
                .collect::<String>();
        let shown: Vec<Value> = matches
            .iter()
            .map(|(name, hit)| json!({"source":source_name(name, tr),"body":hit.body}))
            .collect();
        if matches.is_empty() {
            note("nothing found");
            let message = if tr {
                format!("\"{query}\" hakkında unutulacak bir şey bulamadım.{unsearched_line}")
            } else {
                format!("I found nothing to forget about \"{query}\".{unsearched_line}")
            };
            return Ok(json!({"message":message,"matches":[],"deleted":0,"route":shown_route}));
        }
        // What is not listed comes first, so no limit can cut it off.
        let mut lines: Vec<String> = unlisted
            .iter()
            .map(|(name, more)| {
                let name = source_name(name, tr);
                if tr {
                    format!("{name}: {more} kayıt daha, listede yok; silinmeyecek")
                } else {
                    format!("{name}: {more} more, not listed; they stay")
                }
            })
            .collect();
        lines.extend(unsearched.iter().map(|name| {
            let name = source_name(name, tr);
            if tr {
                format!("{name}: aranamadı")
            } else {
                format!("{name}: could not be searched")
            }
        }));
        lines.extend(matches.iter().map(|(name, hit)| {
            format!(
                "{}: {}",
                source_name(name, tr),
                cut(&hit.body.replace('\n', " "), LINE_CHARS)
            )
        }));
        let n = matches.len();
        let label = match (tr, n) {
            (true, _) => format!("{n} kaydı unutayım mı?"),
            (false, 1) => "Forget 1 memory?".to_owned(),
            (false, _) => format!("Forget {n} memories?"),
        };
        let ask = Ask {
            label,
            details: lines.join("\n"),
        };
        if !approve.approve(&ask).await? {
            note("declined");
            let message = format!("{declined}{unsearched_line}");
            return Ok(json!({"message":message,"matches":shown,"deleted":0,"route":shown_route}));
        }
        // Per source, in the card's order: deleted, already gone, failed.
        let mut tally: Vec<(String, [usize; 3])> = Vec::new();
        for (name, hit) in &matches {
            let at = match tally.iter().position(|(n, _)| n == name) {
                Some(at) => at,
                None => {
                    tally.push((name.clone(), [0; 3]));
                    tally.len() - 1
                }
            };
            let outcome = match self.sources.remove(&local, &hit.id).await {
                Ok(true) => 0,
                Ok(false) => 1,
                Err(_) => 2,
            };
            tally[at].1[outcome] += 1;
        }
        let words_for: [&str; 3] = if tr {
            ["silindi", "zaten yoktu", "silinemedi"]
        } else {
            ["deleted", "already gone", "could not be deleted"]
        };
        let deleted: usize = tally.iter().map(|(_, t)| t[0]).sum();
        let whole =
            tally.iter().all(|(_, t)| t[2] == 0) && unsearched.is_empty() && unlisted.is_empty();
        let mut message = (if whole {
            if tr {
                "Unuttum."
            } else {
                "Forgotten."
            }
        } else if tr {
            "Hepsi unutulamadı."
        } else {
            "Not everything was forgotten."
        })
        .to_owned();
        for (name, counts) in &tally {
            let parts: Vec<String> = counts
                .iter()
                .zip(words_for)
                .filter(|(count, _)| **count > 0)
                .map(|(count, word)| format!("{count} {word}"))
                .collect();
            message.push_str(&format!(
                " {}: {}.",
                source_name(name, tr),
                parts.join(", ")
            ));
        }
        message.push_str(&unsearched_line);
        note(&format!("{deleted} of {n} deleted"));
        Ok(json!({"message":message,"matches":shown,"deleted":deleted,"route":shown_route}))
    }

    /// Route a memory read and carry it out. Words that decide no read keep
    /// the entry point's hint, or ask every source, as recall did before.
    pub(crate) async fn handle_memory(
        &self,
        said: &str,
        ctx: Context<'_>,
        classifier: &dyn Classifier,
    ) -> Result<Value> {
        let (route, by) = match decide(said, &ctx, classifier).await {
            Some((route, by)) if route.op == Op::Refuse => {
                return Ok(self.refuse_memory(&route, by));
            }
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
        // Story 6: a project question that names none, with projects
        // bound, asks which one and reads nothing.
        if let Some(route) = route.filter(|r| r.need == Some(Need::Project)) {
            let projects = self.sources.projects();
            if !projects.is_empty() {
                crate::trace::memory(&format!(
                    "{} · read · {} · asked which project",
                    route.owner.name(),
                    by.note()
                ));
                let ask = if route.lang == Lang::Tr {
                    "Hangi proje?"
                } else {
                    "Which project?"
                };
                let (by_kind, by_name) = parts(by);
                return Ok(json!({"message":format!("{ask} {}", projects.join(", ")),
                    "route":{"owner":route.owner.name(),"op":"read","by":by_kind,"name":by_name,"need":"project"}}));
            }
        }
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

    /// Words said to a save tool: a forget ("Forget X") goes to the forget
    /// flow and its card; anything else is saved as `save_memory` saves it.
    pub(crate) async fn save_or_forget(
        &self,
        said: &str,
        ctx: Context<'_>,
        default: By,
        approve: &dyn Approve,
    ) -> Result<Value> {
        if forget_words(said) {
            return self.forget_said(said, default, approve).await;
        }
        if let Some(spoken) = brushed_off(said) {
            crate::trace::memory(&format!("local · none · {} · not memory", default.note()));
            let message = if spoken == Lang::Tr {
                "Bu bir \"boşver\" gibi; hiçbir şey kaydetmedim."
            } else {
                "That sounds like \"never mind\", so I saved nothing."
            };
            return Ok(json!({"message":message,"saved":false}));
        }
        self.save_memory(said, ctx, default, None).await
    }

    /// The console's save box: routed like a spoken or typed save. A save
    /// that did not happen (a refusal, nothing to save) is an error whose
    /// message the console shows.
    pub(crate) async fn console_save(&self, said: &str) -> Result<Value> {
        let projects = self.sources.projects();
        let ctx = Context {
            projects: &projects,
            ..Default::default()
        };
        let saved = self
            .save_memory(said, ctx, By::Rule("console save"), None)
            .await?;
        ensure!(
            saved["saved"] == true,
            "{}",
            saved["message"].as_str().unwrap_or("Nothing was saved")
        );
        Ok(saved)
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
        if route.op == Op::Refuse {
            return Ok(self.refuse_memory(&route, by));
        }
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
                Err(e) => {
                    let miss = match self.sources.access(name) {
                        None => Miss::Off,
                        Some(Access::ReadOnly) => Miss::ReadOnly,
                        // A write that timed out may still land: it may
                        // now be kept in both places (R03 review L1).
                        Some(_) if maybe_landed(&e) => Miss::Late,
                        Some(_) => Miss::Down,
                    };
                    (local.save(text).await?, Some(miss))
                }
            }
        };
        let (en, dative) = shown_in(route.owner);
        let message = match failed {
            Some(Miss::Off) if tr => format!("{en} kapalı, bu cihaza kaydettim."),
            Some(Miss::Off) => format!("{en} is off, so I kept it on this device."),
            Some(Miss::ReadOnly) if tr => format!("{dative} yazamadım, bu cihaza kaydettim."),
            Some(Miss::ReadOnly) => {
                format!("I could not write to {en}, so I kept it on this device.")
            }
            Some(Miss::Late) if tr => format!(
                "{en} zamanında cevap vermedi, bu cihaza da kaydettim; şimdi ikisinde birden olabilir."
            ),
            Some(Miss::Late) => format!(
                "{en} did not answer in time, so I kept it on this device too; it may now be in both."
            ),
            Some(Miss::Down) if tr => format!("{dative} ulaşamadım, bu cihaza kaydettim."),
            Some(Miss::Down) => format!("{en} was unreachable, so I kept it on this device."),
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

    /// Records the card it is shown and declines it.
    #[derive(Default)]
    struct Record(std::sync::Mutex<Vec<crate::sources::Ask>>);
    impl crate::sources::Approve for Record {
        fn approve<'a>(
            &'a self,
            ask: &'a crate::sources::Ask,
        ) -> futures_util::future::BoxFuture<'a, anyhow::Result<bool>> {
            self.0.lock().unwrap().push(ask.clone());
            Box::pin(async { Ok(false) })
        }
    }

    /// R03 review L1: Honcho takes the POST but answers after the save's
    /// limit, and the one check finds nothing yet. The fact is kept on the
    /// device and the reply says it may now be in both; once Honcho holds
    /// it, a forget card shows both copies.
    #[tokio::test]
    async fn a_late_honcho_save_says_both_may_keep_it_and_forget_shows_both() {
        use super::super::{bound, honcho};
        use std::time::Duration;
        let config = |url: &str| bound::Honcho {
            url: url.into(),
            workspace: "w".into(),
            peer: "p".into(),
        };
        let late = honcho::fake::serve_each(vec![
            honcho::fake::Answer {
                matches: "/conclusions HTTP",
                status: 201,
                reply: r#"[{"id":"c_new","content":"I like tables over bullet lists","observer_id":"p","observed_id":"p"}]"#,
                delay: Duration::from_millis(1500),
            },
            honcho::fake::Answer {
                matches: "/conclusions/query HTTP",
                status: 200,
                reply: "[]",
                delay: Duration::ZERO,
            },
        ])
        .await;
        let (mut rt, dir) = runtime();
        rt.sources
            .add(Arc::new(honcho::Honcho::new(config(&late.url))))
            .unwrap();
        let said = "I like tables over bullet lists.";
        let reply = rt
            .save_memory(said, Context::default(), By::Rule("test"), None)
            .await
            .unwrap();
        assert_eq!(
            reply["message"],
            "Honcho did not answer in time, so I kept it on this device too; it may now be in both."
        );
        assert_eq!(rt.store.recall("", &[]).unwrap().len(), 1);
        let tr = rt
            .save_memory(
                "Bana kısa cevap ver.",
                Context::default(),
                By::Rule("test"),
                None,
            )
            .await
            .unwrap();
        assert!(
            tr["message"].as_str().unwrap().contains("ikisinde birden"),
            "{tr}"
        );
        drop(rt);

        // Later: the same device, and a Honcho that now holds the fact.
        let held = honcho::fake::serve(
            r#"[{"id":"c_new","content":"I like tables over bullet lists","observer_id":"p","observed_id":"p"}]"#,
            Duration::ZERO,
        )
        .await;
        let mut rt = Runtime::new(
            dir.path().to_owned(),
            Arc::new(Native),
            Default::default(),
            Prefs::default(),
            Arc::new(crate::engine::Network),
            Arc::new(|_, _| {}),
        )
        .unwrap();
        rt.sources
            .add(Arc::new(honcho::Honcho::new(config(&held.url))))
            .unwrap();
        let card = Record::default();
        let reply = rt
            .forget_said(
                "Forget that I like tables over bullet lists.",
                By::Rule("test"),
                &card,
            )
            .await
            .unwrap();
        let asked = card.0.lock().unwrap();
        assert_eq!(
            asked[0].details,
            "This device: I like tables over bullet lists\nHoncho: I like tables over bullet lists"
        );
        assert_eq!(reply["message"], "Nothing was deleted.");
        assert_eq!(rt.store.recall("", &[]).unwrap().len(), 2);
    }

    /// The console's save goes through the router: a fact is kept on the
    /// device, a preference names Honcho (off here, so it is kept with a
    /// sentence), and a refused write is an error that saves nothing.
    #[tokio::test]
    async fn the_console_save_is_routed_like_voice_and_typed_saves() {
        let (rt, _dir) = runtime();
        let saved = rt.console_save("The gate code is blue").await.unwrap();
        assert_eq!(saved["message"], "Saved.");
        let saved = rt.console_save("Bana kısa cevap ver.").await.unwrap();
        assert_eq!(saved["message"], "Honcho kapalı, bu cihaza kaydettim.");
        let refused = rt
            .console_save("Bu kararı proje lesson'ı olarak kaydet.")
            .await
            .unwrap_err();
        assert!(refused.to_string().contains("salt okunur"), "{refused}");
        assert_eq!(rt.store.recall("", &[]).unwrap().len(), 2);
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
