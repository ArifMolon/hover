//! Tenant settings: the document a tenant pack's admin hands out. A tenant
//! build asks its admin at start, keeps the last good document in the data
//! folder, and falls back to it, then to safe defaults. It never writes to
//! `Prefs`. The installation token proves the tenant to the admin; it is never
//! logged, cached or put in an error.
use crate::{brand, settings};
use anyhow::{bail, ensure, Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// The last good document, in the data folder.
pub const CACHE: &str = "tenant-settings.json";
const SCHEMA: u32 = 1;
/// How often a running tenant build asks its admin again.
pub const REFRESH: std::time::Duration = std::time::Duration::from_secs(15 * 60);
const LIMIT: usize = 256 * 1024;
/// The admin's 401: it does not know this installation's token (revoked,
/// or a lost Mac). The admin answers it for an unknown token only.
#[derive(Debug)]
struct Revoked;
impl std::fmt::Display for Revoked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The admin refused this installation's token")
    }
}
impl std::error::Error for Revoked {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TenantSettings {
    pub schema_version: u32,
    pub tenant: String,
    pub issued_at: String,
    #[serde(default)]
    pub sources: Vec<SourceSpec>,
    #[serde(default)]
    pub model: Option<ModelSpec>,
    pub permissions: Permissions,
    #[serde(default)]
    pub notes: String,
    /// Top-level keys this build does not know, ignored.
    #[serde(skip)]
    pub ignored: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceSpec {
    pub name: String,
    pub kind: SourceKind,
    pub url: String,
    pub auth: SourceAuth,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceKind {
    HttpMcp,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceAuth {
    Oauth,
}

/// Provider and model name only: the key never comes from the admin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelSpec {
    pub provider: String,
    pub model: String,
}

/// What the tenant allows. A missing permission is off; an unknown one refuses
/// the whole document.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Permissions {
    pub patient_text: bool,
    pub whatsapp: WhatsApp,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct WhatsApp {
    pub draft: bool,
    pub send_each: bool,
    pub send_list: bool,
    pub daily_cap: u32,
}

impl TenantSettings {
    /// No outside sources, no model choice, patient text and every send mode off.
    pub fn safe(tenant: &str) -> Self {
        Self {
            schema_version: SCHEMA,
            tenant: tenant.into(),
            issued_at: String::new(),
            sources: Vec::new(),
            model: None,
            permissions: Permissions::default(),
            notes: String::new(),
            ignored: Vec::new(),
        }
    }
}

/// Said when patient text is off and a request asks for a WhatsApp message.
pub const NO_PATIENT_TEXT: &str =
    "Patient messages are switched off for this clinic, so I cannot draft or send WhatsApp messages.";
/// Why a patient chat window never reached the model.
pub const WITHHELD: &str = "Patient chat withheld by this clinic's settings";
/// The most of the admin's notes the planner gets.
pub const NOTES_LIMIT: usize = 2000;

impl Permissions {
    /// The plain refusal for a request to draft or send a WhatsApp message
    /// while patient text is off. Each send mode is gated per step in `whatsapp`.
    pub fn refusal(&self, request: &str) -> Option<&'static str> {
        // "WhatsApp'tan", "WhatsApp'a" and "whats app" all start this way.
        static WHATSAPP: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)\bwhats\s?app|\b(?:on|via|over)\s+wa\b").unwrap());
        // Word starts, so Turkish suffixes (yazar, gönderir, iletin) match too.
        static MESSAGE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r"(?i)\b(?:message|text|send|draft|write|reply|answer|tell|notify|ping|contact|mesaj|gönder|yaz|taslak|cevap|yanıt|ilet|at)",
            )
            .unwrap()
        });
        (!self.patient_text && WHATSAPP.is_match(request) && MESSAGE.is_match(request))
            .then_some(NO_PATIENT_TEXT)
    }
}

impl TenantSettings {
    /// The admin's notes for the planner, cut to `NOTES_LIMIT` characters.
    pub fn planner_notes(&self) -> String {
        self.notes.chars().take(NOTES_LIMIT).collect()
    }
}

