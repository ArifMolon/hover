//! Any remote server with a supported wire format. Its key is scoped to the
//! endpoint, and OpenRouter's key is used for OpenRouter.
use super::execution::{endpoint_generate, endpoint_models, Call, Menu, Provider};
use crate::settings::{Keys, Prefs, Vessel};
use anyhow::Result;
use futures_util::future::BoxFuture;
use reqwest::Client;

pub(super) struct Compatible;
impl Provider for Compatible {
    fn menu(&self, _: Vessel) -> Menu {
        Menu {
            label: "Compatible API",
            short: "Compatible API",
            description:
                "This HTTPS endpoint receives your requests. Its key is tied to the saved API base.",
        }
    }
    fn family(&self) -> &'static str {
        "compatible"
    }
    fn billing(&self) -> &'static str {
        "endpoint"
    }
    fn lists_models(&self) -> bool {
        true
    }
    fn name(&self) -> &'static str {
        "Compatible API"
    }
    fn model<'a>(&self, p: &'a Prefs) -> &'a str {
        &p.compatible_model
    }
    fn credential(&self) -> Option<&'static str> {
        Some("compatible")
    }
    fn needs(&self, _: &Prefs, _: &Keys) -> Option<&'static str> {
        None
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
