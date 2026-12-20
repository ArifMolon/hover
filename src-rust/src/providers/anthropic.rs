//! Anthropic's Messages API. Base URL and wire format live in `endpoint::Target`.
use super::execution::{endpoint_generate, endpoint_models, Call, Menu, Provider};
use crate::settings::{Keys, Prefs, Vessel};
use anyhow::Result;
use futures_util::future::BoxFuture;
use reqwest::Client;

pub(super) struct Anthropic;
impl Provider for Anthropic {
    fn menu(&self, _: Vessel) -> Menu {
        Menu {
            label: "Anthropic API",
            short: "Anthropic API",
            description: "Uses the Messages API with your Anthropic key.",
        }
    }
    fn family(&self) -> &'static str {
        "claude"
    }
    fn lists_models(&self) -> bool {
        true
    }
    fn name(&self) -> &'static str {
        "Anthropic API"
    }
    fn model<'a>(&self, p: &'a Prefs) -> &'a str {
        &p.anthropic_model
    }
    fn credential(&self) -> Option<&'static str> {
        Some("anthropic")
    }
    fn needs(&self, _: &Prefs, k: &Keys) -> Option<&'static str> {
        self.credential()
            .filter(|c| !k.present(c))
            .map(|_| "Add an Anthropic API key, or choose another model in Connections")
    }
    fn generate<'a>(&'a self, call: Call<'a>) -> BoxFuture<'a, Result<String>> {
        endpoint_generate(call)
    }
    fn models<'a>(
        &'a self,
        http: &'a Client,
        k: &'a Keys,
        p: &'a Prefs,
        _: bool,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        endpoint_models(http, k, p)
    }
}
