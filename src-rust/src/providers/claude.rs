//! Claude through Claude Code, with the user's sign-in or an OAuth token.
use super::execution::{Call, Menu, Provider};
use crate::settings::{Keys, Prefs, Vessel};
use anyhow::Result;
use futures_util::future::BoxFuture;

pub(super) struct Claude;
impl Provider for Claude {
    fn menu(&self, _: Vessel) -> Menu {
        Menu {
            label: "Claude · Subscription",
            short: "Claude",
            description: "Uses your selected account through Claude Code.",
        }
    }
    fn family(&self) -> &'static str {
        "claude"
    }
    fn billing(&self) -> &'static str {
        "account"
    }
    fn name(&self) -> &'static str {
        "Claude CLI"
    }
    fn model<'a>(&self, p: &'a Prefs) -> &'a str {
        &p.claude_model
    }
    /// Read only when `claude_use_token` is on. Otherwise the CLI signs in.
    fn credential(&self) -> Option<&'static str> {
        Some("claude")
    }
    fn needs(&self, p: &Prefs, _: &Keys) -> Option<&'static str> {
        (!p.claude_use_token && super::executable("claude").is_none())
            .then_some("Install Claude Code, or choose another model in Connections")
    }
    fn generate<'a>(&'a self, call: Call<'a>) -> BoxFuture<'a, Result<String>> {
        Box::pin(super::subscription(
            "claude", call.k, call.p, call.text, call.image,
        ))
    }
}
