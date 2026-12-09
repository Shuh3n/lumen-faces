# Lumen Faces — Architecture & Implementation Plan

Lumen Faces is an offline Windows desktop app that sorts event photos by person. Organizers enroll each attendee with a few reference photos. The app scans the event photos, recognizes faces, and sends uncertain matches to a quick human review. It then exports one folder, collage, or zip per person. Every step is resumable: a crash, pause, sleep, or power loss never forces you to start over.

> **Key insight for the camp:** the app does NOT need to be finished before the event. Recognition runs after the event. During the camp you only need to capture enrollment photos with a fixed naming convention (see [Enrollment capture protocol](#enrollment-capture-protocol)).

---

## Quick path

1. **M0 spike:** prove ONNX Runtime + DirectML runs SCRFD + ArcFace on the RX 6500 XT. Go/no-go for the stack.
2. **M1 core CLI:** enrollment, scan, resumable processing queue, matching, SQLite. No UI yet. Chaos test passing.
3. **M2–M4 app:** Tauri shell, then review, then export.
4. **M5–M6:** hardening and installer, tested on 2–3 other PCs.

---

## 1. Scope

| In scope (v1) | Out of scope (v1) |
|---|---|
| Windows 10/11 x64 | macOS / Linux builds (architecture stays portable) |
| Enroll people from reference photos | Training or fine-tuning models |
| Scan folders of JPEG/PNG photos | HEIC, RAW, video (flagged as unsupported) |
| Auto-match + human review queue | Cloud sync, accounts, multi-user editing |
| Export per person: folder, collage, zip | Sending via WhatsApp / email (manual for now) |
| 100% offline, models bundled | Auto-updater |

**Target volume (assumed, confirm):** ~100–300 people, ~2,000–10,000 photos per event.

---

## 2. Stack

| Layer | Choice | Why |
|---|---|---|
| Desktop shell | **Tauri 2** | Small installer, native WebView2, Rust backend |
| Core | **Rust (stable)** | Single binary, fast, no Python runtime, no antivirus false positives |
| Inference | **`ort` 2.x** (ONNX Runtime) + **DirectML** EP | Works on any DX12 GPU (AMD, Intel, NVIDIA); CPU fallback |
| Face detection | **SCRFD 10G** (`det_10g.onnx`) | Accurate, handles small faces in group shots |
| Face embedding | **ArcFace R50** (`w600k_r50.onnx`) | Industry-standard 512-d embeddings |
| Storage | **SQLite** via `rusqlite` (bundled), WAL mode | Crash-safe, single file, portable |
| Parallelism | `rayon` + bounded `crossbeam` channels | CPU decode pool with backpressure |
| Image decode | `turbojpeg` (DCT downscaling) + `image` | Decode large JPEGs at reduced size: the real bottleneck |
| Hashing | `blake3` | Fast content identity |
| Logging | `tracing` + `tracing-appender` | Rotating log files for support |
| Frontend | React + TypeScript + Vite | Team already knows TS |
| UI state | TanStack Query (backend data) + Zustand (UI-only state) | Backend owns truth; UI is a view |
| UI kit | Tailwind + shadcn/ui | Fast, accessible components |

> **Verify at M0:** the exact `ort` 2.x version and its DirectML feature flag. `ort` is still in release-candidate, and the docs disagree on the bundled ONNX Runtime version.
>
> **DirectML status:** Microsoft keeps DirectML in sustained engineering; new work goes to Windows ML. The `FaceEngine` port (below) isolates this, so swapping to a Windows ML EP later is an adapter change, not a rewrite.
>
> **Model license:** InsightFace pretrained models are licensed for non-commercial use. That is fine for a camp. Re-check before any commercial use.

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
          │ SCRFD, align,  │   │ migrations,      │   │ zip, atomic     │
          │ ArcFace        │   │ backups          │   │ writes          │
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
  ui/                # React + TS
  models/            # ONNX models (git-lfs or downloaded by a setup script)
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
          EXIF orientation fix               (backpressure)   SCRFD → align → ArcFace          batched commits
          DCT downscale to ~1600 px                           (single session)                 (every 25 photos / 500 ms)
```

| Step | Detail |
|---|---|
| Scan | Walk folders, compute `content_key`, `INSERT OR IGNORE` into `photos` as `pending`. Re-running a scan is a no-op for known photos. |
| Decode | Apply **EXIF orientation** (phone photos are often rotated). Downscale during JPEG decode. |
| Detect | SCRFD at 640×640 letterbox. Faces below ~40 px are flagged `low_quality` and always go to review. |
| Align | 5-point similarity transform to the 112×112 ArcFace template. |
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
| No internet | Irrelevant: no network calls at all, and a strict CSP blocks remote origins. | N/A |

---

## 7. Hardware adaptation

| Step | Behavior |
|---|---|
| Probe | On first launch, list available EPs: DirectML (any DX12 GPU) and CPU. |
| Benchmark | Run ~5 warm inferences per EP, pick the fastest, and cache the result keyed by GPU name + driver version. |
| Tune | Decode threads = cores − 1 (min 1). ArcFace batch size from VRAM (4 GB → 16). CPU EP intra-op threads = physical cores. |
| Override | Settings: Engine = Auto / GPU / CPU. **Low-power mode** halves the threads so the laptop stays usable. |
| CUDA | **Not bundled.** CUDA DLLs add over 1 GB, and DirectML already covers NVIDIA cards. Revisit only if benchmarks justify it. |

---

## 8. UI screens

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

- All data stays in the project folder. The app makes zero network calls.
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
| Adapter | SCRFD decode + NMS on recorded model outputs; alignment math; SQLite migrations | `cargo test` per crate |
| Golden | Fixture images of consenting team members → same person ≥ T, different < T | `cargo test --features golden` |
| **Chaos** | A script kills the CLI at random points N times during a run, then asserts the final DB equals an uninterrupted run | `lumen-cli` + test harness |
| UI | Components with mocked Tauri commands | Vitest + Testing Library |
| Perf | Fixed 500-photo set; photos/sec per EP tracked per release | `criterion` / CLI bench |

---

## 12. Milestones

| Milestone | Deliverable | Done when |
|---|---|---|
| **M0 Spike** | CLI loads both models via `ort` + DirectML on the RX 6500 XT and embeds faces from one photo | Speed measured; GPU vs CPU compared; go/no-go recorded |
| **M1 Core CLI** | `lumen-core`, `lumen-engine`, `lumen-store`, `lumen-cli`: enroll, scan, process, match | Chaos test green; resume works after kill -9 |
| **M2 App shell** | Tauri + React: Projects, People, Library with live progress and pause/resume | Process a folder from the UI end-to-end |
| **M3 Review** | Review queue, calibration, gallery, undo | Ambiguous faces resolvable by keyboard only |
| **M4 Export** | Folders (hardlinks), collages, zips; resumable | Export survives a mid-run kill |
| **M5 Hardening** | Device-lost recovery, single instance, backups, missing drives, purge, diagnostics | Every row of the robustness table has a test |
| **M6 Packaging** | NSIS installer (per-user, no admin), offline WebView2 bootstrapper, models bundled | Installs and runs on: Intel iGPU laptop, NVIDIA PC, CPU-only PC |
| **Post-v1** | Unknown-face clustering, HEIC, tiled detection for tiny faces, Windows ML EP, sidecar inference process | — |

**Minimum for the camp:** M0–M4. M5–M6 make it shareable with other teams.

---

## 13. Risks

| Risk | Impact | Mitigation |
|---|---|---|
| `ort` 2.x is still RC; API churn | Build breaks | Pin the exact version at M0; wrap behind `FaceEngine` |
| DirectML quirks on a specific driver | Slow or crashing GPU path | Benchmark + automatic CPU fallback |
| Small / blurred faces in group shots | Low recall | Review queue; tiled detection post-v1 |
| Unsigned exe → SmartScreen warning | Teammates scared off | Document "More info → Run anyway", or buy a code-signing cert |
| Team is new to Rust | Slower M1 | Keep Rust in `lumen-core`/adapters, keep the UI in TS, keep the command surface small and typed |
| Camp date before M4 | No app at the event | Not a blocker: capture enrollment with the protocol; process afterwards |

---

## 14. Open decisions

- [ ] Camp date (drives scope cut).
- [ ] Real volume: people and photos.
- [ ] Who captures enrollment photos, and with which device.
- [ ] Collage layout(s) wanted.
- [ ] Code signing: yes / no.

## Next step

Start **M0**: scaffold the Cargo workspace and the spike CLI, then measure DirectML vs CPU on the RX 6500 XT.
