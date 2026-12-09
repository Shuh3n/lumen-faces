//! Single-threaded benchmark of the decode + analyze path.
//!
//! ```sh
//! cargo run --release -p lumen-engine --example bench -- --ep cpu --recognizer sface --n 30
//! cargo run --release -p lumen-engine --example bench -- --mode decoders --n 30
//! cargo run --release -p lumen-engine --example bench -- --mode recognizer --ep dml --plan b1
//! ```
//!
//! Synthetic 12 MP JPEGs (gradient + noise, no faces) are written once to
//! `target/m0-synthetic/` (shared with the M0 spike) and reused. Run in the FOREGROUND:
//! background processes get CPU-throttled on some Windows machines.

use std::path::{Path, PathBuf};
use std::time::Instant;

use clap::{Parser, ValueEnum};
use image::{Rgb, RgbImage};
use lumen_core::ports::FaceEngine;
use lumen_engine::engine::{DML_FIXED_BATCH, recognizer_model};
use lumen_engine::recognize::{BatchPlan, Embedder};
use lumen_engine::{
    ActiveTarget, EngineConfig, ExecutionTarget, FastPhotoDecoder, JpegBackend, OnnxFaceEngine,
    Recognizer,
};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

#[derive(Clone, Copy, ValueEnum)]
enum Ep {
    Cpu,
    Dml,
}

#[derive(Clone, Copy, ValueEnum)]
enum Rec {
    Auraface,
    AurafaceFp16,
    Sface,
}

#[derive(Clone, Copy, ValueEnum)]
enum Mode {
    /// Decode + full engine analyze per image.
    Pipeline,
    /// Decode only, both JPEG backends.
    Decoders,
    /// Recognizer only, on random aligned crops (faces/s).
    Recognizer,
}

#[derive(Clone, Copy, ValueEnum)]
enum Plan {
    /// What the engine would pick for this target.
    Default,
    /// Dynamic model, batch 1 (the pre-fix DirectML behavior).
    B1,
}

#[derive(Parser)]
struct Args {
    #[arg(long, value_enum, default_value = "cpu")]
    ep: Ep,
    #[arg(long, value_enum, default_value = "auraface-fp16")]
    recognizer: Rec,
    #[arg(long, value_enum, default_value = "pipeline")]
    mode: Mode,
    #[arg(long, value_enum, default_value = "default")]
    plan: Plan,
    #[arg(long, default_value_t = 30)]
    n: usize,
    /// Directory with the ONNX models (default: <repo>/models).
    #[arg(long)]
    models: Option<PathBuf>,
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn synthetic_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/m0-synthetic")
}

fn ensure_synthetic(n: usize) -> Vec<PathBuf> {
    let dir = synthetic_dir();
    std::fs::create_dir_all(&dir).expect("mkdir");
    let mut rng = StdRng::seed_from_u64(42);
    (0..n)
        .map(|i| {
            let path = dir.join(format!("synthetic_{i:04}.jpg"));
            if !path.exists() {
                write_synthetic(&path, i as u32, &mut rng);
            }
            path
        })
        .collect()
}

fn write_synthetic(path: &Path, seed: u32, rng: &mut StdRng) {
    let (w, h) = (4000u32, 3000u32);
    let img = RgbImage::from_fn(w, h, |x, y| {
        let n: u8 = rng.random_range(0..40);
        Rgb([
            ((x * 255 / w) as u8)
                .wrapping_add(n)
                .wrapping_add(seed as u8),
            ((y * 255 / h) as u8).wrapping_add(n),
            (((x + y) * 255 / (w + h)) as u8).wrapping_add(n),
        ])
    });
    img.save(path).expect("write synthetic jpeg");
}

fn models_dir(args: &Args) -> PathBuf {
    args.models
        .clone()
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models"))
}

fn recognizer(rec: Rec) -> Recognizer {
    match rec {
        Rec::Auraface => Recognizer::AuraFace,
        Rec::AurafaceFp16 => Recognizer::AuraFaceFp16,
        Rec::Sface => Recognizer::SFace,
    }
}

fn load_all(paths: &[PathBuf]) -> Vec<Vec<u8>> {
    paths
        .iter()
        .map(|p| std::fs::read(p).expect("read"))
        .collect()
}

