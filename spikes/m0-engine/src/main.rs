//! `m0` CLI: DirectML/CPU smoke test, benchmark, detection preview and verification eval.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use image::{Rgb, RgbImage};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

use m0_engine::align::align_face;
use m0_engine::embed::{Embedder, Recognizer, cosine_similarity, models_dir};
use m0_engine::engine::{ExecutionTarget, describe_inputs, describe_outputs};
use m0_engine::metrics::{best_threshold_accuracy, summarize, tar_at_far};
use m0_engine::yunet::{Detection, YuNet, largest};

const YUNET_FILE: &str = "face_detection_yunet_2023mar.onnx";

#[derive(Parser)]
#[command(name = "m0", about = "Lumen Faces M0 engine spike")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Load every model on the chosen execution provider and print its I/O.
    Info {
        #[arg(long, value_enum)]
        ep: ExecutionTarget,
    },
    /// Measure decode / detect / embed time per image.
    Bench {
        #[arg(long, value_enum)]
        ep: ExecutionTarget,
        #[arg(long, value_enum)]
        recognizer: Recognizer,
        #[arg(long)]
        images: Option<PathBuf>,
        #[arg(long)]
        synthetic: Option<usize>,
        #[arg(long, default_value_t = 5)]
        faces_per_image: usize,
    },
    /// Draw detections on an image for visual checks.
    Detect {
        #[arg(long, value_enum)]
        ep: ExecutionTarget,
        #[arg(long)]
        image: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Genuine/impostor verification eval over `<dir>/<person>/*.jpg`.
    Verify {
        #[arg(long, value_enum)]
        ep: ExecutionTarget,
        #[arg(long, value_enum)]
        recognizer: Recognizer,
        #[arg(long)]
        dir: PathBuf,
        /// Also compare AuraFace FP32 vs FP16 embeddings per face.
        #[arg(long)]
        compare_fp16: bool,
    },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Info { ep } => info(ep),
        Command::Bench {
            ep,
            recognizer,
            images,
            synthetic,
            faces_per_image,
        } => bench(ep, recognizer, images, synthetic, faces_per_image),
        Command::Detect { ep, image, out } => detect(ep, &image, &out),
        Command::Verify {
            ep,
            recognizer,
            dir,
            compare_fp16,
        } => verify(ep, recognizer, &dir, compare_fp16),
    }
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

fn load_rgb(path: &Path) -> Result<RgbImage> {
    Ok(image::open(path)
        .with_context(|| format!("decoding {}", path.display()))?
        .to_rgb8())
}

fn list_images(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png"))
        })
        .collect();
    files.sort();
    Ok(files)
}

fn info(ep: ExecutionTarget) -> Result<()> {
    let dir = models_dir();
    println!("execution provider requested: {}", ep.label());
    let yunet = YuNet::load(&dir.join(YUNET_FILE), ep)?;
    println!("\n{YUNET_FILE}: loaded on {}", ep.label());
    print_io(
        &describe_inputs(yunet.session()),
        &describe_outputs(yunet.session()),
    );
    for rec in [
        Recognizer::AuraFace,
        Recognizer::AuraFaceFp16,
        Recognizer::SFace,
    ] {
        let e = Embedder::load(rec, &dir, ep)?;
        println!("\n{}: loaded on {}", rec.file_name(), ep.label());
        print_io(
            &describe_inputs(e.session()),
            &describe_outputs(e.session()),
        );
    }
    if ep == ExecutionTarget::DirectMl {
        println!(
            "\nDirectML registered with error_on_failure: every model above loaded through the DirectML EP."
        );
    }
    Ok(())
}

fn print_io(inputs: &[String], outputs: &[String]) {
    println!("  inputs ({}):", inputs.len());
    for i in inputs.iter().take(4) {
        println!("    {i}");
    }
    if inputs.len() > 4 {
        println!(
            "    ... {} more (weights listed as graph inputs)",
            inputs.len() - 4
        );
    }
    println!("  outputs ({}):", outputs.len());
    for o in outputs {
        println!("    {o}");
    }
}

