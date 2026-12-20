//! A remote MCP server the tenant's settings list (kind `http-mcp`), over
//! Streamable HTTP: JSON-RPC by POST, answered as JSON or as an event
//! stream. Its tools are named `<source>_<tool>` and follow the stdio
//! client's rules: flat arguments only, the approval card unless the tool
//! says it only reads, and the registry's guard, redaction and caps.
//!
//! Sign-in is OAuth 2.1: the server's protected-resource metadata (RFC
//! 9728) names its authorization server, whose metadata (RFC 8414) gives the
//! endpoints. The app registers itself (RFC 7591) for one loopback redirect
//! `http://127.0.0.1:<port>/callback`, sends the browser there with a PKCE
//! S256 challenge, and trades the code for tokens. The tokens live in the OS
//! credential store under `<tenant>-mcp-<source>`, account the server's
//! origin, and are sent only to that origin; an isolated profile keeps them
//! in memory only. Every sign-in address must be https.
//!
//! A 401 is never an empty answer: the token is refreshed once, and when
//! that fails the source needs sign-in and the model is told so. A 401 or a
//! redirect means the server did not run the call: after a 401 it is sent
//! again with the refreshed token; a redirect off the server asks for
//! sign-in. A call sent whose answer is lost is reported "may have happened" and never
//! sent again. No token, argument or answer is logged.
use super::{mcp_client, Ask, Source, SourceTool};
use crate::model::short;
use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use futures_util::future::BoxFuture;
use reqwest::{header, Client, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

/// One answer from the server is read up to this many bytes.
const BODY_CAP: usize = 4 << 20;
/// Metadata, registration and token answers are small.
const META_CAP: usize = 64 << 10;
/// One event of an event stream.
const EVENT_CAP: usize = 1 << 20;
/// Tools read from the list, over all its pages.
const LIST_CAP: usize = 500;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// The handshake, the tool list, a token refresh: each request.
    pub request: Duration,
    /// One tool call.
    pub call: Duration,
    /// How long the browser sign-in may take.
    pub sign_in: Duration,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            request: Duration::from_secs(15),
            // Under the shared client's own 55 s timeout.
            call: Duration::from_secs(50),
            sign_in: Duration::from_secs(300),
        }
    }
}

/// Whether the source can be used now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthStatus {
    SignedIn,
    NeedsSignIn,
    /// Signed in or not, the source could not be used; the reason is ours.
    Refused(String),
}

/// What sign-in left: the tokens and what a refresh needs.
#[derive(Clone, Serialize, Deserialize)]
struct Tokens {
    access: String,
    refresh: Option<String>,
    client_id: String,
    token_endpoint: String,
    resource: String,
}
impl Tokens {
    /// The origin of the server they were given for.
    fn origin(&self) -> Option<String> {
        Some(origin(&Url::parse(&self.resource).ok()?))
    }
}
fn origin(url: &Url) -> String {
    url.origin().ascii_serialization()
}

/// Where a source's tokens are kept. Clones share them.
#[derive(Clone)]
pub struct Vault {
    /// The credential store service, or none: memory only.
    service: Option<String>,
    memory: Arc<Mutex<Option<Tokens>>>,
}
impl Vault {
    /// In memory only, gone when the app quits.
    pub fn memory() -> Self {
        Self {
            service: None,
            memory: Default::default(),
        }
    }
    /// The OS credential store, service `<tenant>-mcp-<source>`; memory in an
    /// isolated profile.
    pub fn for_source(tenant: &str, source: &str) -> Self {
        Self {
            service: crate::settings::isolated_dir()
                .is_none()
                .then(|| format!("{tenant}-mcp-{source}")),
            memory: Default::default(),
        }
    }
    /// The tokens given for this origin; none for any other.
    fn get(&self, origin: &str) -> Option<Tokens> {
        let mut memory = self.memory.lock().unwrap();
        let ours = |t: &Tokens| t.origin().as_deref() == Some(origin);
        if !memory.as_ref().is_some_and(ours) {
            let kept = self
                .service
                .as_deref()
                .and_then(|service| keychain::get(service, origin))
                .and_then(|raw| serde_json::from_str::<Tokens>(&raw).ok())
                .filter(ours)?;
            *memory = Some(kept);
        }
        memory.clone()
    }
    /// Kept in memory first, so a credential store error still leaves them
    /// usable until the app quits.
    fn set(&self, tokens: Tokens) -> Result<()> {
        let origin = tokens.origin().context("The sign-in names no server")?;
        let raw = serde_json::to_string(&tokens)?;
        *self.memory.lock().unwrap() = Some(tokens);
        if let Some(service) = &self.service {
            keychain::set(service, &origin, &raw)?;
        }
        Ok(())
    }
}
#[cfg(target_os = "macos")]
mod keychain {
    use security_framework::passwords::{get_generic_password, set_generic_password};
    pub fn get(service: &str, account: &str) -> Option<String> {
        String::from_utf8(get_generic_password(service, account).ok()?).ok()
    }
    pub fn set(service: &str, account: &str, value: &str) -> anyhow::Result<()> {
        Ok(set_generic_password(service, account, value.as_bytes())?)
    }
}
#[cfg(not(target_os = "macos"))]
mod keychain {
    pub fn get(_: &str, _: &str) -> Option<String> {
        None
    }
    pub fn set(_: &str, _: &str, _: &str) -> anyhow::Result<()> {
        Ok(())
    }
}

