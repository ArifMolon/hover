//! The execution provider seam. Each provider module owns its label,
//! credential, readiness message, model setting, generate call and model
//! listing. Callers choose a provider once, with `of`.
use super::{anthropic, claude, codex, compatible, gemini, local, openai, GeminiModel};
use crate::{
    endpoint::Target,
    settings::{Keys, Prefs, Vessel},
};
use anyhow::{bail, Result};
use futures_util::future::BoxFuture;
use reqwest::Client;
use serde_json::{json, Value};

/// One request to the chosen execution model. `text` is already redacted.
pub(crate) struct Call<'a> {
    pub http: &'a Client,
    pub k: &'a Keys,
    pub p: &'a Prefs,
    pub text: &'a str,
    pub image: Option<&'a str>,
    pub structured: bool,
}

/// What the interface's model lists show for one execution choice.
pub(crate) struct Menu {
    pub label: &'static str,
    /// Stands for the model where there is little room and none is set.
    pub short: &'static str,
    pub description: &'static str,
}

pub(crate) trait Provider: Sync {
    /// The interface's text for the choice `v`, one of this provider's.
    fn menu(&self, v: Vessel) -> Menu;
    /// The provider's own name, such as "OpenAI API".
    fn name(&self) -> &'static str;
    /// The model setting this provider sends. Empty means the CLI default.
    fn model<'a>(&self, p: &'a Prefs) -> &'a str;
    /// The `Keys` service this provider reads, if any.
    fn credential(&self) -> Option<&'static str>;
    /// What is still missing before this provider can answer, in plain words.
    fn needs(&self, p: &Prefs, k: &Keys) -> Option<&'static str>;
    fn generate<'a>(&'a self, call: Call<'a>) -> BoxFuture<'a, Result<String>>;
    /// The label the interface shows for the active execution model.
    fn label(&self, p: &Prefs) -> String {
        named(self.model(p), self.name())
    }
    /// The emblem and accent the interface draws this provider with.
    fn family(&self) -> &'static str;
    /// Who pays for a request: "account", "loopback", "endpoint" or "api".
    fn billing(&self) -> &'static str {
        if self.on_device() {
            "loopback"
        } else {
            "api"
        }
    }
    /// True when `models` can list what the account or server offers.
    fn lists_models(&self) -> bool {
        false
    }
    /// True when no request leaves this device.
    fn on_device(&self) -> bool {
        false
    }
    fn models<'a>(
        &'a self,
        _http: &'a Client,
        _k: &'a Keys,
        _p: &'a Prefs,
        _refresh: bool,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        Box::pin(async { bail!("This provider uses its own model list") })
    }
}

/// The provider behind an execution choice.
pub(crate) fn of(v: Vessel) -> &'static dyn Provider {
    match v {
        Vessel::Codex => &codex::Codex,
        Vessel::Claude => &claude::Claude,
        Vessel::Google(_) => &gemini::Gemini,
        Vessel::Openai => &openai::Openai,
        Vessel::Anthropic => &anthropic::Anthropic,
        Vessel::Local => &local::Local,
        Vessel::Compatible => &compatible::Compatible,
    }
}

/// The choices the interface offers, in the order it lists them.
fn choices() -> impl Iterator<Item = Vessel> {
    GeminiModel::ALL.map(Vessel::Google).into_iter().chain([
        Vessel::Codex,
        Vessel::Claude,
        Vessel::Anthropic,
        Vessel::Openai,
        Vessel::Local,
        Vessel::Compatible,
    ])
}
/// Each choice with its `vessel` value and what the interface needs to know.
pub(crate) fn published() -> Vec<Value> {
    choices()
        .map(|v| {
            let provider = of(v);
            let m = provider.menu(v);
            let billing = provider.billing();
            // The interface asks for a key only where one is the way in.
            // Claude's token and a server's own key are optional.
            let needs_key = billing == "api" && provider.credential().is_some();
            json!({"id":v,"label":m.label,"short":m.short,"description":m.description,
                   "family":provider.family(),"billing":billing,"needs_key":needs_key,
                   "lists_models":provider.lists_models()})
        })
        .collect()
}