fn bench_decoders(n: usize) {
    let paths = ensure_synthetic(n);
    let files = load_all(&paths); // read once so disk speed is out of the numbers
    println!("decode only, {n} synthetic 4000x3000 JPEGs, max side 1600, single thread");
    for (name, backend) in [
        (
            "jpeg-decoder DCT-scaled + fast_image_resize",
            JpegBackend::DctScaled,
        ),
        (
            "zune-jpeg full decode + fast_image_resize",
            JpegBackend::ZuneFull,
        ),
    ] {
        let dec = FastPhotoDecoder::new(|_| None).with_backend(backend);
        for f in files.iter().take(3) {
            dec.decode_bytes(f, "jpg").expect("warm-up");
        }
        let t = Instant::now();
        let mut px = 0usize;
        for f in &files {
            px += dec.decode_bytes(f, "jpg").expect("decode").rgb.len();
        }
        println!(
            "{name:<50} {:>7.1} ms/image  ({px} bytes out)",
            ms(t) / n as f64
        );
    }
}

fn bench_pipeline(args: &Args) {
    let paths = ensure_synthetic(args.n);
    let files = load_all(&paths);
    let target = match args.ep {
        Ep::Cpu => ExecutionTarget::Cpu,
        Ep::Dml => ExecutionTarget::DirectMl,
    };
    let rec = recognizer(args.recognizer);
    let config = EngineConfig {
        recognizer: rec,
        target,
        ..EngineConfig::new(models_dir(args))
    };
    let mut engine = OnnxFaceEngine::new(config).expect("engine");
    let dec = FastPhotoDecoder::new(|_| None);
    for f in files.iter().take(3) {
        let img = dec.decode_bytes(f, "jpg").expect("decode");
        engine.analyze(&img).expect("warm-up");
    }
    let (mut dec_ms, mut an_ms) = (0.0, 0.0);
    for f in &files {
        let t = Instant::now();
        let img = dec.decode_bytes(f, "jpg").expect("decode");
        dec_ms += ms(t);
        let t = Instant::now();
        let faces = engine.analyze(&img).expect("analyze");
        an_ms += ms(t);
        assert!(faces.is_empty() || !faces.is_empty());
    }
    let n = args.n as f64;
    println!(
        "pipeline {:?} on {} (plan {:?}): decode {:.1} ms, analyze {:.1} ms, total {:.1} ms/image ({:.2} images/s)",
        rec,
        engine.active_target().label(),
        engine.batch_plan(),
        dec_ms / n,
        an_ms / n,
        (dec_ms + an_ms) / n,
        n * 1000.0 / (dec_ms + an_ms)
    );
}

fn random_crops(count: usize) -> Vec<RgbImage> {
    let mut rng = StdRng::seed_from_u64(7);
    (0..count)
        .map(|_| {
            RgbImage::from_fn(112, 112, |_, _| {
                Rgb([rng.random(), rng.random(), rng.random()])
            })
        })
        .collect()
}

fn bench_recognizer(args: &Args) {
    let target = match args.ep {
        Ep::Cpu => ActiveTarget::Cpu,
        Ep::Dml => ActiveTarget::DirectMl,
    };
    let rec = recognizer(args.recognizer);
    let config = EngineConfig {
        recognizer: rec,
        ..EngineConfig::new(models_dir(args))
    };
    let (mut path, mut plan) = recognizer_model(&config, target);
    if matches!(args.plan, Plan::B1) {
        path = config.models_dir.join(rec.file_name());
        plan = BatchPlan::Dynamic { max: 1 };
    }
    let mut embedder = Embedder::load(&path, rec, target, plan, None).expect("load");
    let crops = random_crops(DML_FIXED_BATCH * 4);
    embedder.embed(&crops[..5]).expect("warm-up");
    embedder.embed(&crops).expect("warm-up");
    let reps = args.n.max(1);
    let t = Instant::now();
    for _ in 0..reps {
        embedder.embed(&crops).expect("embed");
    }
    let secs = t.elapsed().as_secs_f64();
    println!(
        "recognizer {:?} on {} plan {:?}: {:.1} faces/s",
        rec,
        target.label(),
        plan,
        (crops.len() * reps) as f64 / secs
    );
}

fn main() {
    let args = Args::parse();
    match args.mode {
        Mode::Decoders => bench_decoders(args.n),
        Mode::Pipeline => bench_pipeline(&args),
        Mode::Recognizer => bench_recognizer(&args),
    }
}
