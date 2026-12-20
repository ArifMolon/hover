# Packs

A pack is the visible face of one build. `packs/<name>/pack.json`:

| Field         | Meaning                                                                                                |
| ------------- | ------------------------------------------------------------------------------------------------------ |
| `productName` | App name, `.app` name and the product name in the interface.                                           |
| `identifier`  | Bundle identifier. macOS permissions and the signing identity follow it.                               |
| `icon`        | Optional square PNG, 1024x1024, in the pack directory. Without it the committed Hover artwork is used. |

The `hover` pack is the default and leaves the build as it was.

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
The tool catalogue, some error messages and the `Downloads/Hover` export folder still say Hover. All packs share one
data folder, one Keychain service and one single-instance lock, so do not run two of them side by
side. The Windows installer and `build-dmg.sh` build Hover only.
