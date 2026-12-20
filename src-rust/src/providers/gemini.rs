//! Gemini through the Google API. Which Gemini model runs is a setting of
//! this provider, carried by the `vessel` choice.
use super::execution::{Call, Menu, Provider};
use crate::{
    decision::base,
    settings::{request, Keys, Prefs, Vessel},
};
use anyhow::{ensure, Context, Result};
use futures_util::future::BoxFuture;
use serde_json::json;

#[derive(Debug, Default, Copy, Clone, Eq, PartialEq)]
pub enum GeminiModel {
    #[default]
    Neon,
    Carbon,
}
impl GeminiModel {
    pub const ALL: [Self; 2] = [Self::Neon, Self::Carbon];
    /// The `vessel` value settings files and the interface use.
    pub fn choice(self) -> &'static str {
        match self {
            Self::Neon => "gemini",
            Self::Carbon => "carbon",
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Neon => "gemini-4-neon",
            Self::Carbon => "gemini-4-carbon",
        }
    }
    /// The model list's label and short name.
    fn menu(self) -> (&'static str, &'static str) {
        match self {
            Self::Neon => ("Gemini 4 Neon · API", "Neon"),
            Self::Carbon => ("Gemini 4 Carbon · API", "Carbon"),
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::Neon => "Gemini 4 Neon",
            Self::Carbon => "Gemini 4 Carbon",
        }
    }
}
fn chosen(v: Vessel) -> GeminiModel {
    match v {
        Vessel::Google(m) => m,
        _ => GeminiModel::default(),
    }
}

pub(super) struct Gemini;
impl Provider for Gemini {
    fn menu(&self, v: Vessel) -> Menu {
        let (label, short) = chosen(v).menu();
        Menu {
            label,
            short,
            description: "Google AI credits · Shares a key with Decision 2 and Gemini Live.",
        }
    }
    fn family(&self) -> &'static str {
        "gemini"
    }
    fn name(&self) -> &'static str {
        "Google API"
    }
    fn model<'a>(&self, p: &'a Prefs) -> &'a str {
        chosen(p.vessel).id()
    }
    fn label(&self, p: &Prefs) -> String {
        format!("{} · {}", chosen(p.vessel).title(), self.name())
    }
    fn credential(&self) -> Option<&'static str> {
        Some("google")
    }
    fn needs(&self, _: &Prefs, k: &Keys) -> Option<&'static str> {
        self.credential()
            .filter(|c| !k.present(c))
            .map(|_| "Add a Google API key, or choose another model in Connections")
    }
    fn generate<'a>(&'a self, call: Call<'a>) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let model = self.model(call.p);
            let mut parts = vec![json!({"text":call.text})];
            if let Some(jpeg) = call.image {
                parts.push(json!({"inlineData":{"mimeType":"image/jpeg","data":jpeg}}))
            }
            let mut config = json!({"thinkingConfig":{"thinkingLevel":"LOW"}});
            if call.structured {
                config["responseMimeType"] = json!("application/json")
            }
            let v = request(
                call.http
                    .post(format!("{}/models/{model}:generateContent", base()))
                    .header("x-goog-api-key", call.k.need("google")?)
                    .json(&json!({"contents":[{"parts":parts}],"generationConfig":config})),
                model,
            )
            .await?;
            let candidate = &v["candidates"][0];
            ensure!(
                candidate["finishReason"].is_null() || candidate["finishReason"] == "STOP",
                "The model stopped before answering"
            );
            Ok(candidate["content"]["parts"]
                .as_array()
                .context("No model response")?
                .iter()
                .filter(|s| s["thought"] != true)
                .filter_map(|s| s["text"].as_str())
                .collect())
        })
    }
}
