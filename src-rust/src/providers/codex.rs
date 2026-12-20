//! Codex through its command line tool and the user's own sign-in.
use super::execution::{named, Call, Menu, Provider};
use crate::{
    accounts::Account,
    settings::{Keys, Prefs, Vessel},
};
use anyhow::Result;
use futures_util::future::BoxFuture;
use reqwest::Client;
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

type ModelCache = HashMap<String, (Instant, Vec<String>)>;
static MODELS: LazyLock<Mutex<ModelCache>> = LazyLock::new(Mutex::default);
const MODELS_FOR: Duration = Duration::from_secs(180);

pub(super) fn forget_models() {
    if let Ok(mut c) = MODELS.lock() {
        c.clear();
    }
}

pub(super) struct Codex;
impl Provider for Codex {
    fn menu(&self, _: Vessel) -> Menu {
        Menu {
            label: "Codex · ChatGPT",
            short: "Codex",
            description: "Uses your ChatGPT subscription through Codex CLI.",
        }
    }
    fn family(&self) -> &'static str {
        "codex"
    }
    fn billing(&self) -> &'static str {
        "account"
    }
    fn lists_models(&self) -> bool {
        true
    }
    fn name(&self) -> &'static str {
        "Codex CLI"
    }
    fn model<'a>(&self, p: &'a Prefs) -> &'a str {
        match p.codex_preset.model_and_tier() {
            Some((model, _)) => model,
            None => &p.codex_model,
        }
    }
    fn label(&self, p: &Prefs) -> String {
        match p.codex_preset.model_and_tier() {
            Some((model, tier)) => format!("{model} · {tier} · {}", self.name()),
            None => named(&p.codex_model, self.name()),
        }
    }
    fn credential(&self) -> Option<&'static str> {
        None
    }
    fn needs(&self, _: &Prefs, _: &Keys) -> Option<&'static str> {
        super::executable("codex").is_none().then_some(
            "Install the Codex command line tool, or choose another model in Connections",
        )
    }
    fn generate<'a>(&'a self, call: Call<'a>) -> BoxFuture<'a, Result<String>> {
        Box::pin(super::subscription(
            "codex", call.k, call.p, call.text, call.image,
        ))
    }
    fn models<'a>(
        &'a self,
        _: &'a Client,
        k: &'a Keys,
        p: &'a Prefs,
        refresh: bool,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        Box::pin(async move {
            let cached = (!refresh)
                .then(|| {
                    MODELS.lock().ok().and_then(|c| {
                        c.get(&p.codex_profile)
                            .filter(|(at, _)| at.elapsed() < MODELS_FOR)
                            .map(|(_, list)| list.clone())
                    })
                })
                .flatten();
            if let Some(list) = cached {
                return Ok(list);
            }
            let list = Account::from_prefs("codex", p)?.models(k).await?;
            if let Ok(mut c) = MODELS.lock() {
                c.insert(p.codex_profile.clone(), (Instant::now(), list.clone()));
            }
            Ok(list)
        })
    }
}