/// What one POST came to.
enum Sent {
    /// The server's answer: its result, or its own error message.
    Answer(std::result::Result<Value, String>),
    /// Notifications have no answer.
    Accepted,
    /// The token was refused; the server ran nothing.
    Unauthorized,
    /// The session ended on the server; it ran nothing.
    SessionGone,
    /// The server refused before running anything.
    Refused(u16),
    /// The server answered the handshake with an error.
    HandshakeRefused,
    /// The answer was larger than is read; the call may have run.
    TooLarge,
    /// Nothing reached the server.
    Unreachable,
    /// Sent, and no usable answer came: it may have run.
    Lost,
}

/// One remote MCP server as a tool source.
pub struct HttpMcp {
    name: String,
    url: Url,
    /// `url`'s origin: the only one its tokens are sent to.
    origin: String,
    http: Client,
    vault: Vault,
    limits: Limits,
    /// Plain http to this computer for the sign-in addresses; tests only.
    loopback_http: bool,
    /// The tools and their own names, from the last good listing.
    /// shortcut: each listing leaks the previous one, which a running call
    /// may still read; a listing happens only at start, on a settings
    /// refresh and after a sign-in.
    tools: Mutex<&'static (Vec<SourceTool>, Vec<String>)>,
    status: Mutex<AuthStatus>,
    /// Held by the sign-in that is running.
    signing: tokio::sync::Mutex<()>,
    /// Held while a token is refreshed, so parallel 401s refresh once.
    refreshing: tokio::sync::Mutex<()>,
    /// `None` before the handshake; then the server's session id, if any.
    session: tokio::sync::Mutex<Option<Option<String>>>,
    next: AtomicU64,
}

impl HttpMcp {
    /// Not connected yet: call `connect`. `http` must not follow redirects.
    pub fn new(name: &str, url: Url, vault: Vault, http: Client, limits: Limits) -> Self {
        static NONE: (Vec<SourceTool>, Vec<String>) = (vec![], vec![]);
        Self {
            name: name.into(),
            origin: origin(&url),
            url,
            http,
            vault,
            limits,
            loopback_http: false,
            tools: Mutex::new(&NONE),
            status: Mutex::new(AuthStatus::NeedsSignIn),
            signing: Default::default(),
            refreshing: Default::default(),
            session: tokio::sync::Mutex::new(None),
            next: AtomicU64::new(0),
        }
    }
    /// Tests only: accept plain http sign-in addresses on 127.0.0.1, as a
    /// local fake serves them. It has no effect in a release build, so no
    /// caller can open plain http to the sign-in there.
    #[doc(hidden)]
    pub fn allow_loopback_http(mut self) -> Self {
        self.loopback_http = cfg!(debug_assertions);
        self
    }
    /// https anywhere; plain http only to this computer, and only in tests.
    fn safe(&self, url: &Url) -> bool {
        match url.scheme() {
            "https" => url.host_str().is_some(),
            "http" => {
                self.loopback_http
                    && url.host_str() == Some("127.0.0.1")
                    && url.username().is_empty()
            }
            _ => false,
        }
    }
    fn tokens(&self) -> Option<Tokens> {
        self.vault.get(&self.origin)
    }
    pub fn url(&self) -> &Url {
        &self.url
    }
    pub fn status(&self) -> AuthStatus {
        self.status.lock().unwrap().clone()
    }
    fn set_status(&self, status: AuthStatus) -> AuthStatus {
        *self.status.lock().unwrap() = status.clone();
        status
    }

