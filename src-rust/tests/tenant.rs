//! Tenant settings against a local fixture admin: fetch, cache, fall back.
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::get,
    Router,
};
use reflexdesk::tenant::{parse, Origin, Tenant, TenantSettings, CACHE};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

const TOKEN: &str = "tok-7f3a9c-secret-installation";

fn document(version: &str) -> Value {
    json!({
        "schema_version": 1,
        "tenant": "myra-dental",
        "issued_at": version,
        "sources": [{"name": "panel", "kind": "http-mcp", "url": "https://panel.example/mcp", "auth": "oauth"}],
        "model": {"provider": "anthropic", "model": "claude-sonnet"},
        "permissions": {
            "patient_text": true,
            "whatsapp": {"draft": true, "send_each": false, "send_list": false, "daily_cap": 15}
        },
        "notes": "Kommo is in the browser at myra.kommo.com"
    })
}

/// What the fixture admin answers next: a status and a body.
type Reply = Arc<Mutex<(StatusCode, String)>>;

async fn settings(State(reply): State<Reply>, headers: HeaderMap) -> (StatusCode, String) {
    let bearer = format!("Bearer {TOKEN}");
    if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some(&bearer) {
        return (StatusCode::UNAUTHORIZED, "unknown installation".into());
    }
    reply.lock().unwrap().clone()
}

/// A fixture admin on a free local port, answering `reply`.
async fn admin(reply: Reply) -> String {
    let app = Router::new()
        .route("/v1/tenants/myra-dental/settings", get(settings))
        .with_state(reply);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

/// An address nothing listens on.
async fn down() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    format!("http://{}", listener.local_addr().unwrap())
}

fn ok(body: Value) -> Reply {
    Arc::new(Mutex::new((StatusCode::OK, body.to_string())))
}

fn tenant(admin: &str, dir: &std::path::Path, token: &'static str) -> Tenant {
    Tenant::new("myra-dental", admin, dir.to_path_buf(), move || {
        Some(token.to_string())
    })
}

#[tokio::test]
async fn admin_document_used_and_cached() {
    let dir = tempfile::tempdir().unwrap();
    let url = admin(ok(document("2026-12-20T10:00:00Z"))).await;
    let t = tenant(&url, dir.path(), TOKEN);
    assert!(matches!(t.current().1, Origin::Defaults { .. }));
    let (settings, origin) = t.refresh(&reqwest::Client::new()).await;
    assert!(matches!(origin, Origin::Admin { .. }), "{origin:?}");
    assert_eq!(settings.issued_at, "2026-12-20T10:00:00Z");
    assert!(settings.permissions.patient_text);
    assert_eq!(settings.permissions.whatsapp.daily_cap, 15);
    assert_eq!(settings.sources[0].name, "panel");
    assert_eq!(t.status()["source"], "admin");
    // A new start reads the cache before it asks the admin.
    let again = tenant(&url, dir.path(), TOKEN);
    let (cached, origin) = again.current();
    assert!(matches!(origin, Origin::Cache { .. }), "{origin:?}");
    assert_eq!(*cached, *settings);
}

#[tokio::test]
async fn admin_down_uses_cache() {
    let dir = tempfile::tempdir().unwrap();
    let url = admin(ok(document("v-cached"))).await;
    tenant(&url, dir.path(), TOKEN)
        .refresh(&reqwest::Client::new())
        .await;
    let t = tenant(&down().await, dir.path(), TOKEN);
    let (settings, origin) = t.refresh(&reqwest::Client::new()).await;
    assert_eq!(settings.issued_at, "v-cached");
    let Origin::Cache { why, .. } = origin else {
        panic!("{origin:?}")
    };
    assert!(why.contains("Could not reach the admin"), "{why}");
    let status = t.status();
    assert_eq!(status["source"], "cache");
    assert!(status["at"].as_u64().unwrap() > 0);
}

#[tokio::test]
async fn no_cache_gives_safe_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let t = tenant(&down().await, dir.path(), TOKEN);
    let (settings, origin) = t.refresh(&reqwest::Client::new()).await;
    let Origin::Defaults { why } = origin else {
        panic!("{origin:?}")
    };
    assert!(why.contains("Could not reach the admin"), "{why}");
    assert!(settings.sources.is_empty());
    assert!(settings.model.is_none());
    assert!(!settings.permissions.patient_text);
    let w = &settings.permissions.whatsapp;
    assert!(!w.draft && !w.send_each && !w.send_list && w.daily_cap == 0);
    assert_eq!(t.status()["source"], "defaults");
    assert!(t.status()["at"].is_null());
    assert!(!dir.path().join(CACHE).exists());
}

#[tokio::test]
async fn bad_document_keeps_last_good() {
    let dir = tempfile::tempdir().unwrap();
    let reply = ok(document("v-good"));
    let t = tenant(&admin(reply.clone()).await, dir.path(), TOKEN);
    t.refresh(&reqwest::Client::new()).await;
    let cache = std::fs::read(dir.path().join(CACHE)).unwrap();
    let mut bad = document("v-bad");
    bad["permissions"]["whatsapp"]["send_all"] = json!(true);
    for body in [
        bad.to_string(),
        "not json".into(),
        json!({"schema_version": 2}).to_string(),
    ] {
        *reply.lock().unwrap() = (StatusCode::OK, body);
        let (settings, origin) = t.refresh(&reqwest::Client::new()).await;
        assert_eq!(settings.issued_at, "v-good");
        let Origin::Cache { why, .. } = origin else {
            panic!("{origin:?}")
        };
        assert!(why.contains("refused"), "{why}");
        assert_eq!(std::fs::read(dir.path().join(CACHE)).unwrap(), cache);
    }
}

