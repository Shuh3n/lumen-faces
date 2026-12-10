//! Real-photo sanity check: detects faces in every JPEG of a folder, then compares the
//! largest face of each photo with every other one and groups photos by similarity.
//!
//! ```sh
//! cargo run --release -p lumen-engine --example similarity -- --dir testdata/private/inbox
//! ```
//!
//! Prints only geometry, scores and cosine similarities: never embeddings or pixels.

use std::path::{Path, PathBuf};

use clap::{Parser, ValueEnum};
use lumen_core::face::AnalyzedFace;
use lumen_core::ports::FaceEngine;
use lumen_engine::{EngineConfig, ExecutionTarget, FastPhotoDecoder, OnnxFaceEngine, Recognizer};

#[derive(Clone, Copy, ValueEnum)]
enum Ep {
    Auto,
    Cpu,
    Dml,
}

#[derive(Clone, Copy, ValueEnum)]
enum Rec {
    AurafaceFp16,
    Auraface,
    Sface,
}

#[derive(Parser)]
struct Args {
    /// Folder with the photos (*.jpg / *.jpeg).
    #[arg(long)]
    dir: PathBuf,
    #[arg(long, value_enum, default_value = "auto")]
    ep: Ep,
    #[arg(long, value_enum, default_value = "auraface-fp16")]
    recognizer: Rec,
    /// Directory with the ONNX models (default: <repo>/models).
    #[arg(long)]
    models: Option<PathBuf>,
    /// Similarity thresholds used to group photos (single linkage).
    #[arg(long, value_delimiter = ',', default_values_t = vec![0.45, 0.30])]
    thresholds: Vec<f32>,
}

fn photos(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("read dir")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg"))
        })
        .collect();
    // Natural order: 2.jpg before 10.jpg.
    files.sort_by_key(|p| {
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        (stem.parse::<u64>().unwrap_or(u64::MAX), stem.to_owned())
    });
    files
}

fn largest(faces: &[AnalyzedFace]) -> Option<&AnalyzedFace> {
    faces.iter().max_by(|a, b| {
        let area = |f: &AnalyzedFace| f.detection.bbox.width * f.detection.bbox.height;
        area(a).total_cmp(&area(b))
    })
}

fn groups(n: usize, sim: &[Vec<Option<f32>>], t: f32) -> Vec<Vec<usize>> {
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], i: usize) -> usize {
        if p[i] != i {
            let r = find(p, p[i]);
            p[i] = r;
        }
        p[i]
    }
    for i in 0..n {
        for j in i + 1..n {
            if sim[i][j].is_some_and(|s| s >= t) {
                let (a, b) = (find(&mut parent, i), find(&mut parent, j));
                parent[a] = b;
            }
        }
    }
    let mut out: Vec<Vec<usize>> = Vec::new();
    for i in 0..n {
        if sim[i].iter().all(Option::is_none) && n > 1 {
            continue; // no face in this photo
        }
        let r = find(&mut parent, i);
        match out.iter_mut().find(|g| find(&mut parent, g[0]) == r) {
            Some(g) => g.push(i),
            None => out.push(vec![i]),
        }
    }
    out
}

fn main() {
    let args = Args::parse();
    let models = args
        .models
        .clone()
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models"));
    let config = EngineConfig {
        recognizer: match args.recognizer {
            Rec::AurafaceFp16 => Recognizer::AuraFaceFp16,
            Rec::Auraface => Recognizer::AuraFace,
            Rec::Sface => Recognizer::SFace,
        },
        target: match args.ep {
            Ep::Auto => ExecutionTarget::Auto,
            Ep::Cpu => ExecutionTarget::Cpu,
            Ep::Dml => ExecutionTarget::DirectMl,
        },
        ..EngineConfig::new(models)
    };
    let mut engine = OnnxFaceEngine::new(config).expect("engine");
    println!(
        "engine: {:?}{}",
        engine.active_target(),
        engine
            .fallback_reason()
            .map(|r| format!(" (fallback: {r})"))
            .unwrap_or_default()
    );
    let decoder = FastPhotoDecoder::new(|_| None);

    let files = photos(&args.dir);
    let names: Vec<String> = files
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    let mut main_faces: Vec<Option<AnalyzedFace>> = Vec::new();

    println!("\n== detection ==");
    for (path, name) in files.iter().zip(&names) {
        let img = match decoder.decode_path(path) {
            Ok(img) => img,
            Err(e) => {
                println!("{name:>8}: decode failed: {e}");
                main_faces.push(None);
                continue;
            }
        };
        let faces = engine.analyze(&img).expect("analyze");
        let main = largest(&faces).cloned();
        let detail: Vec<String> = faces
            .iter()
            .map(|f| {
                format!(
                    "{:.0}px s={:.2} {:?}",
                    f.detection.bbox.shorter_side(),
                    f.detection.score,
                    f.quality
                )
            })
            .collect();
        println!(
            "{name:>8}: {}x{} faces={} [{}]",
            img.width,
            img.height,
            faces.len(),
            detail.join(", ")
        );
        main_faces.push(main);
    }

    let n = files.len();
    let mut sim = vec![vec![None; n]; n];
    for i in 0..n {
        for j in 0..n {
            if i == j {
                continue;
            }
            if let (Some(a), Some(b)) = (&main_faces[i], &main_faces[j]) {
                sim[i][j] = a.embedding.cosine(&b.embedding).ok();
            }
        }
    }

    println!("\n== similarity of the largest face (cosine) ==");
    print!("{:>8}", "");
    for name in &names {
        print!("{:>7}", name.trim_end_matches(".jpg"));
    }
    println!();
    for i in 0..n {
        print!("{:>8}", names[i].trim_end_matches(".jpg"));
        for j in 0..n {
            match sim[i][j] {
                _ if i == j => print!("{:>7}", "-"),
                Some(s) => print!("{s:>7.2}"),
                None => print!("{:>7}", "·"),
            }
        }
        println!();
    }

    for t in &args.thresholds {
        println!("\n== groups at >= {t:.2} ==");
        for g in groups(n, &sim, *t) {
            let members: Vec<&str> = g
                .iter()
                .map(|&i| names[i].trim_end_matches(".jpg"))
                .collect();
            println!("  [{}]", members.join(", "));
        }
    }
}