/// Forget model lists cached by providers, after a sign-in or settings change.
pub(crate) fn forget_models() {
    codex::forget_models();
}

pub(super) fn named(model: &str, name: &str) -> String {
    if model.is_empty() {
        name.into()
    } else {
        format!("{model} · {name}")
    }
}

/// Providers that speak an interchangeable wire format through `endpoint`.
pub(super) fn endpoint_generate(call: Call<'_>) -> BoxFuture<'_, Result<String>> {
    Box::pin(async move {
        Target::new(call.p, call.k)?
            .generate(call.http, call.text, call.image, call.structured)
            .await
    })
}
pub(super) fn endpoint_models<'a>(
    http: &'a Client,
    k: &'a Keys,
    p: &'a Prefs,
) -> BoxFuture<'a, Result<Vec<String>>> {
    Box::pin(async move { Target::new(p, k)?.models(http, k).await })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::CodexPreset;

    const ALL: [Vessel; 8] = [
        Vessel::Codex,
        Vessel::Claude,
        Vessel::Anthropic,
        Vessel::Gemini,
        Vessel::Carbon,
        Vessel::Local,
        Vessel::Compatible,
        Vessel::Openai,
    ];

    #[test]
    fn labels_match_the_settings_snapshot() {
        let mut p = Prefs::default();
        for (v, label) in [
            (Vessel::Gemini, "Gemini 4 Neon · Google API"),
            (Vessel::Carbon, "Gemini 4 Carbon · Google API"),
            (Vessel::Claude, "Claude CLI"),
            (Vessel::Codex, "Codex CLI"),
            (Vessel::Openai, "gpt-4.1-mini · OpenAI API"),
            (Vessel::Anthropic, "claude-sonnet-4-6 · Anthropic API"),
            (Vessel::Local, "qwen3:0.6b · Local"),
            (Vessel::Compatible, "openai/gpt-4.1-mini · Compatible API"),
        ] {
            p.vessel = v;
            assert_eq!(p.executor(), label);
        }
        p.vessel = Vessel::Claude;
        p.claude_model = "sonnet".into();
        assert_eq!(p.executor(), "sonnet · Claude CLI");
        p.vessel = Vessel::Codex;
        p.codex_model = "gpt-6".into();
        assert_eq!(p.executor(), "gpt-6 · Codex CLI");
        p.codex_preset = CodexPreset::AstraFast;
        assert_eq!(p.executor(), "gpt-6.3-astra · fast · Codex CLI");
        assert_eq!(of(p.vessel).model(&p), "gpt-6.3-astra");
    }

    #[test]
    fn every_choice_publishes_its_interface_text() {
        let list = published();
        let ids: Vec<_> = list.iter().map(|p| p["id"].as_str().unwrap()).collect();
        assert_eq!(
            ids,
            [
                "gemini",
                "carbon",
                "codex",
                "claude",
                "anthropic",
                "openai",
                "local",
                "compatible"
            ]
        );
        assert_eq!(list[1]["label"], "Gemini 4 Carbon · API");
        assert_eq!(list[1]["short"], "Carbon");
        assert_eq!(list[3]["label"], "Claude · Subscription");
        assert!(list
            .iter()
            .all(|p| !p["description"].as_str().unwrap().is_empty()));
    }

    #[test]
    fn a_gemini_model_is_a_setting_of_one_provider() {
        let mut p = Prefs {
            vessel: Vessel::Gemini,
            ..Default::default()
        };
        assert_eq!(of(p.vessel).model(&p), "gemini-4-neon");
        p.vessel = Vessel::Carbon;
        assert_eq!(of(p.vessel).model(&p), "gemini-4-carbon");
        assert_eq!(of(Vessel::Gemini).name(), of(Vessel::Carbon).name());
        assert_eq!(of(Vessel::Carbon).credential(), Some("google"));
    }

    #[test]
    fn only_key_providers_report_a_missing_key() {
        let empty = Keys::default();
        let p = Prefs::default();
        let full = Keys::fixture(&["google", "openai", "anthropic", "compatible", "claude"]);
        for v in ALL {
            assert_eq!(
                of(v).needs(&p, &full),
                match v {
                    Vessel::Codex | Vessel::Claude => of(v).needs(&p, &empty),
                    _ => None,
                }
            );
        }
        for (v, needs) in [
            (
                Vessel::Gemini,
                "Add a Google API key, or choose another model in Connections",
            ),
            (
                Vessel::Carbon,
                "Add a Google API key, or choose another model in Connections",
            ),
            (
                Vessel::Openai,
                "Add an OpenAI API key, or choose another model in Connections",
            ),
            (
                Vessel::Anthropic,
                "Add an Anthropic API key, or choose another model in Connections",
            ),
        ] {
            assert_eq!(of(v).needs(&p, &empty), Some(needs));
        }
        assert_eq!(of(Vessel::Local).needs(&p, &empty), None);
        assert_eq!(of(Vessel::Compatible).needs(&p, &empty), None);
        let token = Prefs {
            claude_use_token: true,
            ..Default::default()
        };
        assert_eq!(of(Vessel::Claude).needs(&token, &empty), None);
        assert!(ALL
            .iter()
            .all(|v| of(*v).on_device() == (*v == Vessel::Local)));
    }

    /// What the interface did per choice before it read these facts from
    /// the snapshot. A change here changes what the interface shows.
    #[test]
    fn every_choice_publishes_its_pinned_facts() {
        let pinned = [
            ("gemini", "gemini", "api", true, false),
            ("carbon", "gemini", "api", true, false),
            ("codex", "codex", "account", false, true),
            ("claude", "claude", "account", false, false),
            ("anthropic", "claude", "api", true, true),
            ("openai", "codex", "api", true, true),
            ("local", "local", "loopback", false, true),
            ("compatible", "compatible", "endpoint", false, true),
        ];
        let facts: Vec<_> = published()
            .iter()
            .map(|p| {
                (
                    p["id"].as_str().unwrap().to_owned(),
                    p["family"].as_str().unwrap().to_owned(),
                    p["billing"].as_str().unwrap().to_owned(),
                    p["needs_key"].as_bool().unwrap(),
                    p["lists_models"].as_bool().unwrap(),
                )
            })
            .collect();
        let pinned: Vec<_> = pinned
            .iter()
            .map(|&(id, family, billing, key, lists)| {
                (id.into(), family.into(), billing.into(), key, lists)
            })
            .collect::<Vec<(String, String, String, bool, bool)>>();
        assert_eq!(facts, pinned);
    }

    /// The interface tests and the audit mock read this file.
    #[test]
    fn the_interface_fixture_matches_the_published_list() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../scripts/fixtures/providers.json"
        );
        let fixture: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(fixture, Value::Array(published()));
    }

    /// A provider that says it lists models has a listing of its own.
    #[tokio::test]
    async fn listing_support_matches_the_model_call() {
        let http = Client::new();
        let k = Keys::default();
        // Ports nothing listens on, so a listing fails without leaving.
        let p = Prefs {
            local_url: "http://127.0.0.1:9/v1".into(),
            compatible_url: "https://127.0.0.1:9/v1".into(),
            ..Default::default()
        };
        // Codex lists through its command line tool, which a test must not
        // start.
        for v in choices().filter(|v| *v != Vessel::Codex) {
            let provider = of(v);
            let native = match provider.models(&http, &k, &p, false).await {
                Err(e) => e.to_string() == "This provider uses its own model list",
                Ok(_) => false,
            };
            assert_eq!(provider.lists_models(), !native, "{}", v.choice());
        }
    }

    #[tokio::test]
    async fn native_providers_keep_their_own_model_lists() {
        let http = Client::new();
        let k = Keys::default();
        let p = Prefs::default();
        for v in [Vessel::Gemini, Vessel::Carbon, Vessel::Claude] {
            let err = of(v).models(&http, &k, &p, false).await.unwrap_err();
            assert_eq!(err.to_string(), "This provider uses its own model list");
        }
    }
}
