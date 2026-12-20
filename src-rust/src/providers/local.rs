//! A model server on this device, reached on loopback only.
use super::execution::{endpoint_generate, endpoint_models, Call, Menu, Provider};
use crate::settings::{Keys, Prefs, Vessel};
use anyhow::Result;
use futures_util::future::BoxFuture;
use reqwest::Client;

pub(super) struct Local;
impl Provider for Local {
    fn menu(&self, _: Vessel) -> Menu {
        Menu {
            label: "Local model",
            short: "Local model",
            description: "Use Ollama, LM Studio or another model server on this computer.",
        }
    }
    fn family(&self) -> &'static str {
        "local"
    }
    fn lists_models(&self) -> bool {
        true
    }
    fn name(&self) -> &'static str {
        "Local"
    }
    fn model<'a>(&self, p: &'a Prefs) -> &'a str {
        &p.local_model
    }
    fn credential(&self) -> Option<&'static str> {
        None
    }
    fn needs(&self, _: &Prefs, _: &Keys) -> Option<&'static str> {
        None
    }
    fn on_device(&self) -> bool {
        true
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
