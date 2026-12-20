# 01 Tracer bullet: Myra pack builds and loads tenant settings from a fixture admin
Status: ready-for-agent
Blocked by: none
Spec stories: 1, 2, 3, 4, 5, 7, 8, 11

## What
`scripts/build-macos-app.sh --pack myra` builds Myra Agent.app (name, molar icon, `com.semroi.myra-agent`, tenant `myra-dental`, admin URL). It uses its own data folder. At start it fetches the settings document from a local fixture admin (bearer token from the credential store or `HOVER_TENANT_TOKEN` in an isolated profile), caches it, falls back to the cache, then to safe defaults. The console shows one status row: admin reached / cache / defaults, plus the settings age.

## Acceptance
- [ ] Pack loader tests: tenant pack, bad tenant, plain pack unchanged.
- [ ] Data folder tests: tenant pack gets `ReflexDesk-myra-dental`, default unchanged.
- [ ] tests/tenant.rs: used+cached, admin down → cache, no cache → defaults, bad document keeps last good, wrong token refused, token never in cache or log.
- [ ] `scripts/check.sh` exit 0; app built with `--pack myra` and opened on Arif's Mac shows Myra Agent and the status row (screenshot in the report).
- [ ] brand-packs knowledge concept updated (tenant fields, data folder rule).
