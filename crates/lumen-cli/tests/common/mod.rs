//! Shared helpers for the CLI integration tests (feature `test-engine`).
#![allow(dead_code)]

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageEncoder};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use rusqlite::Connection;

pub const PHOTOS: usize = 120;
/// Per-photo delay of the deterministic engine, so a run lasts long enough to be killed.
pub const ENGINE_DELAY_MS: &str = "15";

/// A generated library plus an enrollment folder.
pub struct Fixture {
    pub dir: tempfile::TempDir,
    pub library: PathBuf,
    pub enrollment: PathBuf,
}

impl Fixture {
    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }
}

pub fn jpeg(index: u64) -> Vec<u8> {
    let mut rng = StdRng::seed_from_u64(index);
    let (w, h) = (64u32, 48u32);
    let rgb: Vec<u8> = (0..w * h * 3).map(|_| rng.random()).collect();
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 90)
        .write_image(&rgb, w, h, ExtendedColorType::Rgb8)
        .expect("encode jpeg");
    out
}

/// 120 distinct JPEGs (some in sub-folders), 2 truncated JPEGs, 1 `.heic`
/// placeholder and a text file; plus 4 enrollment folders of 12 library copies each.
pub fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("tempdir");
    let library = dir.path().join("library");
    let enrollment = dir.path().join("enrollment");
    fs::create_dir_all(library.join("day2")).expect("mkdir");
    for i in 0..PHOTOS as u64 {
        let sub = if i % 3 == 0 { "day2/" } else { "" };
        fs::write(library.join(format!("{sub}img_{i:03}.jpg")), jpeg(i)).expect("write");
    }
    for (name, seed) in [("bad_a.jpg", 1000u64), ("day2/bad_b.jpg", 1001)] {
        let full = jpeg(seed);
        fs::write(library.join(name), &full[..full.len() / 3]).expect("write corrupt");
    }
    fs::write(
        library.join("IMG_9999.heic"),
        b"\0\0\0\x18ftypheic placeholder",
    )
    .expect("heic");
    fs::write(library.join("notes.txt"), b"not a photo").expect("txt");

    for (p, name) in [
        "001_Ana_Perez",
        "002_Juan_Gomez",
        "003_Luisa_Rey",
        "004_Mateo_Sol",
    ]
    .iter()
    .enumerate()
    {
        let folder = enrollment.join(name);
        fs::create_dir_all(&folder).expect("mkdir");
        for j in 0..12u64 {
            let src = p as u64 * 12 + j;
            fs::write(folder.join(format!("{j:02}.jpg")), jpeg(src)).expect("enroll image");
        }
    }
    Fixture {
        dir,
        library,
        enrollment,
    }
}

pub fn lumen() -> Command {
    Command::new(env!("CARGO_BIN_EXE_lumen"))
}

