//! Real-photo sanity check: detects faces in every JPEG of a folder, then compares the
//! largest face of each photo with every other one and groups photos by similarity.
//!
//! ```sh
//! cargo run --release -p lumen-engine --example similarity -- --dir testdata/private/inbox
//! cargo run --release -p lumen-engine --example similarity -- --dir testdata/private/inbox --all-faces
//! ```
//!
//! `--export <dir>` then copies every photo into one folder per group (at the first threshold),
//! named `<prefix> A`, `<prefix> B`, ... from the biggest group down: a photo with several
//! people lands in each of their folders. A face seen only once, in a photo that already
//! belongs to another group, opens no folder: its photo goes to the `--unmatched` folder.
//!
//! `--all-faces` compares every good-quality face of every photo instead of only the largest
//! one, so group photos show which of their faces joined which group.
//!
//! Prints only geometry, scores and cosine similarities: never embeddings or pixels.

use std::path::{Path, PathBuf};

use clap::{Parser, ValueEnum};
use lumen_core::face::{AnalyzedFace, FaceQuality};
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
    /// Compare every good-quality face, not only the largest one per photo.
    #[arg(long)]
    all_faces: bool,
    /// Copy the photos into one folder per group under this directory.
    #[arg(long)]
    export: Option<PathBuf>,
    /// Save the aligned 112x112 crop the recognizer sees, one PNG per face (debugging).
    #[arg(long)]
    crops: Option<PathBuf>,
    /// Folder for photos whose extra faces matched no group (`--export`).
    #[arg(long, default_value = "Unmatched")]
    unmatched: String,
    /// Folder name prefix used by `--export`.
    #[arg(long, default_value = "Person")]
    prefix: String,
}

