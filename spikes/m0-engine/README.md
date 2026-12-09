# M0 engine spike

Proves that ONNX Runtime (`ort` 2.0.0-rc.15) with the DirectML execution provider runs our open-licensed
face models (YuNet detector; AuraFace / SFace recognizers) and measures GPU (DirectML) vs CPU speed.
Also contains the verification eval to run later on consented photos.

Models are read from `<repo>/models` (override with `M0_MODELS_DIR`). Run everything with `--release`
for meaningful numbers.

## Commands

```sh
cargo run --release -p m0-engine -- info   --ep dml            # or cpu
cargo run --release -p m0-engine -- bench  --ep dml --recognizer auraface --synthetic 30
cargo run --release -p m0-engine -- bench  --ep cpu --recognizer sface --images <dir> [--faces-per-image 5]
cargo run --release -p m0-engine -- detect --ep dml --image photo.jpg --out out.png
cargo run --release -p m0-engine -- verify --ep dml --recognizer auraface --dir <people-dir> [--compare-fp16]
```

- `--ep cpu|dml`; `--recognizer auraface|auraface-fp16|sface`.
- `bench --synthetic N` writes N 4000x3000 JPEGs (gradient + noise) once to `target/m0-synthetic/` and
  reuses them. Each image: decode, letterbox + YuNet, then embed K random 112x112 crops (K = `--faces-per-image`,
  default 5). With `--images`, real detections are aligned and embedded instead. 3 warm-up iterations.
- `verify` expects `<dir>/<person>/*.jpg`; largest face per photo; prints genuine/impostor stats, best-threshold
  accuracy, TAR at FAR 1e-2 / 1e-3 (only when enough impostor pairs), and with `--compare-fp16` the cosine
  similarity between AuraFace FP32 and FP16 embeddings per face.
- `cargo test` runs unit tests plus model integration tests (skipped with a message when models are missing).

## Results

Hardware: AMD Radeon RX 6500 XT (4 GB), Windows 11. The GPU name is taken from the task brief; it was not
queried in this run, and the DirectML device selection is the ORT default (adapter 0, GPU filter). Note that
`m0 info --ep dml` only proves DirectML registered successfully (`error_on_failure`); that the adapter is the
RX 6500 XT should be confirmed in Task Manager during a bench run.

`bench --synthetic 30`, release build, 5 faces per image, ms per image (average over 30 images):

| Recognizer | EP | decode | detect | embed (5 faces) | total | images/s |
|---|---|---|---|---|---|---|
| auraface | cpu | 220.1 | 174.8 | 1839.8 | 2234.7 | 0.45 |
| auraface | dml | 234.6 | 171.8 | 132.4 | 538.8 | 1.83 |
| auraface-fp16 | cpu | 419.8 | 302.8 | 3426.7 | 4149.3 | 0.24 |
| auraface-fp16 | dml | 307.3 | 226.8 | 105.1 | 639.2 | 1.55 |
| sface | cpu | 208.7 | 183.6 | 190.3 | 582.7 | 1.70 |
| sface | dml | 328.4 | 232.6 | 35.8 | 596.8 | 1.65 |

Caveats: decode and letterbox use the pure-Rust `image` crate (no DCT downscaling), and decode/detect numbers
fluctuate 2x between runs on this machine (compare e.g. another auraface-dml run: decode 169 / detect 138 /
embed 109 / total 417 ms, 2.38 img/s). The embed column is the stable signal: AuraFace ~100-130 ms per 5 faces on DML
(batch 1 x 5) vs ~1.8 s on CPU (batch 5). Images/s is wall-clock and includes everything. Real photos with
real faces are not benchmarked yet.

## Findings

- **ort 2.0.0-rc.15 API** (ONNX Runtime 1.31): `ort::init().with_name(..).with_telemetry(false).build()?` returns
  an `Environment` (one per process); `Session::builder(&env)?` takes it explicitly. DirectML is
  `ort::ep::DirectML::default().build().error_on_failure()` passed to `with_execution_providers`. `Session::run`
  takes `&mut self`. Inputs: `ort::inputs!["name" => Tensor::from_array((shape, Vec<f32>))?]`; outputs:
  `try_extract_tensor::<f32>()` returns `(&Shape, &[f32])`. No `ndarray` dependency is needed (ort enables it by default
  but we use shape+Vec tuples).
- Builder errors are `ort::Error<SessionBuilder>`, which is not `Send + Sync`, so they cannot use `?` into
  `anyhow` directly; `engine.rs` maps them via `anyhow!("{err}")`.
- With the `directml` feature, prebuilt ONNX Runtime is statically linked into the exe; only `DirectML.dll` is
  copied next to it (`target/release/DirectML.dll`, `copy-dylibs`). No manual DLL placement was needed.
- DirectML session requirements applied: memory pattern off, sequential execution.
- **DirectML + AuraFace fails for batch > 1** (FP32 and FP16 files): `/features/BatchNormalization` ->
  `80070057 The parameter is incorrect` (the final BN runs on a 2D `[N,512]` tensor and the model metadata bakes batch 1).
  Batch 1 works. On CPU batch 5/16 works. So `Recognizer::max_batch(target)` is 1 on DML, 16 on CPU for AuraFace.
  A model re-export (rewriting that BN as a 4D op or fixed-batch) could re-enable DML batching; not attempted. For
  batching on DML a fixed-batch model variant is the likely fix. `M0_MAX_BATCH` env var overrides the batch size.
- SFace loads and runs feeding only `data` (weights listed as graph inputs are treated as overridable
  initializers; no workaround needed).
- AuraFace output is named `1333` and reports shape `[1,512]` although dynamic batching works on CPU.
- FP16 AuraFace (FP32 I/O) is slower than FP32 on CPU (cast overhead), and on DML it is faster in embed time
  (105 vs 132 ms / 5 faces) within noise; accuracy impact is measurable with `verify --compare-fp16` on real faces.
- Windows may throttle long-running processes started in a background shell (CPU time << wall time); run benches
  in the foreground.
