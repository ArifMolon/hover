//! Honcho: what the user's other assistants learned about the user, read
//! from a Honcho server. Read only: writes stay in the local store until a
//! memory router decides where they go.
use super::{bound, Access, Hit, MemorySource};
use anyhow::{bail, Context, Result};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

pub const NAME: &str = "honcho";

const MAX_HITS: usize = 5;
/// One recall's HTTP call, under the seam's own limit.
const RECALL_LIMIT: Duration = Duration::from_millis(1500);

pub struct Honcho {
    config: bound::Honcho,
    http: reqwest::Client,
}

#[derive(Deserialize)]
struct Conclusion {
    id: Value,
    content: String,
    #[serde(default)]
    created_at: String,
}

impl Honcho {
    pub fn new(config: bound::Honcho) -> Self {
        Self::with_limit(config, RECALL_LIMIT)
    }

    /// `limit` bounds every HTTP call this source makes.
    pub fn with_limit(config: bound::Honcho, limit: Duration) -> Self {
        let http = reqwest::Client::builder()
            .timeout(limit)
            .build()
            .unwrap_or_default();
        Self { config, http }
    }

    /// `<url>/v3/workspaces/<workspace>/<tail…>`, each part escaped.
    fn url(&self, tail: &[&str]) -> Result<reqwest::Url> {
        let mut url = reqwest::Url::parse(&self.config.url)?;
        url.path_segments_mut()
            .ok()
            .context("Honcho url cannot take a path")?
            .pop_if_empty()
            .extend(["v3", "workspaces", &self.config.workspace])
            .extend(tail);
        Ok(url)
    }

    /// Semantic search of what Honcho concluded about the peer.
    async fn query(&self, query: &str) -> Result<Vec<Hit>> {
        let peer = &self.config.peer;
        let found: Vec<Conclusion> = self
            .http
            .post(self.url(&["conclusions", "query"])?)
            .json(&json!({
                "query": query,
                "top_k": MAX_HITS,
                "filters": {"observer": peer, "observed": peer},
            }))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(found
            .into_iter()
            .take(MAX_HITS)
            .enumerate()
            .map(|(rank, c)| Hit {
                id: c.id,
                body: c.content,
                at: c.created_at,
                score: (MAX_HITS - rank) as f64,
                read_only: false,
            })
            .collect())
    }
}

#[async_trait]
impl MemorySource for Honcho {
    fn name(&self) -> &str {
        NAME
    }
    fn access(&self) -> Access {
        Access::ReadOnly
    }
    /// An empty query lists nothing. A server that is down, slow or answers
    /// badly gives no hits and one log line, never an error.
    async fn recall(&self, query: &str) -> Result<Vec<Hit>> {
        if query.trim().is_empty() {
            return Ok(vec![]);
        }
        Ok(self.query(query).await.unwrap_or_else(|e| {
            eprintln!("Honcho recall failed: {e}");
            vec![]
        }))
    }
    async fn save(&self, _: &str) -> Result<Value> {
        bail!("Honcho memory is read-only")
    }
    async fn forget(&self, _: &Value) -> Result<bool> {
        bail!("Honcho memory is read-only")
    }
}

/// A local HTTP server that answers every request with one JSON body after
/// a delay, and keeps each request's first line and body.
#[cfg(test)]
pub(crate) mod fake {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    pub(crate) struct Server {
        pub url: String,
        pub requests: Arc<Mutex<Vec<(String, String)>>>,
    }

