<p align="center">
  <img src="docs/assets/banner.svg" alt="Lumen Faces: find everyone in your event photos, privately, on your own PC. Offline by default, no AI training, open source." width="100%">
</p>

# Lumen Faces

Sort event photos by person: offline, free, and open source.

Enroll each attendee with a few reference photos. Lumen Faces finds them in every event photo, lets you quickly check the uncertain ones, and exports one folder, collage, or zip per person. Your photos never leave your computer.

> **Status:** first release candidate (0.1.0). The design and decisions are in [docs/PLAN.md](docs/PLAN.md).

> **New to Lumen Faces, or a family member or organizer?** Read the plain-language guide, with privacy, how it works and legal notices: [docs/ABOUT.md](docs/ABOUT.md) (English) · [docs/ACERCA-DE.md](docs/ACERCA-DE.md) (Español).

## Highlights

- **Offline by default.** No accounts, no cloud. The only connection Lumen Faces can make is an optional update check, and only if you say yes: it contacts GitHub just to read the latest version number and release notes, and sends no photos or personal data. You can turn it off in Settings.
- **One-click install.** A single `setup.exe` for Windows 10/11, no admin rights needed.
- **Uses your GPU when it can.** AMD, Intel, or NVIDIA through DirectML, with automatic CPU fallback.
- **Never loses progress.** Pause, close, crash, or power loss: it resumes where it left off.
- **Built for everyone.** Three steps (People → Photos → Results), no technical jargon.

## Download and install

Get the latest release from the [Releases page](https://github.com/Shuh3n/lumen-faces/releases/latest):

- **`LumenFaces-setup.exe`** (recommended): double-click, press Install, open "Lumen Faces" from the desktop shortcut. No admin rights needed; it installs for your user only. Uninstall it from Windows "Apps". Your projects and photos are never deleted.
- **`LumenFaces-portable.zip`**: unzip anywhere and run `Lumen Faces.exe` (handy for a USB stick).

Check the download against the `.sha256` file next to it (`Get-FileHash LumenFaces-setup.exe` in PowerShell).

Until the installer is signed (see [docs/CODE_SIGNING_POLICY.md](docs/CODE_SIGNING_POLICY.md)), Windows SmartScreen may say "Windows protected your PC": press **More info**, then **Run anyway**.

**Requirements:** Windows 10 or 11 (64-bit), 8 GB of RAM recommended, about 1 GB of free disk plus space for exports. Any DirectX 12 graphics card speeds things up; without one it runs on the processor. The Microsoft WebView2 runtime is needed (already part of Windows 11; the installer adds it when missing).

## Build from source

You need Windows 10/11, [Rust](https://rustup.rs) (stable), Node.js 24 with Corepack, and Python 3.12.

```powershell
python -m pip install -r scripts/requirements.txt
python scripts/fetch_models.py        # downloads and verifies the models into models/
corepack enable
corepack pnpm install
corepack pnpm tauri dev               # run the app in development
cargo test --workspace --features lumen-cli/test-engine
corepack pnpm tauri build             # the installer: target/release/bundle/nsis
```

Cutting a release (installer, portable zip, checksums, signing) is described in [docs/RELEASING.md](docs/RELEASING.md).

## Privacy

Face recognition processes biometric data. Before using Lumen Faces, make sure your consent forms cover **face recognition**, not only photography, and, for minors, that consent comes from parents or guardians. Use **Settings → Purge biometric data** once the event is over.

## License

[MIT](LICENSE). Bundled models use permissive licenses only (MIT / Apache-2.0); see the plan for details. Every third-party component and its license is listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). The one non-open-source file is Microsoft's redistributable `DirectML.dll`, used for GPU acceleration.
