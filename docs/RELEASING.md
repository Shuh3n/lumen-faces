# Releasing

A release is a tag. Pushing `vX.Y.Z` makes GitHub Actions test, build, (optionally) sign and publish everything.

## Cut a release

1. Pick the version and set it in all three places (they must match; CI checks it):
   - `[workspace.package] version` in `Cargo.toml`
   - `version` in `src-tauri/tauri.conf.json`
   - `version` in `ui/package.json`

   Then run `python scripts/check_version.py` and `cargo metadata --offline > $null` (refreshes `Cargo.lock`).
2. Regenerate the notices if dependencies changed: `python scripts/generate_notices.py` (needs `cargo-about`; see below).
3. Commit, push to `main`, wait for the `CI` workflow to go green.
4. Tag and push:

   ```powershell
   git tag v0.1.0
   git push origin v0.1.0
   ```

5. The `Release` workflow (`.github/workflows/release.yml`) then:
   - checks that the tag equals the app version,
   - fetches and verifies the models,
   - runs the Rust and UI tests and `cargo deny check`,
   - regenerates `THIRD_PARTY_NOTICES.md`,
   - builds the installer (`corepack pnpm tauri build`),
   - renames it to `LumenFaces-setup.exe`, builds `LumenFaces-portable.zip` and the `.sha256` files,
   - signs the installer with SignPath when enabled,
   - creates the GitHub Release with `LumenFaces-setup.exe`, `LumenFaces-portable.zip` and the checksums.

The asset names carry no version on purpose, so `https://github.com/Shuh3n/lumen-faces/releases/latest/download/LumenFaces-setup.exe` always serves the newest installer.

## Build locally

You need Rust, Node 24 with Corepack, Python 3.12 and the models.

```powershell
python -m pip install -r scripts/requirements.txt
python scripts/fetch_models.py                   # no-op when models/ is already correct
corepack pnpm install
corepack pnpm tauri build                        # installer in target/release/bundle/nsis
./scripts/collect_release_assets.ps1             # dist/: setup exe, portable zip, checksums
```

`tauri build` needs `DirectML.dll`: `src-tauri/build.rs` stages it into `src-tauri/bundle/` from the file `ort` downloads. On a clean checkout, run `cargo build --release -p lumen-engine` first so that download has happened (CI gets it from the test step).

`scripts/package_portable.ps1` alone rebuilds just the zip from `target/release`.

## Models in CI

`scripts/fetch_models.py` downloads the upstream models from Hugging Face, checks their SHA-256 against `models/models.sha256`, builds the FP16 models with the pinned `scripts/requirements.txt` and checks those hashes too (the conversion is byte-for-byte reproducible with the pinned versions). The CI cache key is the hash of `models.sha256`, the conversion scripts and the pins.

If you change a model or a pin, update `models/models.sha256` in the same commit. If upstream Hugging Face files ever move or change, the checksum check fails the build instead of shipping something unknown. Hosting a copy of the models as a GitHub Release asset is the fallback if that happens.

## License tools

CI installs `cargo-deny` and `cargo-about` from their official release binaries (versions and SHA-256 pinned in `.github/actions/license-tools/action.yml`).

- `deny.toml` is the license policy (permissive licenses only; unknown fails). Run `cargo deny check`.
- `about.toml` and `about.hbs` drive the Rust part of `THIRD_PARTY_NOTICES.md`.

## Code signing with SignPath

Signing is off until the project is approved by the [SignPath Foundation](https://signpath.org/apply) OSS program. See [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md). To enable it:

1. Apply to the program (the repository must be public, MIT, and have a working CI build, which this workflow is).
2. In SignPath, create the project, an artifact configuration for a single `.exe` (Authenticode signing of the installer) and a release signing policy that requires the GitHub Actions trusted build system.
3. In the repository settings (Settings, Secrets and variables, Actions), add:

   | Kind | Name | Value |
   |---|---|---|
   | Secret | `SIGNPATH_API_TOKEN` | SignPath API token of the CI user |
   | Variable | `SIGNPATH_ORGANIZATION_ID` | SignPath organization id |
   | Variable | `SIGNPATH_PROJECT_SLUG` | project slug |
   | Variable | `SIGNPATH_SIGNING_POLICY_SLUG` | for example `release-signing` |
   | Variable | `SIGNPATH_ARTIFACT_CONFIGURATION_SLUG` | the artifact configuration slug |
   | Variable | `SIGNPATH_ENABLED` | `true` |

4. Push the next tag. The workflow uploads the unsigned installer, waits for SignPath, replaces `dist/LumenFaces-setup.exe` with the signed file and recomputes the checksums before publishing.

Without `SIGNPATH_ENABLED=true` the signing steps are skipped and the release is unsigned. The site's SmartScreen guide stays up until the warning stops appearing.

Only the installer is signed. The `Lumen Faces.exe` inside it and the portable zip are not; extend the SignPath artifact configuration (a zip with the exe inside) if that becomes a requirement.
