# Code signing policy

Free code signing for Windows releases is provided by [SignPath.io](https://about.signpath.io), with a certificate issued by the [SignPath Foundation](https://signpath.org).

> **Status:** the application to the SignPath Foundation OSS program has not been approved yet. Until it is, releases are **unsigned**, and Windows SmartScreen may warn on first run. This policy describes how signing works once it is enabled.

## What is signed

Only the Windows installer `LumenFaces-setup.exe`, built from the source of this repository by the GitHub Actions workflow `.github/workflows/release.yml`. Nothing is built or signed by hand.

The portable zip and the files inside it are not signed by this process; their SHA-256 checksums are published next to every release.

## How a release is signed

1. A maintainer pushes a version tag (`vX.Y.Z`) to the `main` history. See [RELEASING.md](RELEASING.md).
2. GitHub Actions checks out that tag, runs all tests and the license check, and builds the installer from source.
3. The workflow submits the unsigned installer to SignPath. The signing request records the repository, commit and workflow run it came from.
4. SignPath signs it only if the request matches the project's signing policy. The signed installer is attached to the GitHub Release.

Only artifacts built by this workflow from this repository can be signed. A file built on someone's computer is rejected.

## Who can approve and sign

| Role | Who |
|---|---|
| Committers and reviewers | Maintainers of this repository |
| Approvers (release signing) | Repository owners, listed in the SignPath project |

Signing approval is limited to the repository owners. Every maintainer with write access to the repository or access to the SignPath project must use **multi-factor authentication** on both GitHub and SignPath.

## What the signed software does

Lumen Faces is offline software. By default it makes no network connections. The one exception is an optional check for new versions, which only runs if the user agrees (it asks on first launch and can be turned off in Settings): it reads the latest version number and release notes from GitHub and sends no photos, faces or other personal data. See the [privacy notes in the README](../README.md#privacy). Its third-party components are listed in [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md), and only open-source licenses are accepted for dependencies (enforced in CI by `cargo deny`). The one exception is Microsoft's redistributable `DirectML.dll`, an operating-system-level component used for GPU acceleration.

## Privacy policy

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

## Reporting a problem

If you believe a signed file is malicious or was produced outside this process, open an issue in this repository or contact the maintainers privately through the repository's security advisory page.