/// Generates (once) smooth-gradient + noise JPEGs so decode cost is realistic.
fn ensure_synthetic(n: usize) -> Result<Vec<PathBuf>> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/m0-synthetic");
    fs::create_dir_all(&dir)?;
    let mut paths = Vec::new();
    for i in 0..n {
        let path = dir.join(format!("synthetic_{i:04}.jpg"));
        if !path.exists() {
            let mut rng = StdRng::seed_from_u64(i as u64);
            let (w, h) = (4000u32, 3000u32);
            let (fx, fy) = (rng.random_range(0.5..2.0f32), rng.random_range(0.5..2.0f32));
            let img = RgbImage::from_fn(w, h, |x, y| {
                let u = x as f32 / w as f32;
                let v = y as f32 / h as f32;
                let n: i32 = rng.random_range(-12..=12);
                let c = |base: f32| ((base * 255.0) as i32 + n).clamp(0, 255) as u8;
                Rgb([c(u * fx % 1.0), c(v * fy % 1.0), c((u + v) * 0.5)])
            });
            let file = fs::File::create(&path)?;
            let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(
                std::io::BufWriter::new(file),
                90,
            );
            img.write_with_encoder(enc)?;
        }
        paths.push(path);
    }
    Ok(paths)
}

fn random_face(rng: &mut StdRng) -> RgbImage {
    RgbImage::from_fn(112, 112, |_, _| {
        Rgb([rng.random(), rng.random(), rng.random()])
    })
}

fn bench(
    ep: ExecutionTarget,
    rec: Recognizer,
    images: Option<PathBuf>,
    synthetic: Option<usize>,
    k: usize,
) -> Result<()> {
    let (paths, real) = match (images, synthetic) {
        (Some(dir), _) => (list_images(&dir)?, true),
        (None, Some(n)) => (ensure_synthetic(n)?, false),
        _ => bail!("pass --images <dir> or --synthetic <N>"),
    };
    if paths.is_empty() {
        bail!("no images found");
    }
    let dir = models_dir();
    let mut yunet = YuNet::load(&dir.join(YUNET_FILE), ep)?;
    let mut embedder = Embedder::load(rec, &dir, ep)?;
    let mut rng = StdRng::seed_from_u64(42);

    // Warm-up: 3 iterations on the first image.
    let first = load_rgb(&paths[0])?;
    for _ in 0..3 {
        yunet.detect(&first)?;
        let faces: Vec<_> = (0..k.max(1)).map(|_| random_face(&mut rng)).collect();
        embedder.embed(&faces)?;
    }

    let (mut t_dec, mut t_det, mut t_emb, mut n_faces) = (0.0, 0.0, 0.0, 0usize);
    let wall = Instant::now();
    for p in &paths {
        let s = Instant::now();
        let img = load_rgb(p)?;
        t_dec += ms(s);

        let s = Instant::now();
        let dets = yunet.detect(&img)?;
        t_det += ms(s);

        let faces: Vec<RgbImage> = if real {
            dets.iter()
                .map(|d| align_face(&img, &d.landmarks))
                .collect()
        } else {
            (0..k).map(|_| random_face(&mut rng)).collect()
        };
        n_faces += faces.len();
        let s = Instant::now();
        if !faces.is_empty() {
            embedder.embed(&faces)?;
        }
        t_emb += ms(s);
    }
    let total_wall = wall.elapsed().as_secs_f64();
    let n = paths.len() as f64;
    println!(
        "ep={} recognizer={:?} images={} faces/image(avg)={:.1} mode={}",
        ep.label(),
        rec,
        paths.len(),
        n_faces as f64 / n,
        if real { "real" } else { "synthetic" }
    );
    println!("| decode ms | detect ms | embed ms | total ms | images/s |");
    println!("|---|---|---|---|---|");
    let total = (t_dec + t_det + t_emb) / n;
    println!(
        "| {:.1} | {:.1} | {:.1} | {:.1} | {:.2} |",
        t_dec / n,
        t_det / n,
        t_emb / n,
        total,
        n / total_wall
    );
    Ok(())
}

fn draw_rect(img: &mut RgbImage, d: &Detection, color: Rgb<u8>) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let (x1, y1) = (d.x as i32, d.y as i32);
    let (x2, y2) = ((d.x + d.w) as i32, (d.y + d.h) as i32);
    let t = (w.max(h) / 400).max(2);
    for off in 0..t {
        for x in x1..=x2 {
            for y in [y1 + off, y2 - off] {
                if x >= 0 && y >= 0 && x < w && y < h {
                    img.put_pixel(x as u32, y as u32, color);
                }
            }
        }
        for y in y1..=y2 {
            for x in [x1 + off, x2 - off] {
                if x >= 0 && y >= 0 && x < w && y < h {
                    img.put_pixel(x as u32, y as u32, color);
                }
            }
        }
    }
}