/// Whether a window may show patient chat (WhatsApp, Kommo / amoCRM).
/// A browser window counts as one unless `address`, its page, is readable
/// and on none of their domains: an unknown page fails closed.
pub fn patient_window(app: &str, title: &str, address: Option<&str>) -> bool {
    shows(
        app,
        title,
        address,
        &["whatsapp", "kommo", "amocrm"],
        &[
            "whatsapp.com",
            "wa.me",
            "kommo.com",
            "amocrm.com",
            "amocrm.ru",
        ],
    )
}

/// Whether a window shows WhatsApp: `None` for a browser page whose address
/// cannot be read. Unlike `patient_window`, the caller decides how to fail.
pub fn whatsapp_window(app: &str, title: &str, address: Option<&str>) -> Option<bool> {
    matches(
        app,
        title,
        address,
        &["whatsapp"],
        &["whatsapp.com", "wa.me"],
    )
}

const KOMMO: [&str; 3] = ["kommo.com", "amocrm.com", "amocrm.ru"];

/// Whether a window shows Kommo / amoCRM: `None` for a browser page whose
/// address cannot be read, as in `whatsapp_window`.
pub fn kommo_window(app: &str, title: &str, address: Option<&str>) -> Option<bool> {
    matches(app, title, address, &["kommo", "amocrm"], &KOMMO)
}

/// Whether `url` is on a Kommo / amoCRM host. Rust code never calls one:
/// Kommo work goes through the browser, never its API.
pub fn kommo_host(url: &str) -> bool {
    host(url).is_some_and(|h| on(&h, &KOMMO))
}

fn host(url: &str) -> Option<String> {
    let url = reqwest::Url::parse(url).ok()?;
    Some(url.host_str()?.trim_end_matches('.').to_ascii_lowercase())
}