    /// Handshake and list the tools with the kept token. Without one, or
    /// when it is refused and cannot be refreshed, the source needs sign-in.
    pub async fn connect(&self) -> AuthStatus {
        if self.tokens().is_none() {
            return self.set_status(AuthStatus::NeedsSignIn);
        }
        let status = match self.list().await {
            Ok(Some(raw)) => {
                let (mut tools, originals) = mcp_client::listed(&self.name, &raw);
                // Only a tool that says it only reads skips the card here:
                // `destructiveHint: false` alone still writes.
                for tool in &mut tools {
                    tool.irreversible = !tool.read_only;
                }
                *self.tools.lock().unwrap() = Box::leak(Box::new((tools, originals)));
                AuthStatus::SignedIn
            }
            Ok(None) => AuthStatus::NeedsSignIn,
            Err(e) => AuthStatus::Refused(format!("{e:#}")),
        };
        self.set_status(status)
    }

    /// Every tool, following `nextCursor`. `None` when sign-in is needed.
    async fn list(&self) -> Result<Option<Vec<Value>>> {
        let mut tools = vec![];
        let mut cursor = Value::Null;
        for _ in 0..mcp_client::PAGES {
            let params = if cursor.is_null() {
                json!({})
            } else {
                json!({ "cursor": cursor })
            };
            let page = match self
                .request("tools/list", params, self.limits.request, true)
                .await?
            {
                Sent::Answer(Ok(page)) => page,
                Sent::Answer(Err(m)) => bail!(
                    "{} refused to list its tools: {}",
                    self.name,
                    short(&m, 200)
                ),
                Sent::Unauthorized => return Ok(None),
                other => bail!("{}", self.failed(&other)),
            };
            let room = LIST_CAP - tools.len();
            tools.extend(
                page["tools"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(room)
                    .cloned(),
            );
            cursor = page["nextCursor"].clone();
            if !cursor.is_string() || tools.len() == LIST_CAP {
                break;
            }
        }
        Ok(Some(tools))
    }

    /// Why a request that did not answer failed, in our own words.
    fn failed(&self, sent: &Sent) -> String {
        let name = &self.name;
        match sent {
            Sent::Refused(403) => format!("{name} refused this account"),
            Sent::Refused(code) => format!("{name} answered {code}"),
            Sent::HandshakeRefused => format!("{name} refused the handshake"),
            Sent::TooLarge => format!("{name} sent an answer too large to read"),
            Sent::Unreachable => format!("{name} could not be reached"),
            Sent::SessionGone => format!("{name} ended the session"),
            _ => format!("{name} gave no usable answer"),
        }
    }

    /// One request in the session, with the kept token. A refused token is
    /// refreshed once and the request sent again: the server ran nothing.
    /// Parallel refusals wait for one refresh and use its token. An ended
    /// session (404) also ran nothing: when `reopen`, a new one is opened and
    /// the request sent once more. A write never is, in case a server that
    /// does not follow the spec ran it before its 404.
    async fn request(
        &self,
        method: &str,
        params: Value,
        limit: Duration,
        reopen: bool,
    ) -> Result<Sent> {
        let (mut reopened, mut refreshed) = (!reopen, false);
        loop {
            let Some(tokens) = self.tokens() else {
                return Ok(Sent::Unauthorized);
            };
            let sent = self
                .in_session(&tokens.access, method, &params, limit)
                .await;
            match sent {
                Sent::SessionGone if !reopened => {
                    reopened = true;
                    continue;
                }
                Sent::Unauthorized if !refreshed => {
                    refreshed = true;
                    let _one = self.refreshing.lock().await;
                    let renewed = self.tokens().is_some_and(|now| now.access != tokens.access);
                    if renewed || self.refresh(tokens).await {
                        continue;
                    }
                }
                _ => {}
            }
            return Ok(sent);
        }
    }

    /// Make the handshake first when there is no session.
    async fn in_session(&self, token: &str, method: &str, params: &Value, limit: Duration) -> Sent {
        let session = {
            let mut session = self.session.lock().await;
            if session.is_none() {
                match self.handshake(token).await {
                    Ok(id) => *session = Some(id),
                    Err(sent) => return sent,
                }
            }
            session.clone().flatten()
        };
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let body = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        let sent = self
            .post(Some(token), session.as_deref(), &body, limit)
            .await;
        if matches!(sent, Sent::SessionGone | Sent::Unauthorized) {
            *self.session.lock().await = None;
        }
        sent
    }

    /// `initialize` and `notifications/initialized`; the session id if the
    /// server gave one.
    async fn handshake(&self, token: &str) -> std::result::Result<Option<String>, Sent> {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let hello = json!({"jsonrpc":"2.0","id":id,"method":"initialize","params":{
            "protocolVersion":mcp_client::PROTOCOL,"capabilities":{},
            "clientInfo":{"name":crate::brand::NAME,"version":env!("CARGO_PKG_VERSION")}}});
        let (sent, session) = self
            .exchange(Some(token), None, &hello, self.limits.request)
            .await;
        match sent {
            Sent::Answer(Ok(_)) => {}
            Sent::Answer(Err(_)) => return Err(Sent::HandshakeRefused),
            // The call itself was not sent.
            Sent::Lost => return Err(Sent::Unreachable),
            other => return Err(other),
        }
        let done = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        match self
            .post(Some(token), session.as_deref(), &done, self.limits.request)
            .await
        {
            Sent::Accepted | Sent::Answer(_) => Ok(session),
            other => Err(other),
        }
    }

    async fn post(
        &self,
        token: Option<&str>,
        session: Option<&str>,
        body: &Value,
        limit: Duration,
    ) -> Sent {
        self.exchange(token, session, body, limit).await.0
    }

    /// One POST and its answer, with the session id the server gave.
    async fn exchange(
        &self,
        token: Option<&str>,
        session: Option<&str>,
        body: &Value,
        limit: Duration,
    ) -> (Sent, Option<String>) {
        let mut req = self
            .http
            .post(self.url.clone())
            .header(header::ACCEPT, "application/json, text/event-stream")
            .header("MCP-Protocol-Version", mcp_client::PROTOCOL)
            .json(body);
        if let Some(token) = token {
            req = req.bearer_auth(token);
        }
        if let Some(session) = session {
            req = req.header("Mcp-Session-Id", session);
        }
        // One deadline for sending and reading the answer.
        let read = self.read(req, body["id"].as_u64(), session.is_some());
        tokio::time::timeout(limit, read)
            .await
            .unwrap_or((Sent::Lost, None))
    }
    async fn read(
        &self,
        req: reqwest::RequestBuilder,
        id: Option<u64>,
        in_session: bool,
    ) -> (Sent, Option<String>) {
        let response = match req.send().await {
            Ok(r) => r,
            Err(e) if e.is_connect() || e.is_builder() => return (Sent::Unreachable, None),
            Err(_) => return (Sent::Lost, None),
        };
        let given = response
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let sent = match response.status() {
            StatusCode::UNAUTHORIZED => Sent::Unauthorized,
            StatusCode::NOT_FOUND if in_session => Sent::SessionGone,
            StatusCode::ACCEPTED => Sent::Accepted,
            s if s.is_redirection() => self.redirected(&response),
            s if s.is_client_error() => Sent::Refused(s.as_u16()),
            s if !s.is_success() => Sent::Lost,
            _ => match id {
                None => Sent::Accepted,
                Some(id) => match answer(response, id).await {
                    Read::Reply(reply) => Sent::Answer(reply),
                    Read::TooLarge => Sent::TooLarge,
                    Read::Missing => Sent::Lost,
                },
            },
        };
        (sent, given)
    }
    /// Redirects are not followed, so the server ran nothing. One off the
    /// server is a sign-in page: the sign-in is needed again.
    fn redirected(&self, response: &reqwest::Response) -> Sent {
        let to = response
            .headers()
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| self.url.join(v).ok());
        match to {
            Some(to) if origin(&to) != self.origin => Sent::Unauthorized,
            _ => Sent::Refused(response.status().as_u16()),
        }
    }

