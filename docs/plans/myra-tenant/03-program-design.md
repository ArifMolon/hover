# Program Design: Sohi Myra Dental release (Myra Agent)

Spec: `.scratch/myra-tenant/spec.md`. Short-lived; the spec wins on conflict.

## Files
- `packs/myra/pack.json`, `packs/myra/icon.png`: the Myra pack (name, identifier, icon, `tenant`, `admin`). The icon comes from myra-panel `design-system/project/assets/Logos/myra-molar-night.svg`, rendered to 1024 px PNG.
- `packs/load.mjs`, `packs/README.md`: optional `tenant` (`^[a-z0-9-]{1,40}$`) and `admin` (https URL; http only for 127.0.0.1) fields.
- `scripts/build-macos-app.sh`: exports `HOVER_TENANT` and `HOVER_ADMIN` from the pack (next to `HOVER_BRAND`).
- `src-rust/build.rs`, `src-rust/src/brand.rs`: compile-time `TENANT: Option<&str>` and `ADMIN: Option<&str>`.
- `src-rust/src/settings.rs`: `data_dir()` returns `ReflexDesk-<tenant>` when `brand::TENANT` is set. Prefs is untouched.
- `src-rust/src/tenant.rs` (new): the tenant settings module.
- `src-rust/src/sources/mcp_http.rs` (new): the Streamable HTTP MCP source with OAuth.
- `src-rust/src/sources.rs`: builds sources from tenant settings, plus a `read_only` flag on `SourceTool`.
- `src-rust/src/engine.rs` (small): offers read-only source tools to the typed planner, consults the list grant at review, and applies the patient-text gate. Coordinate with `hover · sohi-orchestration`.
- `src-rust/src/grant.rs` (new): the mode-C list grant and the daily counter.
- `public/console.js` (small): tenant status row (admin reached, settings age, panel sign-in).
- `tools/admin-fixture/` (test only): a local fixture admin serving settings JSON.

## Types & signatures
```rust
// tenant.rs
pub struct TenantSettings { pub schema_version: u32, pub tenant: String, pub issued_at: String,
  pub sources: Vec<SourceSpec>, pub model: Option<ModelSpec>, pub permissions: Permissions, pub notes: String }
pub struct Permissions { pub patient_text: bool, pub whatsapp: WhatsApp }
pub struct WhatsApp { pub draft: bool, pub send_each: bool, pub send_list: bool, pub daily_cap: u32 }
pub enum Origin { Admin { at: SystemTime }, Cache { at: SystemTime, why: String }, Defaults { why: String } }
pub struct Tenant { /* id, admin url, cache path, token getter */ }
impl Tenant {
  pub fn from_build() -> Option<Tenant>;
  pub async fn refresh(&self, http: &reqwest::Client) -> (Arc<TenantSettings>, Origin);
  pub fn current(&self) -> (Arc<TenantSettings>, Origin);
}
pub fn parse(json: &str, tenant: &str) -> Result<TenantSettings>; // validation lives here
// sources/mcp_http.rs
pub struct HttpMcp { name: String, url: Url, auth: OAuthState }
impl Source for HttpMcp { /* tools(), call(), ask(), id_keys() as in mcp_client */ }
pub enum AuthStatus { SignedIn, NeedsSignIn, Refused(String) }
// grant.rs
pub struct ListGrant { items: Vec<Item>, run: u64 }   pub struct Item { chat: String, text: String }
pub fn approve_list(items: Vec<Item>, cap: u32, sent_today: u32) -> Result<ListGrant>;
pub fn covers(&self, chat_on_screen: &str, text: &str) -> Option<usize>;
```

## Call stack
- Start: shell setup → `Tenant::from_build()` → `current()` (cache or defaults) → spawn `refresh()` → on change, rebuild `Sources` from `settings.sources` and set the planner notes and permissions.
- Lead question (typed): engine lane router → planner sees `panel_leads` (read-only source tool) → `Sources::call` → `HttpMcp::call` → POST /mcp with bearer → guard/redact/cap → planner answer with the panel link.
- Kommo field fill: planner → `run_desktop_task` → desktop loop → guard `Confirm` on Type → review card → user allows → dispatch.
- Mode C: planner builds items → `approve_list` card (one) → desktop loop per item → at review, `ListGrant::covers(chat, text)` → pass without a card, or skip → counter++ → randomised gap.

## Test plan
- `packs` node test `tenant pack loads tenant and admin; bad tenant refused; plain pack unchanged`.
- `settings::tests::tenant_pack_gets_own_data_dir`, `default_pack_data_dir_unchanged`.
- `tests/tenant.rs`: `admin_document_used_and_cached`, `admin_down_uses_cache`, `no_cache_gives_safe_defaults`, `bad_document_keeps_last_good`, `wrong_token_refused`, `unknown_permission_refused`, `token_never_in_cache_or_log`.
- `tests/mcp_http.rs` (fake server): `lists_prefixed_tools`, `read_only_call_needs_no_card`, `write_tool_asks`, `unauthorized_reports_sign_in`, `lost_call_not_resent`, `output_guarded_and_capped`.
- `grant::tests`: `one_approval_covers_matching_items`, `mismatched_chat_skipped`, `edited_text_not_covered`, `cap_stops_and_survives_restart`, `stop_cancels_rest`.
- Engine: `typed_planner_sees_read_only_source_tools`, `patient_text_off_withholds_and_refuses`.

## Least confident
1. Cloudflare Access Managed OAuth with a loopback redirect for a desktop client (DCR + PKCE): untested; a1 decides whether it is even allowed.
2. Matching "the open WhatsApp chat is this patient" from Accessibility text (chat header label) is reliable enough for mode C.
3. Offering source tools to the typed planner without disturbing the memory-router work in engine.rs.
4. Withholding patient text by pane (WhatsApp Web / Kommo chat) when the screen is one Accessibility tree.
5. `ReflexDesk-<tenant>` data folder: macOS permissions, Keychain service names and the bridge port may also need tenant separation (two apps at once).