fn on(host: &str, domains: &[&str]) -> bool {
    domains
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

fn shows(app: &str, title: &str, address: Option<&str>, names: &[&str], domains: &[&str]) -> bool {
    matches(app, title, address, names, domains).unwrap_or(true)
}

fn matches(
    app: &str,
    title: &str,
    address: Option<&str>,
    names: &[&str],
    domains: &[&str],
) -> Option<bool> {
    let named = format!("{app} {title}").to_lowercase();
    if names.iter().any(|n| named.contains(n)) {
        return Some(true);
    }
    if !crate::navigation::is_browser(app) {
        return Some(false);
    }
    Some(on(&host(address?)?, domains))
}

/// Where the settings in use came from, and when.
#[derive(Clone, Debug, PartialEq)]
pub enum Origin {
    Admin { at: SystemTime },
    Cache { at: SystemTime, why: String },
    Defaults { why: String },
}

/// Validate a settings document for `tenant`.
pub fn parse(json: &str, tenant: &str) -> Result<TenantSettings> {
    const KNOWN: [&str; 7] = [
        "schema_version",
        "tenant",
        "issued_at",
        "sources",
        "model",
        "permissions",
        "notes",
    ];
    let Value::Object(mut doc) = serde_json::from_str(json).context("Not JSON")? else {
        bail!("Not a settings object");
    };
    let version = doc.get("schema_version").and_then(Value::as_u64);
    ensure!(
        version == Some(SCHEMA.into()),
        "Unsupported schema_version {version:?}"
    );
    let ignored: Vec<String> = doc
        .keys()
        .filter(|k| !KNOWN.contains(&k.as_str()))
        .cloned()
        .collect();
    doc.retain(|k, _| KNOWN.contains(&k.as_str()));
    let mut settings: TenantSettings = serde_json::from_value(Value::Object(doc))?;
    ensure!(
        settings.tenant == tenant,
        "The document is for another tenant"
    );
    for source in &settings.sources {
        ensure!(
            source.url.starts_with("https://"),
            "Source {} must use https",
            source.name
        );
        ensure!(
            !kommo_host(&source.url),
            "Source {} is on Kommo: Kommo is used in the browser, never through its API",
            source.name
        );
    }
    settings.ignored = ignored;
    Ok(settings)
}

#[derive(Serialize, Deserialize)]
struct Cached {
    fetched_at: u64,
    document: TenantSettings,
}

type TokenSource = Box<dyn Fn() -> Option<String> + Send + Sync>;

pub struct Tenant {
    id: String,
    admin: String,
    dir: PathBuf,
    token: TokenSource,
    state: Mutex<(Arc<TenantSettings>, Origin)>,
}

impl Tenant {
    /// The tenant this build was made for, if it is a tenant pack.
    pub fn from_build() -> Option<Tenant> {
        let (id, admin) = (brand::TENANT?, brand::ADMIN?);
        // The token travels in a header: plain http only to this machine, even
        // when a build skipped the pack loader's check.
        if !safe_admin(admin) {
            eprintln!("Tenant admin address refused: https only, or http://127.0.0.1");
            return None;
        }
        Some(Self::new(id, admin, settings::data_dir(), move || {
            installation_token(id)
        }))
    }

    /// Starts from the cache, or from safe defaults when there is none.
    pub fn new(
        id: &str,
        admin: &str,
        dir: PathBuf,
        token: impl Fn() -> Option<String> + Send + Sync + 'static,
    ) -> Tenant {
        let start = match read_cache(&dir.join(CACHE), id) {
            Some((at, doc)) => (
                Arc::new(doc),
                Origin::Cache {
                    at,
                    why: "Not checked with the admin yet".into(),
                },
            ),
            None => (
                Arc::new(TenantSettings::safe(id)),
                Origin::Defaults {
                    why: "No saved settings yet".into(),
                },
            ),
        };
        Tenant {
            id: id.into(),
            admin: admin.trim_end_matches('/').into(),
            dir,
            token: Box::new(token),
            state: Mutex::new(start),
        }
    }

    pub fn current(&self) -> (Arc<TenantSettings>, Origin) {
        self.state.lock().unwrap().clone()
    }

    /// Ask the admin. A good answer is used and cached; a token the admin
    /// does not know (401) drops to safe defaults and deletes the cache; anything else
    /// keeps the settings in use and says why.
    pub async fn refresh(&self, http: &reqwest::Client) -> (Arc<TenantSettings>, Origin) {
        let next = match self.fetch(http).await {
            Ok(doc) => {
                let at = SystemTime::now();
                let saved = self.save(&doc, at);
                let doc = Arc::new(doc);
                match saved {
                    Ok(()) => (doc, Origin::Admin { at }),
                    Err(e) => (
                        doc,
                        Origin::Cache {
                            at,
                            why: format!("Could not save the settings: {e}"),
                        },
                    ),
                }
            }
            // A revoked installation keeps nothing: no permission outlives the admin's no.
            Err(why) if why.is::<Revoked>() => {
                let _ = std::fs::remove_file(self.dir.join(CACHE));
                let why = Revoked.to_string();
                (
                    Arc::new(TenantSettings::safe(&self.id)),
                    Origin::Defaults { why },
                )
            }
            Err(why) => {
                let (doc, before) = self.current();
                let why = format!("{why:#}");
                let origin = match before {
                    Origin::Admin { at } | Origin::Cache { at, .. } => Origin::Cache { at, why },
                    Origin::Defaults { .. } => Origin::Defaults { why },
                };
                (doc, origin)
            }
        };
        *self.state.lock().unwrap() = next.clone();
        next
    }

    /// One line's worth for the console: source, when, version, why.
    pub fn status(&self) -> Value {
        let (doc, origin) = self.current();
        let ms = |at: SystemTime| {
            at.duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64
        };
        let (source, at, why) = match origin {
            Origin::Admin { at } => ("admin", Some(ms(at)), None),
            Origin::Cache { at, why } => ("cache", Some(ms(at)), Some(why)),
            Origin::Defaults { why } => ("defaults", None, Some(why)),
        };
        json!({
            "tenant": self.id,
            "source": source,
            "at": at,
            "issued_at": doc.issued_at,
            "why": why,
            "ignored": doc.ignored,
        })
    }

    async fn fetch(&self, http: &reqwest::Client) -> Result<TenantSettings> {
        let token = (self.token)()
            .filter(|t| !t.trim().is_empty())
            .context("No tenant token on this Mac; ask Semroi to install one")?;
        let url = format!("{}/v1/tenants/{}/settings", self.admin, self.id);
        // Errors are written here, never passed through: none may carry the token.
        let mut response = http
            .get(url)
            .bearer_auth(&token)
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(|_| anyhow::anyhow!("Could not reach the admin"))?;
        let status = response.status();
        if status.as_u16() == 401 {
            return Err(Revoked.into());
        }
        if status.as_u16() == 403 {
            bail!("The admin refused this installation's token");
        }
        ensure!(
            status.is_success(),
            "The admin answered {}",
            status.as_u16()
        );
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| anyhow::anyhow!("The admin's answer was cut off"))?
        {
            body.extend_from_slice(&chunk);
            ensure!(body.len() <= LIMIT, "The admin's answer is too large");
        }
        let text = String::from_utf8(body).context("The admin's answer is not text")?;
        parse(&text, &self.id).map_err(|e| {
            // A type error quotes the value it met; the token is never one to show.
            let reason = format!("{e:#}").replace(&token, "[token]");
            anyhow::anyhow!("The admin's settings were refused: {reason}")
        })
    }

    fn save(&self, doc: &TenantSettings, at: SystemTime) -> Result<()> {
        use std::io::Write;
        settings::private_dir(&self.dir)?;
        let cached = Cached {
            fetched_at: at.duration_since(UNIX_EPOCH)?.as_secs(),
            document: doc.clone(),
        };
        let mut file = tempfile::NamedTempFile::new_in(&self.dir)?;
        file.write_all(&serde_json::to_vec_pretty(&cached)?)?;
        file.persist(self.dir.join(CACHE))?;
        Ok(())
    }
}

