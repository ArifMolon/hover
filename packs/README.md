# Packs

A pack is the visible face of one build. `packs/<name>/pack.json`:

| Field         | Meaning                                                                                                |
| ------------- | ------------------------------------------------------------------------------------------------------ |
| `productName` | App name, `.app` name and the product name in the interface.                                           |
| `identifier`  | Bundle identifier. macOS permissions and the signing identity follow it.                               |
| `icon`        | Optional square PNG, 1024x1024, in the pack directory. Without it the committed Hover artwork is used. |
| `tenant`      | Optional tenant id, `^[a-z0-9-]{1,40}$`. Makes this a tenant pack.                                     |
| `admin`       | Required with `tenant`: the admin's base URL. https, or http to `127.0.0.1` only.                      |

The `hover` pack is the default and leaves the build as it was.

## Tenant packs

`tenant` and `admin` are compiled in (`HOVER_TENANT`, `HOVER_ADMIN`, read by `src-rust/src/brand.rs`).
A tenant build keeps its data in its own folder, `ReflexDesk-<tenant>`, and at start asks
`GET <admin>/v1/tenants/<tenant>/settings` with the installation token as a bearer token. It keeps the
last good answer in `tenant-settings.json` in that folder and falls back to it, then to safe defaults
(`src-rust/src/tenant.rs`). The token is read from the login keychain, service `<tenant>`, account
`token`; in an isolated profile (`HOVER_DATA_DIR`) from `HOVER_TENANT_TOKEN`. Semroi installs it once:

    security add-generic-password -s myra-dental -a token -w '<token>'

The `myra` pack (Myra Agent, `com.semroi.myra-agent`, tenant `myra-dental`) still points at a local
fixture admin on `127.0.0.1:8787` until the real host is named.

## Build (macOS)

    python3 scripts/macos-signing.py --pack sohi init   # once per Mac, writes to the login keychain
    scripts/build-macos-app.sh --pack sohi [--universal]

The result is `release/sohi/Sohi.app`. The default pack still writes `release/Hover.app`.

`init` creates a self-signed key named `Sohi Local Development (com.semroi.sohi)` and pins its
fingerprint in `~/Library/Application Support/Sohi Signing/identity.sha1`. Hover keeps its own key
and pin. Instead of `init`, `HOVER_SIGN_IDENTITY` can name an existing identity, for either pack.
macOS asks for permissions (Accessibility, Input Monitoring, Screen Recording, Microphone) again
for each identifier.

## What a pack does not change

The executable stays `reflexdesk`. Window titles, the tray menu and the voice persona take
`productName` through `HOVER_BRAND`, which the macOS build script sets (`src-rust/src/brand.rs`).
The tool catalogue, some error messages and the `Downloads/Hover` export folder still say Hover. Plain packs share one
data folder; a tenant pack has its own. All packs share one Keychain service for model keys, so a
tenant build and a plain build on one Mac see the same saved keys. The single-instance lock follows
the identifier. The Windows installer and `build-dmg.sh` build Hover only.