    pub(crate) async fn serve(reply: &'static str, delay: Duration) -> Server {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
        let seen = requests.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let seen = seen.clone();
                tokio::spawn(async move {
                    let Some(request) = read(&mut socket).await else {
                        return;
                    };
                    seen.lock().unwrap().push(request);
                    tokio::time::sleep(delay).await;
                    let answer = format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                        reply.len()
                    );
                    let _ = socket.write_all(answer.as_bytes()).await;
                });
            }
        });
        Server { url, requests }
    }

    /// The request's first line and its body.
    async fn read(socket: &mut tokio::net::TcpStream) -> Option<(String, String)> {
        let mut buffer = Vec::new();
        let mut chunk = [0; 4096];
        loop {
            let n = socket.read(&mut chunk).await.ok()?;
            if n == 0 {
                return None;
            }
            buffer.extend_from_slice(&chunk[..n]);
            let text = String::from_utf8_lossy(&buffer).to_string();
            let Some((head, body)) = text.split_once("\r\n\r\n") else {
                continue;
            };
            let length = head
                .lines()
                .find_map(|line| {
                    let line = line.to_ascii_lowercase();
                    let n = line.strip_prefix("content-length:")?;
                    n.trim().parse::<usize>().ok()
                })
                .unwrap_or(0);
            if body.len() >= length {
                let first = head.lines().next().unwrap_or_default().to_owned();
                return Some((first, body.to_owned()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const SIX: &str = r#"[
        {"id":"c_1-A","content":"Prefers tea","observer_id":"p","observed_id":"p","created_at":"2026-12-01T10:00:00Z"},
        {"id":"c_2","content":"Works on Sohi","observer_id":"p","observed_id":"p","created_at":"2026-12-02T10:00:00Z"},
        {"id":"c_3","content":"three","observer_id":"p","observed_id":"p","created_at":"2026-12-03T10:00:00Z"},
        {"id":"c_4","content":"four","observer_id":"p","observed_id":"p","created_at":"2026-12-04T10:00:00Z"},
        {"id":"c_5","content":"five","observer_id":"p","observed_id":"p","created_at":"2026-12-05T10:00:00Z"},
        {"id":"c_6","content":"six","observer_id":"p","observed_id":"p","created_at":"2026-12-06T10:00:00Z"}
    ]"#;

    fn config(url: &str) -> bound::Honcho {
        bound::Honcho {
            url: url.into(),
            workspace: "my space".into(),
            peer: "ayse".into(),
        }
    }

    #[tokio::test]
    async fn recall_maps_the_peers_conclusions_to_hits() {
        let server = fake::serve(SIX, Duration::ZERO).await;
        let honcho = Honcho::new(config(&format!("{}/base/", server.url)));
        let hits = honcho.recall("what does she drink").await.unwrap();
        assert_eq!(hits.len(), 5);
        assert_eq!(hits[0].id, json!("c_1-A"));
        assert_eq!(hits[0].body, "Prefers tea");
        assert_eq!(hits[0].at, "2026-12-01T10:00:00Z");
        assert!(hits[0].score > hits[1].score);
        let requests = server.requests.lock().unwrap().clone();
        assert_eq!(
            requests[0].0,
            "POST /base/v3/workspaces/my%20space/conclusions/query HTTP/1.1"
        );
        let body: Value = serde_json::from_str(&requests[0].1).unwrap();
        assert_eq!(
            body,
            json!({"query":"what does she drink","top_k":5,
                   "filters":{"observer":"ayse","observed":"ayse"}})
        );
    }

    #[tokio::test]
    async fn a_slow_server_is_cut_by_the_sources_own_limit() {
        assert!(RECALL_LIMIT < super::super::SOURCE_LIMIT);
        let server = fake::serve(SIX, Duration::from_secs(5)).await;
        let honcho = Honcho::with_limit(config(&server.url), Duration::from_millis(200));
        let start = Instant::now();
        assert!(honcho.recall("tea").await.unwrap().is_empty());
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
    }

    #[tokio::test]
    async fn a_server_that_is_down_or_answers_badly_gives_no_hits() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let down = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        let honcho = Honcho::new(config(&down));
        assert!(honcho.recall("tea").await.unwrap().is_empty());
        let server = fake::serve(r#"{"detail":"no"}"#, Duration::ZERO).await;
        let honcho = Honcho::new(config(&server.url));
        assert!(honcho.recall("tea").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn an_empty_query_asks_nothing_and_writes_are_refused() {
        let server = fake::serve(SIX, Duration::ZERO).await;
        let honcho = Honcho::new(config(&server.url));
        assert!(honcho.recall("  ").await.unwrap().is_empty());
        assert!(server.requests.lock().unwrap().is_empty());
        let saved = honcho.save("likes tea").await.unwrap_err();
        assert_eq!(saved.to_string(), "Honcho memory is read-only");
        let forgot = honcho.forget(&json!("c_1")).await.unwrap_err();
        assert_eq!(forgot.to_string(), "Honcho memory is read-only");
        assert!(server.requests.lock().unwrap().is_empty());
    }
}