    /// Trade the refresh token for new tokens. False when there is none or
    /// it is refused.
    async fn refresh(&self, old: Tokens) -> bool {
        let Some(refresh) = old.refresh.clone() else {
            return false;
        };
        let form = [
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh.as_str()),
            ("client_id", old.client_id.as_str()),
            ("resource", old.resource.as_str()),
        ];
        let Ok((access, new_refresh)) =
            token_request(&self.http, &old.token_endpoint, &form, self.limits.request).await
        else {
            return false;
        };
        // A credential store error leaves the new tokens in memory: they
        // serve this run.
        let _ = self.vault.set(Tokens {
            access,
            refresh: new_refresh.or(Some(refresh)),
            ..old
        });
        true
    }

    /// The browser sign-in. `open` shows the authorization page; the answer
    /// comes back on a loopback port. Then the source connects.
    pub async fn sign_in(&self, open: impl FnOnce(&str) -> Result<()>) -> Result<AuthStatus> {
        let Ok(_running) = self.signing.try_lock() else {
            bail!("A sign-in to {} is already running", self.name);
        };
        let resource = self.protected_resource().await?;
        let auth = self.authorization_server(&resource.server).await?;
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .context("No free local port for the sign-in")?;
        let redirect = format!(
            "http://127.0.0.1:{}/callback",
            listener.local_addr()?.port()
        );
        let client_id = self.register(&auth.registration, &redirect).await?;
        let verifier = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let state = uuid::Uuid::new_v4().simple().to_string();
        let page = Url::parse_with_params(
            &auth.authorize,
            [
                ("response_type", "code"),
                ("client_id", &client_id),
                ("redirect_uri", &redirect),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
                ("state", &state),
                ("resource", &resource.id),
            ],
        )?;
        open(page.as_str())?;
        let code = tokio::time::timeout(self.limits.sign_in, callback(&listener, &state))
            .await
            .ok()
            .context("The sign-in was not finished in time")??;
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", redirect.as_str()),
            ("client_id", client_id.as_str()),
            ("code_verifier", verifier.as_str()),
            ("resource", resource.id.as_str()),
        ];
        let (access, refresh) =
            token_request(&self.http, &auth.token, &form, self.limits.request).await?;
        let kept = self.vault.set(Tokens {
            access,
            refresh,
            client_id,
            token_endpoint: auth.token,
            resource: resource.id,
        });
        *self.session.lock().await = None;
        let status = self.connect().await;
        kept.context(
            "Signed in until the app quits: the system keychain did not keep the sign-in",
        )?;
        Ok(status)
    }

    /// RFC 9728: the metadata address from the 401's `WWW-Authenticate`,
    /// else the well-known one. Its `resource` must hold this server.
    async fn protected_resource(&self) -> Result<Resource> {
        let probe = self
            .http
            .post(self.url.clone())
            .header(header::ACCEPT, "application/json, text/event-stream")
            .json(&json!({"jsonrpc":"2.0","id":0,"method":"ping"}))
            .timeout(self.limits.request)
            .send()
            .await
            .with_context(|| format!("{} could not be reached", self.name))?;
        let named = probe
            .headers()
            .get(header::WWW_AUTHENTICATE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| quoted(v, "resource_metadata"));
        let address = match named {
            Some(address) => Url::parse(&address)?,
            None => well_known(&self.url, "oauth-protected-resource")?,
        };
        ensure!(
            origin(&address) == self.origin,
            "The server's sign-in details are at another address"
        );
        ensure!(
            self.safe(&address),
            "The server's sign-in details must use https"
        );
        let meta = get_json(&self.http, &address, self.limits.request)
            .await
            .context("The server's sign-in details could not be read")?;
        let id = meta["resource"]
            .as_str()
            .context("The server names no resource")?;
        let holds = Url::parse(id).is_ok_and(|r| holds(&r, &self.url));
        ensure!(
            holds,
            "The server's sign-in details are for another address"
        );
        let server = meta["authorization_servers"][0]
            .as_str()
            .context("The server names no sign-in service")?;
        Ok(Resource {
            id: id.into(),
            server: server.into(),
        })
    }

    /// RFC 8414 metadata, checked: the same issuer, PKCE S256, registration.
    async fn authorization_server(&self, issuer: &str) -> Result<AuthServer> {
        let issuer_url = Url::parse(issuer)?;
        ensure!(self.safe(&issuer_url), "The sign-in service must use https");
        let mut meta = None;
        for address in server_metadata(&issuer_url)? {
            if let Ok(found) = get_json(&self.http, &address, self.limits.request).await {
                meta = Some(found);
                break;
            }
        }
        let meta = meta.context("The sign-in service's details could not be read")?;
        ensure!(
            meta["issuer"].as_str().map(|i| i.trim_end_matches('/'))
                == Some(issuer.trim_end_matches('/')),
            "The sign-in service's details name another issuer"
        );
        let s256 = meta["code_challenge_methods_supported"]
            .as_array()
            .is_some_and(|m| m.iter().any(|v| v == "S256"));
        ensure!(s256, "The sign-in service does not offer PKCE S256");
        let endpoint = |key: &str| -> Result<String> {
            let raw = meta[key]
                .as_str()
                .with_context(|| format!("The sign-in service has no {key}"))?;
            ensure!(
                Url::parse(raw).is_ok_and(|u| self.safe(&u)),
                "The sign-in service's {key} must use https"
            );
            Ok(raw.into())
        };
        Ok(AuthServer {
            authorize: endpoint("authorization_endpoint")?,
            token: endpoint("token_endpoint")?,
            registration: endpoint("registration_endpoint")?,
        })
    }

    /// RFC 7591: a public client for this one redirect.
    async fn register(&self, endpoint: &str, redirect: &str) -> Result<String> {
        let body = json!({
            "client_name": crate::brand::NAME,
            "redirect_uris": [redirect],
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": "none",
        });
        let response = self
            .http
            .post(endpoint)
            .json(&body)
            .timeout(self.limits.request)
            .send()
            .await
            .context("The sign-in service could not be reached")?;
        ensure!(
            response.status().is_success(),
            "The sign-in service refused to register this app ({})",
            response.status().as_u16()
        );
        let answer = capped_json(response).await?;
        Ok(answer["client_id"]
            .as_str()
            .context("The sign-in service gave no client id")?
            .into())
    }
}

