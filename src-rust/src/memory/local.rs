//! The adapter over Hover's own SQLite store.
use super::{Access, Hit, MemorySource};
use crate::{providers, settings::Keys, store::Store};
use anyhow::{Context, Result};
use async_trait::async_trait;
use reqwest::Client;
use serde_json::Value;

pub(super) const NAME: &str = "local";

pub(crate) struct Local<'a> {
    pub(super) store: &'a Store,
    pub(super) http: &'a Client,
    pub(super) keys: &'a Keys,
    pub(super) embedding: bool,
}

impl Local<'_> {
    async fn embed(&self, text: &str) -> Result<Vec<f32>> {
        if self.embedding && !text.is_empty() {
            providers::embedding(self.http, self.keys, text).await
        } else {
            Ok(vec![])
        }
    }
}

#[async_trait]
impl MemorySource for Local<'_> {
    fn name(&self) -> &str {
        NAME
    }
    fn access(&self) -> Access {
        Access::ReadWrite
    }
    async fn recall(&self, query: &str) -> Result<Vec<Hit>> {
        let vec = self.embed(query).await?;
        self.store
            .recall(query, &vec)?
            .into_iter()
            .map(|row| serde_json::from_value(row).context("Unreadable memory"))
            .collect()
    }
    async fn save(&self, text: &str) -> Result<Value> {
        let vec = self.embed(text).await?;
        Ok(self.store.save(text, &vec)?.into())
    }
    async fn forget(&self, id: &Value) -> Result<bool> {
        self.store.remove(id.as_i64().context("Missing memory")?)
    }
}
