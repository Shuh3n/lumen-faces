//! `lumen export` end to end, including the M4 done-criterion: hard-killing an
//! export at random points, then finishing it, gives exactly the output of an
//! uninterrupted run, and no `.partial` file is left behind. Needs the
//! deterministic engine (feature `test-engine`).
#![cfg(feature = "test-engine")]

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use common::*;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use rusqlite::Connection;

/// Per-stage delay of the export sink (while an item is staged in `.partial`, and
/// between publishing and marking it done), so a run lasts long enough to be killed.
const EXPORT_DELAY_MS: &str = "80";

/// A project that went through `process` and `match`, ready to export.
fn analyzed(fx: &Fixture, name: &str) -> PathBuf {
    let project = prepare(fx, name);
    for _ in 0..8 {
        let args = process_args(&project);
        let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
        let out = common::run(&args, &[]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        if count_status(&project, "pending") == 0 {
            break;
        }
    }
    match_project(&project);
    project
}

fn export_args(project: &Path, out: &Path) -> Vec<std::ffi::OsString> {
    vec![
        "export".into(),
        project.into(),
        "--out".into(),
        out.into(),
        "--folders".into(),
        "--collages".into(),
        "--zips".into(),
        "--event".into(),
        "Camp".into(),
        "--collage-layout".into(),
        "phone".into(),
    ]
}

fn export_to_completion(project: &Path, out: &Path, envs: &[(&str, &str)]) {
    let args = export_args(project, out);
    let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
    let result = common::run(&args, envs);
    assert!(
        result.status.success(),
        "export failed: {:?}\n{}",
        result.status,
        String::from_utf8_lossy(&result.stderr)
    );
}

/// Every file under `dir`: relative `/` path to bytes.
fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for entry in rd.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(base, &path, out);
            } else if let Ok(bytes) = fs::read(&path) {
                let rel = path
                    .strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, bytes);
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

fn has_partial(out: &Path) -> bool {
    let Ok(top) = fs::read_dir(out) else {
        return false;
    };
    top.flatten().any(|d| {
        fs::read_dir(d.path()).is_ok_and(|inner| {
            inner
                .flatten()
                .any(|f| f.file_name().to_string_lossy().ends_with(".partial"))
        })
    })
}

fn db(project: &Path) -> Connection {
    Connection::open(project.join("project.db")).expect("open project.db")
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).expect("count")
}

fn dimensions(jpeg: &[u8]) -> (u32, u32) {
    image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
        .expect("collage is a valid jpeg")
        .dimensions_tuple()
}

trait Dims {
    fn dimensions_tuple(&self) -> (u32, u32);
}

impl Dims for image::DynamicImage {
    fn dimensions_tuple(&self) -> (u32, u32) {
        use image::GenericImageView;
        self.dimensions()
    }
}

#[test]
fn export_writes_folders_collages_and_zips_and_a_second_run_changes_nothing() {
    let fx = fixture();
    let project = analyzed(&fx, "plain.lumen");
    let out = fx.path("out");
    run_ok(&[
        "export".as_ref(),
        project.as_os_str(),
        "--out".as_ref(),
        out.as_os_str(),
        "--folders".as_ref(),
        "--collages".as_ref(),
        "--zips".as_ref(),
    ]);

    let t = tree(&out);
    let people = ["Ana Perez", "Juan Gomez", "Luisa Rey", "Mateo Sol"];
    let in_folders = |k: &String| {
        k.matches('/').count() == 1 && !k.starts_with("Collages/") && !k.starts_with("Zips/")
    };
    let photos = t.keys().filter(|k| in_folders(k)).count();
    assert!(photos >= 10, "expected the matched photos, got {photos}");
    let mut exported_people = 0;
    for name in people {
        if t.keys().any(|k| k.starts_with(&format!("{name}/"))) {
            exported_people += 1;
            assert!(t.contains_key(&format!("Collages/{name}_01.jpg")), "{name}");
            assert!(t.contains_key(&format!("Zips/{name}.zip")), "{name}");
        }
    }
    assert!(
        exported_people >= 2,
        "only {exported_people} people got photos"
    );
    for (name, bytes) in &t {
        if name.starts_with("Collages/") {
            assert_eq!(dimensions(bytes), (3508, 2480), "{name}");
        }
    }
    assert!(!has_partial(&out));
    assert_eq!(
        count(
            &db(&project),
            "SELECT COUNT(*) FROM export_items WHERE status <> 'done'"
        ),
        0
    );

    // Same folder, same options, nothing new: a fresh incremental run that writes nothing.
    run_ok(&[
        "export".as_ref(),
        project.as_os_str(),
        "--out".as_ref(),
        out.as_os_str(),
        "--folders".as_ref(),
        "--collages".as_ref(),
        "--zips".as_ref(),
    ]);
    assert_eq!(tree(&out), t);
    assert_eq!(count(&db(&project), "SELECT COUNT(*) FROM export_runs"), 2);
}