/// Runs `lumen <args>` to completion; panics with its output on a non-zero exit.
pub fn run_ok(args: &[&std::ffi::OsStr]) -> String {
    let out = run(args, &[]);
    assert!(
        out.status.success(),
        "lumen {args:?} failed: {:?}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

pub fn run(args: &[&std::ffi::OsStr], envs: &[(&str, &str)]) -> Output {
    lumen()
        .args(args)
        .envs(envs.iter().copied())
        .output()
        .expect("spawn lumen")
}

/// `init`, `root add`, `scan` and `enroll` (deterministic engine) for a new project.
pub fn prepare(fx: &Fixture, name: &str) -> PathBuf {
    let project = fx.path(name);
    let p = project.as_os_str();
    run_ok(&["init".as_ref(), p]);
    run_ok(&["root".as_ref(), "add".as_ref(), p, fx.library.as_os_str()]);
    run_ok(&["scan".as_ref(), p]);
    run_ok(&[
        "enroll".as_ref(),
        p,
        fx.enrollment.as_os_str(),
        "--engine".as_ref(),
        "deterministic".as_ref(),
    ]);
    project
}

pub fn process_args(project: &Path) -> Vec<std::ffi::OsString> {
    vec![
        "process".into(),
        project.into(),
        "--engine".into(),
        "deterministic".into(),
    ]
}

pub fn match_project(project: &Path) -> String {
    run_ok(&[
        "match".as_ref(),
        project.as_os_str(),
        "--t-high".as_ref(),
        "0.8".as_ref(),
        "--t-low".as_ref(),
        "0.2".as_ref(),
        "--margin".as_ref(),
        "0.05".as_ref(),
    ])
}

fn open_db(project: &Path) -> Connection {
    Connection::open(project.join("project.db")).expect("open project.db")
}

pub fn count_status(project: &Path, status: &str) -> usize {
    count_status_in(&open_db(project), status)
}

fn count_status_in(conn: &Connection, status: &str) -> usize {
    conn.query_row(
        "SELECT COUNT(*) FROM photos WHERE status = ?1",
        [status],
        |r| r.get::<_, i64>(0),
    )
    .expect("count") as usize
}

/// Number of photos left in `processing`, read from a COPY of the database files so the
/// crash state (including the WAL) stays untouched for the next `lumen` run.
pub fn in_flight_after_crash(project: &Path) -> usize {
    let tmp = tempfile::tempdir().expect("tempdir");
    for name in ["project.db", "project.db-wal", "project.db-shm"] {
        let src = project.join(name);
        if src.exists() {
            fs::copy(&src, tmp.path().join(name)).expect("copy db file");
        }
    }
    count_status_in(&open_db(tmp.path()), "processing")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Canonical, id-independent text dump of everything the pipeline produced: per content
/// key the status, attempts, last error, every face (box, landmarks, score, quality,
/// embedding bytes, model) in order, its decision with candidates and its history; plus
/// people, enrollment samples and the active model. Floats are compared bit for bit.
pub fn dump(project: &Path) -> String {
    let conn = open_db(project);
    let mut out = String::new();
    let model: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'active_model_id'",
            [],
            |r| r.get(0),
        )
        .ok();
    writeln!(out, "active_model={model:?}").unwrap();

    let mut stmt = conn
        .prepare(
            "SELECT p.name, s.source, s.embedding, s.model_id FROM enrollment_samples s
             JOIN people p ON p.id = s.person_id ORDER BY s.id",
        )
        .unwrap();
    for row in stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Vec<u8>>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .unwrap()
    {
        let (name, source, emb, model) = row.unwrap();
        writeln!(out, "sample {name} {source} {model} {}", hex(&emb)).unwrap();
    }

    let mut photos = conn
        .prepare(
            "SELECT id, content_key, status, attempts, last_error FROM photos ORDER BY content_key",
        )
        .unwrap();
    let rows: Vec<_> = photos
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<String>>(4)?,
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for (id, key, status, attempts, error) in rows {
        writeln!(
            out,
            "photo {} {status} attempts={attempts} error={error:?}",
            hex(&key)
        )
        .unwrap();
        let mut faces = conn
            .prepare(
                "SELECT id, bbox_x, bbox_y, bbox_w, bbox_h, landmarks, det_score, quality, embedding, model_id
                 FROM faces WHERE photo_id = ?1 ORDER BY id",
            )
            .unwrap();
        let face_rows: Vec<_> = faces
            .query_map([id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    [
                        r.get::<_, f64>(1)?,
                        r.get::<_, f64>(2)?,
                        r.get::<_, f64>(3)?,
                        r.get::<_, f64>(4)?,
                        r.get::<_, f64>(6)?,
                    ],
                    r.get::<_, Vec<u8>>(5)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, Vec<u8>>(8)?,
                    r.get::<_, String>(9)?,
                ))
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        for (idx, (face_id, nums, landmarks, quality, emb, model)) in
            face_rows.into_iter().enumerate()
        {
            let bits: Vec<_> = nums
                .iter()
                .map(|n| format!("{:016x}", n.to_bits()))
                .collect();
            writeln!(
                out,
                " face{idx} {} lm={} {quality} {model} {}",
                bits.join(","),
                hex(&landmarks),
                hex(&emb)
            )
            .unwrap();
            let assignment: Option<(String, Option<String>, Option<f64>)> = conn
                .query_row(
                    "SELECT a.source, p.name, a.score FROM assignments a
                     LEFT JOIN people p ON p.id = a.person_id WHERE a.face_id = ?1",
                    [face_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .ok();
            if let Some((source, person, score)) = assignment {
                writeln!(
                    out,
                    "  decision {source} {person:?} {:?}",
                    score.map(f64::to_bits)
                )
                .unwrap();
            }
            let mut cands = conn
                .prepare(
                    "SELECT c.rank, p.name, c.score FROM assignment_candidates c
                     JOIN people p ON p.id = c.person_id WHERE c.face_id = ?1 ORDER BY c.rank",
                )
                .unwrap();
            for c in cands
                .query_map([face_id], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, f64>(2)?,
                    ))
                })
                .unwrap()
            {
                let (rank, name, score) = c.unwrap();
                writeln!(out, "  candidate {rank} {name} {:016x}", score.to_bits()).unwrap();
            }
            let mut hist = conn
                .prepare(
                    "SELECT old_source, new_source FROM assignment_history WHERE face_id = ?1 ORDER BY id",
                )
                .unwrap();
            for h in hist
                .query_map([face_id], |r| {
                    Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?))
                })
                .unwrap()
            {
                writeln!(out, "  history {:?}", h.unwrap()).unwrap();
            }
        }
    }
    out
}

/// Asserts two dumps are equal, pointing at the first differing line.
pub fn assert_same_dump(expected: &str, actual: &str, what: &str) {
    if expected == actual {
        return;
    }
    let (e, a): (Vec<_>, Vec<_>) = (expected.lines().collect(), actual.lines().collect());
    let at = e
        .iter()
        .zip(&a)
        .position(|(x, y)| x != y)
        .unwrap_or(e.len().min(a.len()));
    panic!(
        "{what}: dumps differ at line {at}\n  expected: {:?}\n  actual:   {:?}\n(expected {} lines, actual {})",
        e.get(at),
        a.get(at),
        e.len(),
        a.len()
    );
}

pub fn null_stdio() -> Stdio {
    Stdio::null()
}