#[tokio::test]
async fn wrong_token_refused() {
    let dir = tempfile::tempdir().unwrap();
    let url = admin(ok(document("v1"))).await;
    let t = tenant(&url, dir.path(), "tok-of-another-clinic");
    let (settings, origin) = t.refresh(&reqwest::Client::new()).await;
    let Origin::Defaults { why } = origin else {
        panic!("{origin:?}")
    };
    assert!(why.contains("refused this installation"), "{why}");
    assert!(settings.sources.is_empty());
    // No token at all never asks the admin.
    let none = Tenant::new("myra-dental", &url, dir.path().to_path_buf(), || None);
    let (_, origin) = none.refresh(&reqwest::Client::new()).await;
    let Origin::Defaults { why } = origin else {
        panic!("{origin:?}")
    };
    assert!(why.contains("No tenant token"), "{why}");
}

#[tokio::test]
async fn a_revoked_token_drops_the_cached_permissions() {
    let dir = tempfile::tempdir().unwrap();
    let url = admin(ok(document("v-cached"))).await;
    tenant(&url, dir.path(), TOKEN)
        .refresh(&reqwest::Client::new())
        .await;
    // The admin no longer knows this installation (revoked, or a lost Mac).
    let t = tenant(&url, dir.path(), "tok-revoked");
    assert!(
        t.current().0.permissions.patient_text,
        "starts from the cache"
    );
    let (settings, origin) = t.refresh(&reqwest::Client::new()).await;
    let Origin::Defaults { why } = origin else {
        panic!("{origin:?}")
    };
    assert!(why.contains("refused this installation"), "{why}");
    assert_eq!(*settings, TenantSettings::safe("myra-dental"));
    assert!(
        !dir.path().join(CACHE).exists(),
        "the next start is safe too"
    );
}

#[tokio::test]
async fn a_403_keeps_the_cache() {
    // A proxy or a misconfigured admin, not a revocation: nothing is wiped.
    let dir = tempfile::tempdir().unwrap();
    let reply = ok(document("v-cached"));
    let t = tenant(&admin(reply.clone()).await, dir.path(), TOKEN);
    t.refresh(&reqwest::Client::new()).await;
    *reply.lock().unwrap() = (StatusCode::FORBIDDEN, String::new());
    let (settings, origin) = t.refresh(&reqwest::Client::new()).await;
    assert_eq!(settings.issued_at, "v-cached");
    assert!(matches!(origin, Origin::Cache { .. }), "{origin:?}");
    assert!(dir.path().join(CACHE).exists());
}

#[test]
fn unknown_permission_refused() {
    let mut doc = document("v1");
    doc["permissions"]["export_all"] = json!(true);
    let error = parse(&doc.to_string(), "myra-dental").unwrap_err();
    assert!(format!("{error:#}").contains("export_all"), "{error:#}");
    // An unknown top-level key is ignored and named.
    let mut doc = document("v1");
    doc["dashboard"] = json!({"theme": "dark"});
    let settings = parse(&doc.to_string(), "myra-dental").unwrap();
    assert_eq!(settings.ignored, ["dashboard"]);
    // Another tenant's document, a newer schema and a model key are refused.
    assert!(parse(&document("v1").to_string(), "other-clinic").is_err());
    let mut doc = document("v1");
    doc["schema_version"] = json!(2);
    assert!(parse(&doc.to_string(), "myra-dental").is_err());
    let mut doc = document("v1");
    doc["model"]["key"] = json!("sk-123");
    assert!(parse(&doc.to_string(), "myra-dental").is_err());
}

#[tokio::test]
async fn token_never_in_cache_or_log() {
    let dir = tempfile::tempdir().unwrap();
    let reply = ok(document("v1"));
    let url = admin(reply.clone()).await;
    let t = tenant(&url, dir.path(), TOKEN);
    let mut seen = vec![format!("{:?}", t.refresh(&reqwest::Client::new()).await)];
    seen.push(t.status().to_string());
    seen.push(std::fs::read_to_string(dir.path().join(CACHE)).unwrap());
    // Every failure path, too: refusal, bad document, server error, down.
    *reply.lock().unwrap() = (StatusCode::INTERNAL_SERVER_ERROR, TOKEN.into());
    seen.push(format!("{:?}", t.refresh(&reqwest::Client::new()).await));
    *reply.lock().unwrap() = (StatusCode::OK, format!("{{\"x\":\"{TOKEN}\""));
    seen.push(format!("{:?}", t.refresh(&reqwest::Client::new()).await));
    let mut echo = document("v2");
    echo["permissions"]["whatsapp"]["daily_cap"] = json!(TOKEN);
    *reply.lock().unwrap() = (StatusCode::OK, echo.to_string());
    seen.push(format!("{:?}", t.refresh(&reqwest::Client::new()).await));
    for admin in [down().await, url] {
        let other = Tenant::new("myra-dental", &admin, dir.path().to_path_buf(), || {
            Some(format!("{TOKEN}-wrong"))
        });
        seen.push(format!(
            "{:?}",
            other.refresh(&reqwest::Client::new()).await
        ));
        seen.push(other.status().to_string());
    }
    for text in seen {
        assert!(!text.contains(TOKEN), "{text}");
    }
}