struct Resource {
    id: String,
    server: String,
}
struct AuthServer {
    authorize: String,
    token: String,
    registration: String,
}

impl Source for HttpMcp {
    fn name(&self) -> &str {
        &self.name
    }
    fn tools(&self) -> &[SourceTool] {
        &self.tools.lock().unwrap().0
    }
    fn ask(&self, tool: &str, args: &Value) -> Ask {
        mcp_client::ask(&self.name, self.original(tool).unwrap_or(tool), args)
    }
    fn call<'a>(&'a self, tool: &'a str, args: Value) -> BoxFuture<'a, Result<Value>> {
        Box::pin(async move {
            let tool = self
                .original(tool)
                .context("Unknown local tool")?
                .to_owned();
            let read_only = {
                let (tools, originals) = *self.tools.lock().unwrap();
                tools
                    .iter()
                    .zip(originals)
                    .any(|(t, o)| *o == tool && t.read_only)
            };
            let params = json!({"name":tool,"arguments":args});
            let name = &self.name;
            let sent = self
                .request("tools/call", params, self.limits.call, read_only)
                .await?;
            Ok(match sent {
                Sent::Answer(Ok(result)) => mcp_client::content(&result),
                Sent::Answer(Err(message)) => json!({"error":true,"message":message}),
                Sent::Unauthorized => {
                    self.set_status(AuthStatus::NeedsSignIn);
                    json!({"error":true,"sign_in":true,"message":format!(
                        "Not done: the sign-in to {name} has expired. Ask the user to sign in again from the console (Connections)."
                    )})
                }
                Sent::Lost => json!({"done":"unknown","message":format!(
                    "{name} gave no answer in time. It may have done it; it was not sent again."
                )}),
                Sent::TooLarge => json!({"error":true,"done":"unknown","message":format!(
                    "{name} sent an answer too large to read, so it was refused. It may have done it; it was not sent again."
                )}),
                other => {
                    json!({"error":true,"message":format!("Not done: {}.", self.failed(&other))})
                }
            })
        })
    }
}
impl HttpMcp {
    fn original(&self, tool: &str) -> Option<&'static str> {
        let (tools, originals) = *self.tools.lock().unwrap();
        let i = tools.iter().position(|t| t.name == tool)?;
        Some(&originals[i])
    }
}