fn read_cache(path: &std::path::Path, tenant: &str) -> Option<(SystemTime, TenantSettings)> {
    let text = std::fs::read_to_string(path).ok()?;
    let cached: Cached = serde_json::from_str(&text).ok()?;
    // Re-validate: a cache is only as good as the document it holds.
    let document = parse(&serde_json::to_string(&cached.document).ok()?, tenant).ok()?;
    Some((
        UNIX_EPOCH + Duration::from_secs(cached.fetched_at),
        document,
    ))
}

/// The installation token: the OS credential store, service named after the
/// tenant, or `HOVER_TENANT_TOKEN` in an isolated profile.
fn installation_token(tenant: &str) -> Option<String> {
    let token = if settings::isolated_dir().is_some() {
        std::env::var("HOVER_TENANT_TOKEN").ok()
    } else {
        keychain(tenant)
    };
    token
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

/// https anywhere, or http to 127.0.0.1 only (an exact host, not a prefix).
fn safe_admin(admin: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(admin) else {
        return false;
    };
    match url.scheme() {
        "https" => url.host_str().is_some(),
        "http" => url.host_str() == Some("127.0.0.1") && url.username().is_empty(),
        _ => false,
    }
}

#[cfg(target_os = "macos")]
fn keychain(tenant: &str) -> Option<String> {
    let bytes = security_framework::passwords::get_generic_password(tenant, "token").ok()?;
    String::from_utf8(bytes).ok()
}
#[cfg(not(target_os = "macos"))]
fn keychain(_: &str) -> Option<String> {
    None
}

#[cfg(test)]
mod admin_rule {
    use super::safe_admin;
    #[test]
    fn https_or_local_http_only() {
        for (url, ok) in [
            ("https://admin.semroi.com", true),
            ("http://127.0.0.1:8787", true),
            ("http://evil.example", false),
            ("http://127.0.0.1.evil.com", false),
            ("http://127.0.0.1@evil.com", false),
            ("ftp://127.0.0.1", false),
            ("not a url", false),
        ] {
            assert_eq!(safe_admin(url), ok, "{url}");
        }
    }
}