fn letters(mut i: usize) -> String {
    let mut out = Vec::new();
    loop {
        out.push(b'A' + (i % 26) as u8);
        if i < 26 {
            break;
        }
        i = i / 26 - 1;
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

fn export(
    dir: &Path,
    prefix: &str,
    unmatched: &str,
    files: &[PathBuf],
    entries: &[Entry],
    groups: Vec<Vec<usize>>,
) {
    let mut by_photo: Vec<Vec<usize>> = groups
        .into_iter()
        .map(|g| {
            let mut photos: Vec<usize> = g.iter().map(|&i| entries[i].photo).collect();
            photos.sort_unstable();
            photos.dedup();
            photos
        })
        .collect();
    // A face seen in a single photo that also holds someone else's group is a background or
    // unrecognised face, not a new person: the app would leave it unassigned, not open a folder.
    let shared = |photos: &Vec<usize>, all: &[Vec<usize>]| {
        photos.len() == 1 && all.iter().filter(|o| o.contains(&photos[0])).count() > 1
    };
    let mut leftover: Vec<usize> = by_photo
        .iter()
        .filter(|p| shared(p, &by_photo))
        .map(|p| p[0])
        .collect();
    leftover.sort_unstable();
    leftover.dedup();
    let all = by_photo.clone();
    by_photo.retain(|p| !shared(p, &all));
    by_photo.sort_by_key(|photos| (std::cmp::Reverse(photos.len()), photos[0]));

    std::fs::create_dir_all(dir).expect("create export dir");
    println!(
        "
== exported to {} ==",
        dir.display()
    );
    let mut folders: Vec<(String, Vec<usize>)> = by_photo
        .into_iter()
        .enumerate()
        .map(|(k, photos)| (format!("{prefix} {}", letters(k)), photos))
        .collect();
    if !leftover.is_empty() {
        folders.push((unmatched.to_owned(), leftover));
    }
    for (name, photos) in &folders {
        let folder = dir.join(name);
        std::fs::create_dir_all(&folder).expect("create folder");
        for &p in photos {
            let target = folder.join(files[p].file_name().unwrap());
            if !target.exists() && std::fs::hard_link(&files[p], &target).is_err() {
                std::fs::copy(&files[p], &target).expect("copy photo");
            }
        }
        let names: Vec<String> = photos
            .iter()
            .map(|&p| files[p].file_stem().unwrap().to_string_lossy().into_owned())
            .collect();
        println!(
            "  {name:<16} {:>2} photos: {}",
            photos.len(),
            names.join(", ")
        );
    }
}

/// One face of one photo, labelled `<photo><letter>` (letters left to right).
struct Entry {
    label: String,
    photo: usize,
    face: AnalyzedFace,
}

fn horizontal(face: &AnalyzedFace, width: u32) -> &'static str {
    let b = face.detection.bbox;
    let cx = (b.x + b.width / 2.0) / width as f32;
    if cx < 0.36 {
        "left"
    } else if cx > 0.64 {
        "right"
    } else {
        "center"
    }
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
    for (i, row) in sim.iter().enumerate().take(n) {
        for (j, value) in row.iter().enumerate().take(n).skip(i + 1) {
            if value.is_some_and(|s| s >= t) {
                let (a, b) = (find(&mut parent, i), find(&mut parent, j));
                parent[a] = b;
            }
        }
    }
    let mut out: Vec<Vec<usize>> = Vec::new();
    for (i, row) in sim.iter().enumerate().take(n) {
        if row.iter().all(Option::is_none) && n > 1 {
            continue; // nothing to compare (no face)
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
    let stems: Vec<String> = files
        .iter()
        .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    let mut entries: Vec<Entry> = Vec::new();

    println!(
        "
== detection =="
    );
    for (photo, (path, stem)) in files.iter().zip(&stems).enumerate() {
        let img = match decoder.decode_path(path) {
            Ok(img) => img,
            Err(e) => {
                println!("{stem:>6}: decode failed: {e}");
                continue;
            }
        };
        let mut faces = engine.analyze(&img).expect("analyze");
        faces.sort_by(|a, b| a.detection.bbox.x.total_cmp(&b.detection.bbox.x));
        let main = largest(&faces).map(|f| f.detection.bbox.x);
        let mut detail = Vec::new();
        for (k, f) in faces.into_iter().enumerate() {
            let label = format!("{stem}{}", (b'a' + k as u8) as char);
            if let Some(dir) = &args.crops {
                std::fs::create_dir_all(dir).expect("create crops dir");
                lumen_engine::align::align_face(&img, &f.detection.landmarks.0)
                    .save(dir.join(format!("{label}.png")))
                    .expect("save crop");
            }
            detail.push(format!(
                "{label} {} {:.0}px s={:.2} {:?}",
                horizontal(&f, img.width),
                f.detection.bbox.shorter_side(),
                f.detection.score,
                f.quality
            ));
            let keep = if args.all_faces {
                f.quality == FaceQuality::Good
            } else {
                Some(f.detection.bbox.x) == main
            };
            if keep {
                entries.push(Entry {
                    label,
                    photo,
                    face: f,
                });
            }
        }
        println!(
            "{stem:>6}: {}x{} faces={} [{}]",
            img.width,
            img.height,
            detail.len(),
            detail.join(", ")
        );
    }

    let n = entries.len();
    let mut sim = vec![vec![None; n]; n];
    for i in 0..n {
        for j in 0..n {
            // Two faces of the same photo are never the same person.
            if i == j || entries[i].photo == entries[j].photo {
                continue;
            }
            sim[i][j] = entries[i]
                .face
                .embedding
                .cosine(&entries[j].face.embedding)
                .ok();
        }
    }

    if args.all_faces {
        println!(
            "
== best match of each face in another photo =="
        );
        for i in 0..n {
            let best = (0..n)
                .filter_map(|j| sim[i][j].map(|s| (j, s)))
                .max_by(|a, b| a.1.total_cmp(&b.1));
            match best {
                Some((j, s)) => {
                    println!("{:>6} -> {:<6} {s:.2}", entries[i].label, entries[j].label)
                }
                None => println!("{:>6} -> (none)", entries[i].label),
            }
        }
    } else {
        println!(
            "
== similarity of the largest face (cosine) =="
        );
        print!("{:>6}", "");
        for e in &entries {
            print!("{:>7}", e.label);
        }
        println!();
        for (i, (entry, row)) in entries.iter().zip(sim.iter()).enumerate().take(n) {
            print!("{:>6}", entry.label);
            for (j, value) in row.iter().enumerate().take(n) {
                match value {
                    _ if i == j => print!("{:>7}", "-"),
                    Some(s) => print!("{s:>7.2}"),
                    None => print!("{:>7}", "·"),
                }
            }
            println!();
        }
    }

    for t in &args.thresholds {
        println!(
            "
== groups at >= {t:.2} =="
        );
        for g in groups(n, &sim, *t) {
            let members: Vec<&str> = g.iter().map(|&i| entries[i].label.as_str()).collect();
            println!("  [{}]", members.join(", "));
        }
    }

    if let (Some(dir), Some(t)) = (&args.export, args.thresholds.first()) {
        export(
            dir,
            &args.prefix,
            &args.unmatched,
            &files,
            &entries,
            groups(n, &sim, *t),
        );
    }
}
