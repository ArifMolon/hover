//! The classifiers for what the router's rules leave unsure. A chain asks
//! its links in order, cheapest first: the entry point's own hint, then
//! Decision 2, then the main model. The first answer wins; a link that says
//! "not memory" ends the chain. Policy still runs on every answer, in
//! `route::decide`.
use super::route::{Classifier, Context, Op, Owner};
use async_trait::async_trait;
use std::sync::Mutex;

/// What one link of the chain makes of the words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Memory(Owner, Op),
    /// Sure the words are not a memory request: no later link is asked.
    NotMemory,
    /// No answer: the next link is asked.
    Pass,
}

/// One link of the chain.
#[async_trait]
pub trait Ask: Send + Sync {
    /// The model's name, as the route's `By::Model` shows it.
    fn name(&self) -> &'static str;
    async fn ask(&self, text: &str, ctx: &Context<'_>) -> Answer;
}

/// The memory source a voice tool's model already named, with the tool's
/// op. Free, so it goes first.
pub struct ToolHint(pub Op);

#[async_trait]
impl Ask for ToolHint {
    fn name(&self) -> &'static str {
        "tool hint"
    }
    async fn ask(&self, _: &str, ctx: &Context<'_>) -> Answer {
        ctx.hint
            .map_or(Answer::Pass, |owner| Answer::Memory(owner, self.0))
    }
}

/// Links asked in order until one answers.
pub struct Chain<'a> {
    links: Vec<Box<dyn Ask + 'a>>,
    /// The link that gave the last answer, for `name`.
    answered: Mutex<&'static str>,
}

impl<'a> Chain<'a> {
    pub fn new(links: Vec<Box<dyn Ask + 'a>>) -> Self {
        Self {
            links,
            answered: Mutex::new("none"),
        }
    }
}

#[async_trait]
impl Classifier for Chain<'_> {
    fn name(&self) -> &'static str {
        *self.answered.lock().unwrap()
    }
    async fn classify(&self, text: &str, ctx: &Context<'_>) -> Option<(Owner, Op)> {
        for link in &self.links {
            match link.ask(text, ctx).await {
                Answer::Memory(owner, op) => {
                    *self.answered.lock().unwrap() = link.name();
                    return Some((owner, op));
                }
                Answer::NotMemory => return None,
                Answer::Pass => {}
            }
        }
        None
    }
}