/// What reading an answer came to.
enum Read {
    Reply(std::result::Result<Value, String>),
    /// An event or the whole body was over its cap.
    TooLarge,
    /// The answer with this id did not come.
    Missing,
}

/// The JSON-RPC answer with this id, from a JSON body or an event stream.
/// A stream is read event by event as it comes; each event is capped.
async fn answer(mut response: reqwest::Response, id: u64) -> Read {
    let stream = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/event-stream"));
    let mut body: Vec<u8> = Vec::new();
    // How far `body` has been searched for an event's end.
    let mut scanned: usize = 0;
    loop {
        let chunk = match response.chunk().await {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(_) => return Read::Missing,
        };
        if !stream {
            body.extend_from_slice(&chunk);
            if body.len() > BODY_CAP {
                return Read::TooLarge;
            }
            continue;
        }
        // Lines may end in CR LF; a CR is never inside JSON text.
        body.extend(chunk.iter().filter(|b| **b != b'\r'));
        // Back one byte: an event's end may straddle two chunks.
        while let Some(end) = body[scanned.saturating_sub(1)..]
            .windows(2)
            .position(|w| w == b"\n\n")
        {
            let end = scanned.saturating_sub(1) + end;
            let event: Vec<u8> = body.drain(..end + 2).collect();
            scanned = 0;
            if let Some(reply) = event_reply(&event, id) {
                return Read::Reply(reply);
            }
        }
        scanned = body.len();
        if body.len() > EVENT_CAP {
            return Read::TooLarge;
        }
    }
    let found = if stream {
        event_reply(&body, id)
    } else {
        match serde_json::from_slice::<Value>(&body) {
            Ok(Value::Array(batch)) => batch.iter().find_map(|m| reply_to(m, id)),
            Ok(one) => reply_to(&one, id),
            Err(_) => None,
        }
    };
    found.map_or(Read::Missing, Read::Reply)
}
/// The answer with this id, if this event carries it.
fn event_reply(event: &[u8], id: u64) -> Option<std::result::Result<Value, String>> {
    let text = String::from_utf8_lossy(event);
    let data: Vec<&str> = text
        .lines()
        .filter_map(|l| l.strip_prefix("data:"))
        .map(|d| d.strip_prefix(' ').unwrap_or(d))
        .collect();
    reply_to(&serde_json::from_str(&data.join("\n")).ok()?, id)
}
fn reply_to(message: &Value, id: u64) -> Option<std::result::Result<Value, String>> {
    if message.get("method").is_some() || message["id"].as_u64() != Some(id) {
        return None;
    }
    Some(match message.get("error") {
        Some(e) => Err(e["message"].as_str().unwrap_or("error").to_owned()),
        None => Ok(message["result"].clone()),
    })
}

