//! The execution provider seam. Each provider module owns its label,
//! credential, readiness message, model setting, generate call and model
//! listing. Callers choose a provider once, with `of`.
use super::{anthropic, claude, codex, compatible, gemini, local, openai};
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
const CHOICES: [Vessel; 8] = [
    Vessel::Gemini,
    Vessel::Carbon,
    Vessel::Codex,
    Vessel::Claude,
    Vessel::Anthropic,
    Vessel::Openai,
    Vessel::Local,
    Vessel::Compatible,
];
/// Each choice with its `vessel` value and its interface text.
pub(crate) fn published() -> Vec<Value> {
    CHOICES
        .iter()
        .map(|&v| {
            let m = of(v).menu(v);
            json!({"id":v,"label":m.label,"short":m.short,"description":m.description})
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