#[test]
fn export_without_flags_makes_folders_only_and_an_unknown_person_is_an_error() {
    let fx = fixture();
    let project = analyzed(&fx, "folders.lumen");
    let out = fx.path("out");
    run_ok(&[
        "export".as_ref(),
        project.as_os_str(),
        "--out".as_ref(),
        out.as_os_str(),
    ]);
    let t = tree(&out);
    assert!(!t.is_empty());
    assert!(
        t.keys()
            .all(|k| !k.starts_with("Collages/") && !k.starts_with("Zips/"))
    );

    let result = common::run(
        &[
            "export".as_ref(),
            project.as_os_str(),
            "--out".as_ref(),
            fx.path("nobody").as_os_str(),
            "--person".as_ref(),
            "Nadie".as_ref(),
        ],
        &[],
    );
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("Nadie"),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn killing_export_at_random_points_converges_to_the_uninterrupted_result() {
    let fx = fixture();
    let baseline_project = analyzed(&fx, "export_base.lumen");
    let baseline_out = fx.path("out_base");
    let timer = Instant::now();
    export_to_completion(&baseline_project, &baseline_out, &[]);
    eprintln!(
        "export chaos: uninterrupted baseline took {:?}",
        timer.elapsed()
    );
    let expected = tree(&baseline_out);
    assert!(
        expected.len() >= 20,
        "fixture too small: {}",
        expected.len()
    );

    let project = analyzed(&fx, "export_chaos.lumen");
    let out = fx.path("out_chaos");
    let mut rng = StdRng::seed_from_u64(0x00E8_9047);
    let (mut kills, mut kills_mid_write, mut iterations) = (0usize, 0usize, 0usize);
    let mut finished_alone = false;
    let stderr_log = fx.path("export_stderr.log");
    while iterations < 50 {
        iterations += 1;
        let mut child = lumen()
            .args(export_args(&project, &out))
            .env("LUMEN_TEST_EXPORT_DELAY_MS", EXPORT_DELAY_MS)
            .stdout(Stdio::null())
            .stderr(fs::File::create(&stderr_log).expect("stderr log"))
            .spawn()
            .expect("spawn");
        let deadline = Duration::from_millis(rng.random_range(150..1200));
        let started = Instant::now();
        if iterations % 2 == 0 {
            // Aim for the instant a file is being written.
            while started.elapsed() < deadline && !has_partial(&out) {
                std::thread::sleep(Duration::from_micros(200));
            }
        } else {
            std::thread::sleep(deadline);
        }
        if let Some(status) = child.try_wait().expect("try_wait") {
            assert!(
                status.success(),
                "run exited with {status:?} on its own: {}",
                fs::read_to_string(&stderr_log).unwrap_or_default()
            );
            finished_alone = true;
            break;
        }
        child.kill().expect("kill");
        let status = child.wait().expect("wait");
        if status.success() {
            finished_alone = true;
            break;
        }
        kills += 1;
        if std::env::var("LUMEN_DEBUG_CHAOS").is_ok() {
            let tmp = tempfile::tempdir().unwrap();
            for name in ["project.db", "project.db-wal", "project.db-shm"] {
                let src = project.join(name);
                if src.exists() {
                    fs::copy(&src, tmp.path().join(name)).unwrap();
                }
            }
            let done = count(
                &db(tmp.path()),
                "SELECT COUNT(*) FROM export_items WHERE status='done'",
            );
            eprintln!(
                "iter {iterations}: deadline {deadline:?} done={done} files={}",
                tree(&out).len()
            );
        }
        if has_partial(&out) {
            kills_mid_write += 1;
        }
        // Whatever is visible under a final name is complete and correct.
        for (name, bytes) in tree(&out) {
            if name.ends_with(".partial") {
                continue;
            }
            assert_eq!(
                expected.get(&name),
                Some(&bytes),
                "{name} is visible but differs from the uninterrupted export"
            );
        }
    }
    assert!(
        finished_alone || kills > 0,
        "the export neither finished nor was ever killed"
    );
    assert!(kills >= 5, "only {kills} kills landed mid-run");
    eprintln!(
        "export chaos: {kills} kills ({kills_mid_write} with a .partial on disk), {iterations} iterations"
    );

    let timer = Instant::now();
    export_to_completion(&project, &out, &[("LUMEN_TEST_EXPORT_DELAY_MS", "0")]);
    eprintln!("export chaos: final resume took {:?}", timer.elapsed());
    assert!(!has_partial(&out), "a .partial file survived the resume");
    let actual = tree(&out);
    assert_eq!(
        actual.keys().collect::<Vec<_>>(),
        expected.keys().collect::<Vec<_>>(),
        "different files than the uninterrupted export"
    );
    for (name, bytes) in &expected {
        if name.starts_with("Collages/") {
            // Collages: same count and dimensions...
            assert_eq!(dimensions(&actual[name]), (1080, 1920), "{name}");
            assert_eq!(dimensions(bytes), (1080, 1920), "{name}");
        }
        // ...and, rendering being deterministic, the same bytes as everything else.
        assert_eq!(&actual[name], bytes, "{name}");
    }

    let conn = db(&project);
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM export_items WHERE status <> 'done'"
        ),
        0,
        "every item ends done"
    );
    assert_eq!(
        count(&conn, "SELECT COUNT(*) FROM export_runs"),
        1 + i64::from(finished_alone),
        "kills resume the same run instead of planning a new one"
    );
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM export_runs WHERE finished_at IS NULL"
        ),
        0
    );
}
