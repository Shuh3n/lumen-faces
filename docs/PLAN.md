# Lumen Faces — Architecture & Implementation Plan

Lumen Faces is an offline Windows desktop app that sorts event photos by person. Organizers enroll each attendee with a few reference photos. The app scans the event photos, recognizes faces, and sends uncertain matches to a quick human review. It then exports one folder, collage, or zip per person. Every step is resumable: a crash, pause, sleep, or power loss never forces you to start over.

> **Key insight for the camp:** the app does NOT need to be finished before the event. Recognition runs after the event. During the camp you only need to capture enrollment photos with a fixed naming convention (see [Enrollment capture protocol](#enrollment-capture-protocol)).

---

## Quick path

1. **M0 spike:** prove ONNX Runtime + DirectML runs the open-licensed face models (YuNet + AuraFace / SFace) on the RX 6500 XT, and pick the recognizer by measured accuracy. Go/no-go for the stack.
2. **M1 core CLI:** enrollment, scan, resumable processing queue, matching, SQLite. No UI yet. Chaos test passing.
3. **M2–M4 app:** Tauri shell, then review, then export.
4. **M5–M6:** hardening and a one-click `LumenFaces-setup.exe`, tested on 2–3 other PCs.
5. **M7:** Astro download page with one big "Download for Windows" button (can run in parallel).

---

## 1. Scope

| In scope (v1) | Out of scope (v1) |
|---|---|
| Windows 10/11 x64 | macOS / Linux builds (architecture stays portable) |
| Enroll people from reference photos | Training or fine-tuning models |
| Scan folders of JPEG/PNG photos | HEIC, RAW, video (flagged as unsupported) |
| Auto-match + human review queue | Cloud sync, accounts, multi-user editing |
| Export per person: folder, collage, zip | Sending via WhatsApp / email (manual for now) |
| Offline by default, models bundled; optional consent-based update check (notice only) | Auto-updater (downloading or installing by itself) |
| One-click setup `.exe` + download website (Astro) | Microsoft Store / winget listing |
| UI in Spanish and English | Other languages (i18n-ready, added later) |

**Target volume (assumed, confirm):** ~100–300 people, ~2,000–10,000 photos per event.

---

## 2. Stack

| Layer | Choice | Why |
|---|---|---|
| Desktop shell | **Tauri 2** | Small installer, native WebView2, Rust backend |
| Core | **Rust (stable)** | Single binary, fast, no Python runtime, no antivirus false positives |
| Inference | **`ort` 2.x** (ONNX Runtime) + **DirectML** EP | Works on any DX12 GPU (AMD, Intel, NVIDIA); CPU fallback |
| Face detection | **YuNet** (OpenCV Zoo, MIT) | Tiny (<1 MB), fast, gives the 5 landmarks needed for alignment |
| Face embedding | **AuraFace-v1** (fal, Apache-2.0, ResNet100, 512-d) · fallback **SFace** (OpenCV Zoo, Apache-2.0, ~37 MB) | Open licenses allow public redistribution; final pick measured in M0 |
| Storage | **SQLite** via `rusqlite` (bundled), WAL mode | Crash-safe, single file, portable |
| Parallelism | `rayon` + bounded `crossbeam` channels | CPU decode pool with backpressure |
| Image decode | `turbojpeg` (DCT downscaling) + `image` | Decode large JPEGs at reduced size: the real bottleneck |
| Hashing | `blake3` | Fast content identity |
| Logging | `tracing` + `tracing-appender` | Rotating log files for support |
| Frontend | React + TypeScript + Vite | Team already knows TS |
| UI state | TanStack Query (backend data) + Zustand (UI-only state) | Backend owns truth; UI is a view |
| UI kit | Tailwind + shadcn/ui | Fast, accessible components |
| i18n | `react-i18next` | Spanish + English from day one |
| Installer | Tauri NSIS bundler | One setup `.exe`, per-user, no admin |
| Download site | **Astro** (static) | Zero-JS-by-default, fast, free hosting |
| Workspace tooling | Cargo workspace + pnpm workspace (`ui/`, `site/`) | One repo, shared lint/format config |
| CI / releases | GitHub Actions + `tauri-action` + GitHub Releases | Tag → tested installer published |

> **Verify at M0:** the exact `ort` 2.x version and its DirectML feature flag. `ort` is still in release-candidate, and the docs disagree on the bundled ONNX Runtime version.
>
> **DirectML status:** Microsoft keeps DirectML in sustained engineering; new work goes to Windows ML. The `FaceEngine` port (below) isolates this, so swapping to a Windows ML EP later is an adapter change, not a rewrite.
>
> **Model licenses (hard rule):** the project is public, open source, and signed through a free OSS program that forbids non-open-source components. Every bundled model must therefore carry a permissive license (MIT / Apache-2.0 / BSD).
>
> - **InsightFace models (`buffalo_l`, SCRFD, ArcFace R50) are excluded:** their weights are non-commercial research only, and that also covers the SCRFD detector some AuraFace packs bundle.
> - InsightFace may be used **locally in M0 as an accuracy reference only**: never committed, never shipped.
> - `THIRD_PARTY_NOTICES.md` lists every model and library with its license.

---

## 3. Architecture

Hexagonal architecture, screaming structure: modules are named after what the app does, not after technical layers.

```
                ┌──────────────────────────── React UI ───────────────────────────┐
                │ Projects · People · Library · Review · Gallery · Export · Settings│
                └───────────────▲──────────────────────────────┬──────────────────┘
                     events (progress, status)        commands (invoke)
                ┌───────────────┴──────────────────────────────▼──────────────────┐
                │ src-tauri  (driving adapter: commands, events, supervisor)       │
                └───────────────────────────────┬─────────────────────────────────┘
                ┌───────────────────────────────▼─────────────────────────────────┐
                │ lumen-core  (domain + use cases, pure, no I/O)                   │
                │  enrollment · scanning · processing · matching · review · export │
                │  ports: FaceEngine · PhotoSource · ProjectStore · Exporter · Clock│
                └──────┬──────────────────┬──────────────────┬────────────────────┘
          ┌────────────▼───┐   ┌──────────▼───────┐   ┌──────▼──────────┐
          │ lumen-engine   │   │ lumen-store      │   │ lumen-export    │
          │ ort, EP select,│   │ SQLite, schema   │   │ folders, collage│
          │ detect, align, │   │ migrations,      │   │ zip, atomic     │
          │ embed          │   │ backups          │   │ writes          │
          └────────────────┘   └──────────────────┘   └─────────────────┘
```

### Repository layout

```
lumen-faces/
  crates/
    lumen-core/      # domain + use cases; 100% unit-testable
    lumen-engine/    # FaceEngine adapter (ort)
    lumen-store/     # ProjectStore adapter (SQLite)
    lumen-export/    # Exporter adapter
    lumen-cli/       # dev/debug CLI over lumen-core (M1, also used by chaos tests)
  src-tauri/         # Tauri app (driving adapter)
  ui/                # React + TS (the app UI)
  site/              # Astro download website
  models/            # ONNX models: NOT in git; fetched by scripts/fetch-models with SHA-256 check
  scripts/           # fetch-models, FP16 conversion, release helpers
  .github/workflows/ # CI: test on every push; build + release on tag
  docs/
```

### Project folder (what the user opens)

A project is a portable folder. Copy it to another PC and continue.

```
Campamento2026.lumen/
  project.db            # + project.db-wal / -shm
  backups/              # rotating DB snapshots (last 3)
  cache/faces/          # face crops for review (regenerable)
  exports/
  logs/
  lock                  # single-writer lock (PID + timestamp)
```

The project never copies the original photos. It references them by **library root + relative path + content hash**. If a drive letter changes, the user remaps the root.

---

## 4. Data model (SQLite)

| Table | Key columns | Notes |
|---|---|---|
| `meta` | schema_version, model_id, thresholds, created_at | One row |
| `library_roots` | id, path, label | Remappable |
| `people` | id, name, group_label | `group_label` = cabin/team, optional |
| `enrollment_samples` | id, person_id, photo_ref, embedding BLOB, quality | Every sample kept, not just an average |
| `photos` | id, **content_key UNIQUE**, root_id, rel_path, width, height, **status**, attempts, last_error, updated_at | Also acts as the processing queue |
| `faces` | id, photo_id, bbox, landmarks, det_score, quality, embedding BLOB, model_id | Embeddings cached once, reused forever |
| `assignments` | face_id PK, person_id NULL, score, **source** (auto/manual/rejected), decided_at | Current decision per face |
| `assignment_history` | id, face_id, old, new, at | Enables undo |
| `export_jobs` | id, person_id, kind, status, output_path, attempts | Resumable exports |

**`photos.status`** state machine:

```
pending ──► processing ──► done
   ▲            │  └──────► failed (attempts ≥ 3, reason stored)
   └────────────┘ (on startup: processing → pending)
missing ◄──► pending        (file disappears / reappears)
unsupported                  (HEIC, RAW, …)
```

**`content_key`** = `blake3(file_size ‖ first 1 MiB ‖ last 1 MiB)`. It is fast even on USB drives, survives renames and moves, and makes collisions negligible for this domain.

---

## 5. Processing pipeline

```
 scan ─► [decode pool: rayon, N threads] ─► bounded ch ─► [inference worker] ─► bounded ch ─► [DB writer]
          EXIF orientation fix               (backpressure)   detect → align → embed           batched commits
          DCT downscale to ~1600 px                           (single session)                 (every 25 photos / 500 ms)
```

| Step | Detail |
|---|---|
| Scan | Walk folders, compute `content_key`, `INSERT OR IGNORE` into `photos` as `pending`. Re-running a scan is a no-op for known photos. |
| Decode | Apply **EXIF orientation** (phone photos are often rotated). Downscale during JPEG decode. |
| Detect | YuNet on the image resized to ~640 px long side (a second pass at higher resolution is post-v1). Faces below ~40 px are flagged `low_quality` and always go to review. |
| Align | 5-point similarity transform to the standard 112×112 ArcFace-style template (used by both AuraFace and SFace). |
| Embed | Batch faces (batch size tuned per device), then L2-normalize. |
| Write | One writer thread; each photo's faces and status change are committed in the same transaction. |

> DirectML allows only one concurrent `Run` per session, so there is one inference worker. Decoding is parallel, and it is usually the actual bottleneck.

### Matching (separate from embedding)

- Score each face against **every enrollment sample** of each person and keep the max per person. Max handles pose variation better than a single averaged template.
- Decision rules:
  - `score ≥ T_high` **and** `top1 − top2 ≥ margin` → **auto-assign**.
  - `T_low ≤ score < T_high`, or the margin is too small → **review queue**.
  - `score < T_low` → **unknown**.
- Thresholds are calibrated per project on the calibration screen using real photos. They are never hardcoded.
- **Re-matching is cheap:** adding a person or moving a threshold re-runs matching over cached embeddings in seconds. It never reprocesses photos.
- **Gallery expansion:** confirmed manual matches can be added as extra samples (capped, diversity-filtered). Recall improves over time.

---

## 6. Robustness spec

Golden rule: **the database is the source of truth, never memory.** The UI is a stateless view: reload it at any time and it re-subscribes to progress.

| Failure | Mechanism | Max loss |
|---|---|---|
| Crash / power loss | WAL + `synchronous=NORMAL`. Status changes are transactional. On open, `processing → pending`. | In-flight batch (≤25 photos), recomputed automatically |
| Poison photo (crashes every time) | `attempts` counter; at 3 → `failed` with reason. | That photo only |
| Pause / resume / stop | State machine `Running ⇄ Paused → Stopping`, checked between photos. The in-flight photo finishes. | Nothing |
| PC sleep / suspend | Keep-awake request while running. After wake, if the GPU device was removed, rebuild the session; if that fails, fall back to CPU. | Nothing |
| GPU error / out of VRAM | Retry once on the same EP, then switch to CPU for the rest of the run and notify the UI. | Nothing |
| Hang | Watchdog per photo (60 s): mark the photo failed and restart the worker. A truly stuck native call can't be killed in-process; that is a known limit, and v2 can move inference to a child process. | That photo |
| Drive unplugged / file moved | Status `missing`; retried on rescan or root remap. | Nothing |
| Corrupt / unsupported file | `failed` / `unsupported` with a clear reason; the batch continues. | That photo |
| Disk full | Free-space check before export; atomic writes (temp file + rename); the export job stays resumable. | Nothing |
| Two app instances | Single-instance plugin + project `lock` file (stale lock detected by PID). | Prevented |
| DB corruption | `PRAGMA quick_check` on open; rotating backups via the SQLite backup API (on close and every 10 min). | ≤10 min of review decisions |
| Schema upgrade | Versioned, transactional migrations; automatic backup before migrating. | Nothing |
| Model change | `model_id` stored per face; a mismatch triggers re-embedding. | Nothing (recomputed) |
| Wrong manual decision | `assignment_history` + undo (Ctrl+Z in review). | Nothing |
| No internet | Irrelevant: the app works offline, the only network request is the optional update check (fails silently), and a strict CSP blocks remote origins. | N/A |

---

## 7. Hardware adaptation

| Step | Behavior |
|---|---|
| Probe | On first launch, list available EPs: DirectML (any DX12 GPU) and CPU. |
| Benchmark | Run ~5 warm inferences per EP, pick the fastest, and cache the result keyed by GPU name + driver version. |
| Tune | Decode threads = cores − 1 (min 1). Recognizer batch size from VRAM (4 GB → 16). CPU EP intra-op threads = physical cores. |
| Override | Settings: Engine = Auto / GPU / CPU. **Low-power mode** halves the threads so the laptop stays usable. |
| CUDA | **Not bundled.** CUDA DLLs add over 1 GB, and DirectML already covers NVIDIA cards. Revisit only if benchmarks justify it. |

---

## 8. UI

### Simplicity principles (non-negotiable)

Target user: someone who barely uses a computer. Every screen must pass the **"grandma test"**: she finishes the task without asking anyone.

| Principle | Rule |
|---|---|
| 3-step flow | Home shows only **1. People → 2. Photos → 3. Results**, with a check mark on each completed step. Everything else lives inside these steps |
| One primary action per screen | One big colored button. Secondary actions are smaller and neutral |
| Zero jargon | Never show "embedding", "threshold", "EP", "DirectML", "cosine". Say "Sensitivity", "Using your graphics card", "Photos to check" |
| Smart defaults | Engine, threads, thresholds, and batch sizes are automatic. Calibration and engine options hide under **Advanced options** |
| Auto-save | No "Save" button anywhere. Every action persists immediately |
| Drag and drop | Drop a folder on the window to add photos or people |
| Human errors | Each error says what happened and what to do, in one sentence, with a button that does it ("The USB drive is not connected. Plug it in and press Retry") |
| Honest progress | "About 4 minutes left · 1,230 of 3,000 photos", never a bare spinner. The progress screen states that closing the app is safe |
| Forgiving | Undo for every review decision; nothing destructive without confirmation; originals are never modified |
| Accessible | Text ≥16 px, high contrast, full keyboard support, click targets ≥44 px |
| Language | Spanish and English via `react-i18next`; follows the Windows language; switchable in Settings. All copy lives in translation files from day one |
| First run | Optional sample project with **synthetic (AI-generated) faces** to try the whole flow in 2 minutes. No real people in demo data |
| Silent setup | The first-launch GPU benchmark runs in the background (<10 s) and never blocks the user |

### Screens

Screens map to the 3-step flow: People = step 1; Library = step 2; Review, Gallery, and Export = step 3. Calibration and engine options live under Advanced options.

| # | Screen | Key elements |
|---|---|---|
| 1 | **Projects** | Create / open, recent list, consent checklist on create |
| 2 | **People** | Add person (name, group), drop 3–5 photos, instant quality feedback (face found? exactly one? sharp?), bulk import from the enrollment folder convention |
| 3 | **Library** | Add folders, scan, counts by status, Start / Pause / Resume, ETA, engine in use, error list with retry |
| 4 | **Review** | Face crop + photo context + top-3 candidates. Keyboard: `1/2/3` pick, `N` nobody, `S` skip, `Ctrl+Z` undo |
| 5 | **Gallery** | Per-person grid; remove wrong photos (writes a `rejected` assignment) |
| 6 | **Calibration** | Threshold sliders with live counts of auto / review / unknown |
| 7 | **Export** | Pick people, choose folder / collage layout / zip, resumable progress |
| 8 | **Settings** | Engine, low-power mode, **Purge biometric data**, diagnostics (copy logs) |

---

## 9. Privacy

- All data stays in the project folder. The app is offline by default: its only network request is an optional update check, made only after the user agrees (asked once on first launch, switchable in Settings). It reads the latest release version and notes from GitHub in Rust (the webview and its CSP stay closed to the network) and sends no photos or personal data. The update button opens the fixed download page in the browser.
- **Purge biometric data** deletes embeddings, enrollment samples, and face crops, and keeps the exports. Run it after the event.
- On project creation, a checklist reminds organizers that consent must cover **face recognition**, not only photography, and, for minors, must come from parents or guardians.
- Never ship test fixtures with real attendees' faces. Use team members who consent.

---

## 10. Enrollment capture protocol

This can happen at the camp **before the app exists**:

```
enrollment/
  001_Ana_Perez/        # <id>_<Name_Surname>
    01.jpg  02.jpg  03.jpg  04.jpg
  002_Juan_Gomez/
    ...
```

- 3–5 photos per person: frontal, slight left/right turn (~30°), one with a smile. Avoid pure profiles.
- Use the camp's light, and the cap or glasses if the person usually wears them.
- One face per photo, at least ~300 px tall.
- The People screen bulk-imports this structure.

---

## 11. Testing strategy (strict TDD)

| Level | What | Tool |
|---|---|---|
| Unit | Matching rules, status state machine, recovery, content key, tuning | `cargo test` in `lumen-core` (pure, no I/O) |
| Adapter | Detector decode + NMS on recorded model outputs; alignment math; SQLite migrations | `cargo test` per crate |
| Golden | Fixture images of consenting team members → same person ≥ T, different < T | `cargo test --features golden` |
| **Chaos** | A script kills the CLI at random points N times during a run, then asserts the final DB equals an uninterrupted run | `lumen-cli` + test harness |
| UI | Components with mocked Tauri commands | Vitest + Testing Library |
| Perf | Fixed 500-photo set; photos/sec per EP tracked per release | `criterion` / CLI bench |

---

## 12. Milestones

| Milestone | Deliverable | Done when |
|---|---|---|
| **M0 Spike** | CLI loads YuNet + AuraFace and YuNet + SFace via `ort` + DirectML on the RX 6500 XT. Accuracy measured on a consented test set of team members (InsightFace as a local-only reference). AuraFace converted to FP16 and compared | Speed GPU vs CPU measured; recognizer chosen by accuracy vs installer size; FP16 vs FP32 cos-sim ≥ 0.99 (else FP32); go/no-go recorded |
| **M1 Core CLI** | `lumen-core`, `lumen-engine`, `lumen-store`, `lumen-cli`: enroll, scan, process, match | Chaos test green; resume works after kill -9 |
| **M2 App shell** | Tauri + React: Projects, People, Library with live progress and pause/resume | Process a folder from the UI end-to-end |
| **M3 Review** | Review queue, calibration, gallery, undo | Ambiguous faces resolvable by keyboard only |
| **M4 Export** | Folders (hardlinks), collages, zips; resumable | Export survives a mid-run kill |
| **M5 Hardening** | Device-lost recovery, single instance, backups, missing drives, purge, diagnostics | Every row of the robustness table has a test |
| **M6 Packaging** | `LumenFaces-setup.exe` (per-user, no admin, ES/EN installer, desktop shortcut), WebView2 bootstrapper, models bundled; CI release on tag; SignPath application submitted | Installs and runs on: Intel iGPU laptop, NVIDIA PC, CPU-only PC. A non-technical tester installs it unaided |
| **M7 Download site** | Astro one-pager in `site/` linking to the latest release; SmartScreen guide; checksum | A non-technical tester goes from the URL to the open app unaided |
| **Post-v1** | Unknown-face clustering, HEIC, tiled detection for tiny faces, Windows ML EP, sidecar inference process | — |

### M0 findings (2026-12-09, RX 6500 XT, speed part)

Details and commands: `spikes/m0-engine/README.md`.

- **Go: the stack works.** `ort 2.0.0-rc.15` (ONNX Runtime 1.31) + DirectML loads and runs YuNet, SFace, and AuraFace FP32/FP16. Only `DirectML.dll` ships next to the exe; ONNX Runtime is statically linked.
- **The GPU pays off for recognition:** AuraFace takes ~130 ms per 5 faces on DirectML vs ~1,840 ms on CPU (~14×). For SFace the gain is ~5×.
- **The real bottleneck is decode + resize** (~400–500 ms per 12 MP photo): the pure-Rust `image` decoder plus a Triangle resize of the full-size image. M1 must decode with DCT downscaling (`turbojpeg`, 1/4 scale), run decode on a parallel CPU pool, and overlap it with GPU inference.
- **AuraFace on DirectML fails at batch > 1** (`BatchNormalization … 80070057`). Batch 1 works, so the spike caps the batch at 1 on DirectML. Try a fixed-batch re-export of the model in M1.
- **FP16 halves the file size with no speed gain;** FP16 vs FP32 cos-sim was 1.0000 on random inputs. Keep FP16 for size, pending validation on real faces.
- **Pending (needs consented photos):** accuracy of AuraFace vs SFace via `m0 verify`, and a detection sanity check via `m0 detect`.

### M1 results (2026-12-10)

M1 is done. The crates are `lumen-core`, `lumen-store`, `lumen-engine`, and `lumen-cli`; the workspace has 194 tests and the chaos test passes. Usage: `lumen --help`.

- **Chaos test passes.** About 11 hard kills per run (TerminateProcess) at random points, and the final DB is bit-for-bit identical to an uninterrupted run: statuses, attempts, every face and embedding, and the decisions. It passed 3 consecutive runs, and lock takeover after a kill works.
- **Speed (8 logical cores, 7 decode threads, AuraFace FP16 on DirectML):** 300 synthetic 12 MP photos processed in ~8.5 s (**~35 photos/s**) with DirectML, ~10 s on CPU. The synthetic photos have no faces, so recognition is not included here.
  - Estimate for real photos: `seconds ≈ photos / 35 + faces / 364`. 3,000 photos with ~5 faces each comes to roughly 2–3 minutes.
  - The pipeline is decode-bound; profiling why it stays below the theoretical ~65 photos/s is a post-v1 optimization.
- **Decoder:** `jpeg-decoder` with DCT scaling + `fast_image_resize` (~85–107 ms per 12 MP photo, single thread). It is pure Rust, so no CMake/NASM is needed (replaces the `turbojpeg` plan).
- **DirectML batching fixed:** a fixed batch-8 AuraFace FP16 model (`scripts/fix_batch.py`) runs at 364 faces/s vs 63 faces/s at batch 1. SFace is baked to batch 1.
- **GPU loss:** on `DeviceLost`, the engine falls back to CPU and retries the photo once.
- **Still open:** accuracy on real faces (AuraFace vs SFace, threshold calibration; the match thresholds are provisional), the per-photo watchdog (M5), and adding samples to an already-enrolled person (`enroll --force` currently creates a duplicate).

### M2–M5 results (2026-12-10)

M2–M5 are done in code. Totals: about 500 Rust tests across the workspace (130 in `lumen-app`) and 241 UI tests (Vitest). Run the app with `corepack pnpm tauri dev` from the repo root; in a normal browser, `corepack pnpm --filter lumen-ui dev` shows every screen with a fake backend (`?mock=…` adds error and edge states).

- **M2 App shell.** Tauri 2 with typed IPC (tauri-specta generates `ui/src/bindings.ts`; a test fails if it is stale). The service layer has no Tauri types and is tested with a fake event sink. UI: Atkinson Hyperlegible, light/dark tokens at AA or better, es/en following Windows, keyboard-complete. An independent design review (25 items) was applied: next-step buttons with focus handoff, honest step status, LatAm Spanish, no opacity-only states.
- **M3 Review.** Flow is People → Photos → Results → Share. Review shows one face at a time and works by keyboard only (Y/Enter yes, N not them, 1–3 pick another, S skip, U or Ctrl+Z undo). Undo is stored in the DB and survives restarts. There is a per-person gallery with "not this person". Calibration suggests stricter or more flexible settings from at least 20 answers. Re-picking the people folder adds only new photos and no longer duplicates people. Thumbnails come through a `lumen-thumb://` protocol with a disk cache.
- **M4 Export.** Outputs are a folder per person (hardlink, else an atomic copy), collages (A4 3×3 or phone 2×4, with the name and event in the header) and deterministic zips, optionally split at 25 MB. The plan is stored in the DB (schema v3) and resumes after a crash. Chaos test: about 12 hard kills, and the result is byte-identical to an uninterrupted run with no `.partial` files left.
- **M5 Hardening.** Every §6 row has a test. The mapping lives in the M5 commit messages and in the `hardening` test files.
  - **Hung engine:** the per-photo watchdog fails only that photo, and a wedged GPU call makes the app rebuild the engine on CPU and carry on.
  - **Unplugged drives:** their photos wait as pending and resume once the drive is back or remapped.
  - **Corrupt database:** it is restored automatically from the newest valid backup.
  - **Full disk:** a typed error, checked before exports and backups.
  - **Purge face data:** a test scans the DB file bytes after the purge to prove the data is gone.
  - **Support report:** a zip with no names, paths, photos or faces.
  - **Project lock:** written atomically. The chaos test found that a kill could leave an empty lock behind.
- **Manual-only checks, not automated:**
  - A real second launch focusing the window, and the real window-close drain.
  - Sleep blocking, DirectML recovery after a real sleep or wake, and a truly wedged ONNX call.
  - The native save dialog.
- **Still open:**
  - Threshold calibration on a bigger consented set (see "Real-photo check" below).
  - The main UI chunk is over 500 kB (fine offline).

### Unnamed people (2026-12-10)

Faces decided `unknown` (good quality, no manual decision) are grouped by similarity with a greedy incremental scheme (`lumen-core::unnamed`): faces in face-id order, each compared with up to 8 representatives per group (max cosine), joining the best group at or above the project's auto-assign threshold that holds no face of the same photo, else opening a new one. Groups are recomputed on demand from cached embeddings and never stored. A group spanning at least 3 distinct photos is an "unnamed person" lettered A, B, ... AA by distinct photos (descending), ties by smallest face id. The rest stay "unidentified" (good-quality unknown faces only). The Results screen lists them with a face and a "Give a name" action: the group's faces (up to 60, spread evenly) become enrollment samples of a new person (or of the existing person with that name) and matching re-runs. Export adds a folder per unnamed person ("Persona A" / "Person A", by the screen language) and "Sin identificar" / "Unidentified"; collages and zips include them. Schema v4 drops the `export_items.person_id` foreign key so the plan can carry their synthetic (negative) ids. Letters are stable: schema v5 remembers the letter of each face (`unnamed_letters`, no foreign key), a recomputed group takes the letter most of its remembered faces carry (the bigger group wins a contested one), a new group gets the next letter nobody ever had, and the letters of named or vanished groups are never reused. Naming "Persona A" therefore leaves "Persona B" as B, and export folders keep their names. Known limit: one greedy pass can split a person into two groups.

### Closed after M5 (2026-12-10)

- **Decode watchdog.** A decode that blocks longer than the per-photo limit runs on a helper thread the worker walks away from: the photo fails as `timed out` (one attempt), or, if the decoder says its root is unreachable (`PhotoDecoder::root_reachable`), stays pending and the root is reported once. The rest of that root is handed back without another decode attempt, so a dead drive costs one wait per decode worker, not one per photo. The blocked call still ends only when the OS returns it, and `Runner::run` cannot finish before that.
- **Project lock.** An abandoned (wedged) run thread held an `Arc<Project>`, so closing or switching the project left the lock file behind. `Project::release` now fences the store (later calls from any holder fail) and releases the lock; the service calls it after the closing backup.
- **Low-power mode.** `EngineOptions.lowPower` halves the decode threads and the CPU inference threads (the UI does not expose it yet).
- **CI.** `cargo fmt --check` and `cargo clippy --workspace --all-targets -D warnings` are enforced.

### Real-photo check (2026-12-10, local only)

28 consented photos, CLI release build, DirectML, 2 reference photos per person (1 for C and D), default provisional thresholds (0.45 / 0.30 / 0.06). Against the owner's ground truth, no photo was assigned to a wrong person:

| Person | In truth | Found | Missed | Wrong |
|---|---|---|---|---|
| A | 15 | 13 | 2 (17, 25) | 0 |
| B | 9 | 7 | 2 (17, 24) | 0 |
| C | 3 | 3 | 0 | 0 |
| D | 2 | 2 | 0 | 0 |

The misses are matching limits, not bugs: B in 17 and 24 scored 0.38 / 0.39 (the review queue, correct person), A in 17 and 25 scored about 0.13 (different look from the 2 references). Overall 25 auto, 3 review, 11 unknown faces; of the unknown faces 7 are good quality and none formed a group of 3 photos, so no unnamed people appeared. More reference photos or confirming review matches (gallery expansion) would recover the misses; the thresholds still need a larger set.

### M6 results (2026-12-10)

Packaging is done in code and was proven locally on one machine; the multi-machine acceptance test is still open. Usage: `docs/RELEASING.md`.

- **Installer:** `corepack pnpm tauri build` makes the NSIS setup (per-user, no admin, English + Spanish chosen from Windows, desktop and Start Menu shortcuts, WebView2 bootstrapper embedded). It installs `Lumen Faces.exe`, `DirectML.dll`, `models/`, `LICENSE` and `THIRD_PARTY_NOTICES.md`. A silent install, launch (the window stays up and `DirectML.dll` loads from the install folder) and silent uninstall (folder, shortcuts and registry entry gone) were run locally. `scripts/collect_release_assets.ps1` renames it to `LumenFaces-setup.exe` and writes the checksums; `scripts/package_portable.ps1` makes `LumenFaces-portable.zip`.
- **Size: about 244 MiB, not the ~150 MB target.** The app loads two AuraFace FP16 files: the fixed-batch-8 one on DirectML and the dynamic one on CPU (the engine falls back to the plain file, and `OnnxEngineFactory` requires it). SFace and the FP32 AuraFace are not shipped (the UI offers no way to pick them). Shipping one model would roughly halve the size: either the dynamic one alone (GPU recognition drops from ~364 to ~63 faces/s) or `b8` alone with padding on CPU (slower for photos with few faces). Not decided.
- **Models in CI:** `scripts/fetch_models.py` downloads the upstream models from Hugging Face, verifies their SHA-256 and rebuilds the FP16 models; with the pinned `scripts/requirements.txt` the conversion is byte-for-byte reproducible, so the derived files are checked against exact hashes too.
- **CI:** `ci.yml` (Rust tests with the real models, clippy on library and binary code, UI tests and build, `cargo deny`) and `release.yml` (tag `v*.*.*`: tests, installer, portable zip, checksums, optional SignPath signing, GitHub Release). Not run on GitHub yet. `cargo fmt --check` and clippy on all targets are enforced.
- **Licenses:** `deny.toml` allows only permissive licenses plus MPL-2.0 (Tauri's HTML tooling) and fails on anything unknown. `THIRD_PARTY_NOTICES.md` is generated by `scripts/generate_notices.py` (cargo-about for Rust, pnpm for the UI, static entries for the models and runtimes).
- **DirectML is not open source.** `DirectML.dll` 1.15.4 is Microsoft's redistributable under the "Microsoft Software License Terms" (copy in `third_party/`): it may be redistributed inside Windows applications, but it is proprietary. This conflicts with a strict reading of "no proprietary components" in the SignPath OSS terms (system libraries are allowed, a redistributed copy is arguably not). Ask SignPath when applying. Fallback: do not bundle the DLL and rely on the DirectML that ships with Windows 10 1903+ (needs a version check; the system copy may be older than what ONNX Runtime expects), or run on CPU only.

**Minimum for the camp:** M0–M4, run from a dev build on the organizer's PC. M5–M7 make it shareable with other people.

> M7 does not depend on M1–M5: the site can be built in parallel by whoever is strongest in TypeScript, with a placeholder button until the first release exists.

---

## 13. Risks

| Risk | Impact | Mitigation |
|---|---|---|
| `ort` 2.x is still RC; API churn | Build breaks | Pin the exact version at M0; wrap behind `FaceEngine` |
| DirectML quirks on a specific driver | Slow or crashing GPU path | Benchmark + automatic CPU fallback |
| Small / blurred faces in group shots | Low recall | Review queue; tiled detection post-v1 |
| Unsigned exe → browser + SmartScreen warnings | Non-technical users give up at the warning | Screenshot guide on the site now; SignPath free OSS signing (section 14) |
| SignPath application rejected or slow | Stays unsigned | Guide on the site remains; re-apply after fixing whatever they flag |
| Open-licensed models less accurate than InsightFace | More photos land in review | Measure in M0; the review queue absorbs the gap; gallery expansion improves recall |
| Non-permissive dependency sneaks in | Breaks the OSS signing terms | `cargo deny` + license check fail CI |
| Installer too heavy | Slow downloads on mobile data | AuraFace FP16 (~halves size), or SFace (~60 MB installer) if its accuracy holds |
| Antivirus false positive on the installer | Download blocked | Standard NSIS (no custom packers), signing, submit false-positive reports to vendors if it happens |
| Team is new to Rust | Slower M1 | Keep Rust in `lumen-core`/adapters, keep the UI in TS, keep the command surface small and typed |
| Camp date before M4 | No app at the event | Not a blocker: capture enrollment with the protocol; process afterwards |

---

## 14. Distribution and download site

**Yes, it ships as a single `.exe`.** Tauri's NSIS bundler produces one file, `LumenFaces-setup.exe`. The user double-clicks it, clicks Install, and gets a desktop shortcut. No admin rights, no Python, nothing to configure.

| Topic | Decision |
|---|---|
| Format | NSIS setup `.exe`, per-user install (`installMode: currentUser`), so there is no admin prompt |
| Installer language | Spanish + English, auto-selected from the Windows language |
| WebView2 | Preinstalled on Windows 11 and on up-to-date Windows 10. Use `embedBootstrapper` (~2 MB) as a safety net; `offlineInstaller` (~130 MB extra) only if offline installs become a requirement |
| Size target | **~150 MB** with AuraFace in FP16 (~130 MB instead of ~261 MB), or **~60 MB** with SFace. The choice is made in M0 by measured accuracy on real photos, not by guess |
| Portable zip | Secondary option for USB sharing: `LumenFaces-portable.zip` (exe + DLLs + models). Not the default, because zips confuse non-technical users |
| Why not a self-contained portable exe | ONNX Runtime, DirectML, and the models must exist as files. Embedding and self-extracting them adds complexity and triggers antivirus heuristics. The installer *is* the one file the user handles |
| Uninstall | Standard Windows "Apps" uninstall. Projects and photos are never touched |
| Updates | No auto-updater: the app never downloads or installs anything. It shows its version in Settings and, only if the user agreed, checks GitHub for a newer release and shows a notice whose button opens the download page. The site always serves the latest version |
| Requirements | Windows 10/11 64-bit, 8 GB RAM recommended, ~1 GB free disk plus space for exports |

### Code signing (the biggest UX risk for this audience)

An unsigned `.exe` downloaded from the web triggers the browser's "uncommon download" warning and then Windows SmartScreen ("Windows protected your PC"). For people who barely use a computer, that screen is where they give up.

**Decision: everything free. Apply to the SignPath Foundation free OSS code-signing program.** Until approval, ship unsigned with a 2-screenshot guide on the site ("More info" → "Run anyway").

What the program requires, and how this project meets it (verify against the current terms when applying):

| Requirement | How we meet it |
|---|---|
| OSI-approved license, public repo | MIT license; public GitHub repo |
| No proprietary / non-open-source components | Permissively licensed models only (section 2); OS system libraries are allowed |
| Fully automated build from the repo source | GitHub Actions builds the installer; nothing is built by hand |
| MFA for every team member (GitHub + SignPath) | Enforced in the GitHub organization settings |
| Public code signing policy + attribution | `docs/CODE_SIGNING_POLICY.md` and the site footer: "Free code signing provided by SignPath.io, certificate by SignPath Foundation" |

Notes:
- The certificate is issued to **SignPath Foundation**, so Windows shows that name as the publisher, not "Lumen Faces".
- Signing removes "Unknown publisher", but SmartScreen reputation can still take time to build. Keep the guide on the site until the warning stops appearing.
- Approval is not guaranteed and takes time. Apply as soon as the repo has a working CI build (M6).

### Licensing

| Item | License |
|---|---|
| Lumen Faces source code | **MIT** (`LICENSE`) |
| YuNet | MIT (OpenCV Zoo) |
| AuraFace-v1 / SFace | Apache-2.0 |
| ONNX Runtime | MIT |
| DirectML (`DirectML.dll`, redistributable) | Microsoft Software License Terms: proprietary, redistribution inside Windows apps allowed. The one non-OSI component (see M6 results) |
| All dependencies | Listed in `THIRD_PARTY_NOTICES.md`, generated in CI (`cargo about` / `license-checker`) |

CI fails if a dependency with a non-permissive or unknown license enters the build (`cargo deny`).

### Download site (`site/`, Astro)

- Static Astro site, Spanish first and i18n-ready, hosted for free on GitHub Pages or Cloudflare Pages.
- The `.exe` is attached to **GitHub Releases**: static hosts cap file sizes, and Releases allow up to 2 GB per file. Publish a version-less asset name, so the button points to the stable URL `…/releases/latest/download/LumenFaces-setup.exe`, which always serves the newest version.
- No analytics and no cookies, so there is no cookie banner.
- Publish the SHA-256 checksum next to the button.

One page, in this order:

1. **Hero:** one sentence + one giant "Descargar para Windows" button (version and size under it).
2. **3 steps with screenshots:** Download → Install → Open.
3. **SmartScreen guide** (only while unsigned).
4. **Privacy promise:** "Your photos never leave your computer."
5. **≤60 s video/GIF** of the full flow.
6. **Requirements + FAQ.**
7. Visitors on macOS/phones see a friendly "Windows only for now" instead of the button.

### Release pipeline (CI)

Pushing a tag `vX.Y.Z` triggers GitHub Actions on `windows-latest`. It runs all tests, builds the installer with `tauri-action`, has SignPath sign it (once approved), and attaches `LumenFaces-setup.exe` + checksum to a GitHub Release. The release event also rebuilds the site, so the version text stays in sync.

---

## 15. Open decisions

- [ ] Camp date (drives scope cut).
- [ ] Real volume: people and photos.
- [ ] Who captures enrollment photos, and with which device.
- [ ] Collage layout(s) wanted.
- [x] Everything free: public repo, MIT license, SignPath free OSS signing (section 14).
- [ ] Recognizer: AuraFace vs SFace (decided by M0 measurements).
- [ ] DirectML redistribution vs the SignPath OSS terms, and whether to ship one AuraFace FP16 file instead of two (installer size). See M6 results.
- [ ] GitHub organization/account that will own the public repo.
- [ ] Domain for the download site, or the free `*.pages.dev` / `*.github.io` subdomain.

## Next step

M0–M6 are done in code (M7, the download site, lives in a separate repo). What remains needs people, not code:

1. Push, then tag `v0.1.0` to run the release workflow for real (see `docs/RELEASING.md`).
2. Apply to SignPath Foundation; ask about shipping `DirectML.dll` (Microsoft license).
3. M6 acceptance: install on an Intel iGPU laptop, an NVIDIA PC and a CPU-only PC; a non-technical tester installs it unaided.
4. Run the manual-only checks listed in "M2–M5 results".
5. Calibrate thresholds on a real event: enroll 3–5 reference photos per person (two were enough for zero wrong assignments, but missed tilted or covered faces).