/// Wait on the loopback port for the browser's return with this state;
/// the code it carries. Other requests get a 404 and are ignored.
async fn callback(listener: &TcpListener, state: &str) -> Result<String> {
    loop {
        let (mut stream, _) = listener.accept().await?;
        let mut head = Vec::new();
        let mut buf = [0u8; 1024];
        // A browser may open a connection it never uses: give each one a
        // few seconds to send its request line.
        let read = async {
            while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < 8192 {
                let n = stream.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                head.extend_from_slice(&buf[..n]);
            }
        };
        if tokio::time::timeout(Duration::from_secs(3), read)
            .await
            .is_err()
        {
            continue;
        }
        let head = String::from_utf8_lossy(&head);
        let target = head
            .lines()
            .next()
            .and_then(|l| l.strip_prefix("GET "))
            .and_then(|l| l.split(' ').next())
            .unwrap_or_default();
        let url = Url::parse(&format!("http://127.0.0.1{target}"));
        let Ok(url) = url
            .as_ref()
            .map_err(drop)
            .and_then(|u| (u.path() == "/callback").then_some(u).ok_or(()))
        else {
            let _ = reply(&mut stream, "404 Not Found", "Not found.").await;
            continue;
        };
        let get = |key: &str| {
            url.query_pairs()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.into_owned())
        };
        if get("state").as_deref() != Some(state) {
            let _ = reply(
                &mut stream,
                "400 Bad Request",
                "This sign-in link is not the one the app started.",
            )
            .await;
            continue;
        }
        if let Some(code) = get("code") {
            let done = format!(
                "Signed in. You can close this tab and go back to {}.",
                crate::brand::NAME
            );
            let _ = reply(&mut stream, "200 OK", &done).await;
            return Ok(code);
        }
        let _ = reply(
            &mut stream,
            "200 OK",
            "The sign-in was not finished. You can close this tab.",
        )
        .await;
        bail!("The sign-in was refused or cancelled");
    }
}
async fn reply(
    stream: &mut tokio::net::TcpStream,
    status: &str,
    text: &str,
) -> std::io::Result<()> {
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>{}</title><p>{text}</p>",
        crate::brand::NAME
    );
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body.as_bytes()).await?;
    stream.shutdown().await
}

/// A token endpoint's answer: access token and maybe a refresh token.
async fn token_request(
    http: &Client,
    endpoint: &str,
    form: &[(&str, &str)],
    limit: Duration,
) -> Result<(String, Option<String>)> {
    let response = http
        .post(endpoint)
        .form(form)
        .timeout(limit)
        .send()
        .await
        .context("The sign-in service could not be reached")?;
    // The answer may hold tokens: never put it in an error.
    ensure!(
        response.status().is_success(),
        "The sign-in service refused the sign-in ({})",
        response.status().as_u16()
    );
    let answer = capped_json(response).await?;
    let access = answer["access_token"]
        .as_str()
        .filter(|t| !t.is_empty())
        .context("The sign-in service gave no token")?;
    Ok((
        access.into(),
        answer["refresh_token"].as_str().map(str::to_owned),
    ))
}
async fn get_json(http: &Client, url: &Url, limit: Duration) -> Result<Value> {
    let response = http
        .get(url.clone())
        .header(header::ACCEPT, "application/json")
        .timeout(limit)
        .send()
        .await?;
    ensure!(
        response.status().is_success(),
        "answered {}",
        response.status()
    );
    capped_json(response).await
}
async fn capped_json(mut response: reqwest::Response) -> Result<Value> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        body.extend_from_slice(&chunk);
        ensure!(body.len() <= META_CAP, "The answer is too large");
    }
    serde_json::from_slice(&body).context("The answer is not JSON")
}