fn draw_dot(img: &mut RgbImage, cx: f32, cy: f32, r: i32, color: Rgb<u8>) {
    for dy in -r..=r {
        for dx in -r..=r {
            let (x, y) = (cx as i32 + dx, cy as i32 + dy);
            if dx * dx + dy * dy <= r * r
                && x >= 0
                && y >= 0
                && x < img.width() as i32
                && y < img.height() as i32
            {
                img.put_pixel(x as u32, y as u32, color);
            }
        }
    }
}

fn detect(ep: ExecutionTarget, image: &Path, out: &Path) -> Result<()> {
    let mut yunet = YuNet::load(&models_dir().join(YUNET_FILE), ep)?;
    let mut img = load_rgb(image)?;
    let s = Instant::now();
    let dets = yunet.detect(&img)?;
    println!("{} face(s) in {:.1} ms", dets.len(), ms(s));
    let r = (img.width().max(img.height()) / 300).max(2) as i32;
    let colors = [
        Rgb([255, 0, 0]),
        Rgb([0, 255, 0]),
        Rgb([0, 128, 255]),
        Rgb([255, 255, 0]),
        Rgb([255, 0, 255]),
    ];
    for d in &dets {
        println!(
            "  score {:.3} box ({:.0},{:.0},{:.0},{:.0})",
            d.score, d.x, d.y, d.w, d.h
        );
        draw_rect(&mut img, d, Rgb([0, 255, 0]));
        for (lm, c) in d.landmarks.iter().zip(colors) {
            draw_dot(&mut img, lm[0], lm[1], r, c);
        }
    }
    img.save(out)?;
    println!("saved {}", out.display());
    Ok(())
}

fn verify(ep: ExecutionTarget, rec: Recognizer, dir: &Path, compare_fp16: bool) -> Result<()> {
    let models = models_dir();
    let mut yunet = YuNet::load(&models.join(YUNET_FILE), ep)?;
    let mut embedder = Embedder::load(rec, &models, ep)?;

    let mut people: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    people.sort();

    let mut crops = Vec::new();
    let mut labels = Vec::new();
    let mut skipped = 0;
    for (pi, person) in people.iter().enumerate() {
        for img_path in list_images(person)? {
            let img = load_rgb(&img_path)?;
            match largest(&yunet.detect(&img)?) {
                Some(d) => {
                    crops.push(align_face(&img, &d.landmarks));
                    labels.push(pi);
                }
                None => {
                    skipped += 1;
                    eprintln!("no face: {}", img_path.display());
                }
            }
        }
    }
    println!(
        "people={} faces={} photos without face={skipped}",
        people.len(),
        crops.len()
    );

    let embs = embedder.embed(&crops)?;
    let (mut genuine, mut impostor) = (Vec::new(), Vec::new());
    for i in 0..embs.len() {
        for j in (i + 1)..embs.len() {
            let s = cosine_similarity(&embs[i], &embs[j]);
            if labels[i] == labels[j] {
                genuine.push(s)
            } else {
                impostor.push(s)
            }
        }
    }
    for (name, v) in [("genuine", &genuine), ("impostor", &impostor)] {
        match summarize(v) {
            Some(s) => println!(
                "{name}: pairs={} mean={:.4} min={:.4} max={:.4}",
                s.count, s.mean, s.min, s.max
            ),
            None => println!("{name}: no pairs"),
        }
    }
    if let Some((t, acc)) = best_threshold_accuracy(&genuine, &impostor) {
        println!(
            "best-threshold accuracy: {:.2}% at threshold {t:.4}",
            acc * 100.0
        );
    }
    for far in [1e-2f32, 1e-3] {
        match tar_at_far(&genuine, &impostor, far) {
            Some(tar) => println!("TAR @ FAR={far:e}: {:.2}%", tar * 100.0),
            None => println!("TAR @ FAR={far:e}: not enough impostor pairs"),
        }
    }

    if compare_fp16 {
        let mut a = Embedder::load(Recognizer::AuraFace, &models, ep)?;
        let mut b = Embedder::load(Recognizer::AuraFaceFp16, &models, ep)?;
        let (ea, eb) = (a.embed(&crops)?, b.embed(&crops)?);
        let sims: Vec<f32> = ea
            .iter()
            .zip(&eb)
            .map(|(x, y)| cosine_similarity(x, y))
            .collect();
        match summarize(&sims) {
            Some(s) => println!(
                "FP32 vs FP16 cos-sim over {} faces: min={:.6} mean={:.6}",
                s.count, s.min, s.mean
            ),
            None => println!("FP32 vs FP16: no faces"),
        }
    }
    Ok(())
}