/// `https://host/.well-known/<kind><path>`, the path dropped when it is `/`.
fn well_known(base: &Url, kind: &str) -> Result<Url> {
    let path = base.path().trim_end_matches('/');
    let mut url = base.clone();
    url.set_path(&format!("/.well-known/{kind}{path}"));
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}
/// A quoted parameter of a `WWW-Authenticate` header.
fn quoted(header: &str, key: &str) -> Option<String> {
    let start = header.find(&format!("{key}=\""))? + key.len() + 2;
    let len = header[start..].find('"')?;
    Some(header[start..start + len].into())
}
/// Where an issuer's metadata may be: RFC 8414, then OpenID Connect with
/// the path inserted, then appended to the issuer's path.
fn server_metadata(issuer: &Url) -> Result<Vec<Url>> {
    let mut appended = issuer.clone();
    let path = issuer.path().trim_end_matches('/');
    appended.set_path(&format!("{path}/.well-known/openid-configuration"));
    let mut all = vec![
        well_known(issuer, "oauth-authorization-server")?,
        well_known(issuer, "openid-configuration")?,
        appended,
    ];
    all.dedup();
    Ok(all)
}
/// Whether a protected resource id covers this server: the same origin and
/// a path that is the server's or a parent of it, segment by segment.
fn holds(resource: &Url, server: &Url) -> bool {
    let parent = resource.path().trim_end_matches('/');
    let path = server.path();
    resource.origin() == server.origin()
        && (path == parent || path.starts_with(&format!("{parent}/")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_addresses_follow_the_rfcs() {
        let root = Url::parse("https://mcp.example.org/").unwrap();
        let mcp = Url::parse("https://mcp.example.org/mcp?x=1").unwrap();
        assert_eq!(
            well_known(&root, "oauth-authorization-server")
                .unwrap()
                .as_str(),
            "https://mcp.example.org/.well-known/oauth-authorization-server"
        );
        assert_eq!(
            well_known(&mcp, "oauth-protected-resource")
                .unwrap()
                .as_str(),
            "https://mcp.example.org/.well-known/oauth-protected-resource/mcp"
        );
        assert_eq!(
            quoted(
                r#"Bearer realm="x", resource_metadata="https://a.b/.well-known/oauth-protected-resource""#,
                "resource_metadata"
            )
            .as_deref(),
            Some("https://a.b/.well-known/oauth-protected-resource")
        );
        let issuer = Url::parse("https://id.example.org/tenant").unwrap();
        let found: Vec<String> = server_metadata(&issuer)
            .unwrap()
            .iter()
            .map(Url::to_string)
            .collect();
        assert_eq!(
            found,
            [
                "https://id.example.org/.well-known/oauth-authorization-server/tenant",
                "https://id.example.org/.well-known/openid-configuration/tenant",
                "https://id.example.org/tenant/.well-known/openid-configuration",
            ]
        );
    }

    #[tokio::test]
    async fn an_event_split_across_chunks_is_read() {
        let first = format!(
            "data: {}\n",
            json!({"jsonrpc":"2.0","method":"notifications/message"})
        );
        let second = format!("\ndata: {}\r\n", json!({"jsonrpc":"2.0","id":7,"result":1}));
        let chunks: Vec<Result<String, std::io::Error>> =
            vec![Ok(first), Ok(second), Ok("\r\n".into())];
        let response = axum::http::Response::builder()
            .header("content-type", "text/event-stream")
            .body(reqwest::Body::wrap_stream(futures_util::stream::iter(
                chunks,
            )))
            .unwrap();
        match answer(response.into(), 7).await {
            Read::Reply(Ok(v)) => assert_eq!(v, 1),
            _ => panic!("no answer"),
        }
    }

    #[test]
    fn a_resource_holds_its_path_segment_by_segment() {
        let url = |s: &str| Url::parse(s).unwrap();
        let server = url("https://mcp.example.org/mcp");
        assert!(holds(&url("https://mcp.example.org/"), &server));
        assert!(holds(&url("https://mcp.example.org/mcp"), &server));
        assert!(holds(&url("https://mcp.example.org/mcp/"), &server));
        assert!(!holds(&url("https://mcp.example.org/mc"), &server));
        assert!(!holds(&url("https://mcp.example.org/mcp/x"), &server));
        assert!(!holds(&url("https://other.example.org/"), &server));
    }

    #[test]
    fn sign_in_addresses_need_https_outside_tests() {
        let source = |loopback: bool| {
            let s = HttpMcp::new(
                "panel",
                Url::parse("https://mcp.example.org/mcp").unwrap(),
                Vault::memory(),
                Client::new(),
                Limits::default(),
            );
            if loopback {
                s.allow_loopback_http()
            } else {
                s
            }
        };
        let local = Url::parse("http://127.0.0.1:9/token").unwrap();
        assert!(!source(false).safe(&local));
        assert_eq!(source(true).safe(&local), cfg!(debug_assertions));
        assert!(!source(true).safe(&Url::parse("http://evil.example/token").unwrap()));
        assert!(source(false).safe(&Url::parse("https://id.example.org/token").unwrap()));
    }
}
