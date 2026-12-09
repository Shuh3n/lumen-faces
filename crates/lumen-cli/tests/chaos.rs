//! Chaos test: hard-killing `lumen process` at random points must converge to exactly
//! the result of an uninterrupted run. Needs the deterministic engine (feature `test-engine`).
//!
//! Exactness argument. A photo's `attempts` only change when a failure is *committed*
//! (`Processing -> Pending/Failed`); recovery after a crash keeps them. So whether a
//! corrupt photo's failures happened in killed or in finished runs, each one is counted
//! exactly once, and after the same number of committed failures (3) it ends `Failed`
//! with attempts = 3 in both projects. Because a run walks the queue only once, a corrupt
//! photo fails at most once per run; both projects therefore keep running `process`
//! (the baseline too) until nothing is `pending` anymore, and the final states must match
//! bit for bit, `attempts` included: no exception is needed.
#![cfg(feature = "test-engine")]

mod common;

use std::time::Duration;

use common::*;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

fn expect_final_counts(project: &std::path::Path) {
    assert_eq!(count_status(project, "done"), PHOTOS, "done");
    assert_eq!(
        count_status(project, "failed"),
        2,
        "corrupt photos end failed"
    );
    assert_eq!(
        count_status(project, "unsupported"),
        1,
        "heic is unsupported"
    );
    assert_eq!(
        count_status(project, "pending") + count_status(project, "processing"),
        0
    );
}

/// Plain `process` runs until the queue has no pending photo (corrupt photos need 3).
fn process_to_fixpoint(project: &std::path::Path, extra_env: &[(&str, &str)]) -> usize {
    for run_no in 1..=8 {
        let args = process_args(project);
        let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
        let out = common::run(&args, extra_env);
        assert!(
            out.status.success(),
            "process run {run_no} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        if count_status(project, "pending") == 0 {
            return run_no;
        }
    }
    panic!("queue never emptied");
}

fn baseline(fx: &Fixture) -> String {
    let project = prepare(fx, "baseline.lumen");
    let runs = process_to_fixpoint(&project, &[]);
    assert_eq!(runs, 3, "corrupt photos need exactly 3 uninterrupted runs");
    match_project(&project);
    expect_final_counts(&project);
    dump(&project)
}

#[test]
fn killing_process_at_random_points_converges_to_the_uninterrupted_result() {
    let fx = fixture();
    let expected = baseline(&fx);
    assert!(
        expected.contains("decision auto"),
        "fixture must exercise auto matches"
    );
    assert!(
        expected.contains("decision review"),
        "fixture must exercise review"
    );
    assert!(
        expected.contains("decision unknown"),
        "fixture must exercise unknown"
    );

    let project = prepare(&fx, "chaos.lumen");
    let mut rng = StdRng::seed_from_u64(0x00C4_A05E);
    let (mut kills, mut kills_with_in_flight, mut iterations) = (0usize, 0usize, 0usize);
    let mut finished_alone = false;
    while iterations < 60 {
        iterations += 1;
        let mut child = lumen()
            .args(process_args(&project))
            .env("LUMEN_TEST_ENGINE_DELAY_MS", ENGINE_DELAY_MS)
            .stdout(null_stdio())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("spawn");
        std::thread::sleep(Duration::from_millis(rng.random_range(20..400)));
        if let Some(status) = child.try_wait().expect("try_wait") {
            assert!(status.success(), "run exited with {status:?} on its own");
            finished_alone = true;
            break;
        }
        child.kill().expect("kill");
        let status = child.wait().expect("wait");
        if status.success() {
            finished_alone = true; // it finished in the instant before the kill
            break;
        }
        kills += 1;
        if in_flight_after_crash(&project) > 0 {
            kills_with_in_flight += 1;
        }
    }
    assert!(
        finished_alone,
        "no run completed within 60 iterations ({kills} kills)"
    );
    assert!(kills >= 5, "only {kills} kills landed mid-run");
    assert!(
        kills_with_in_flight >= 1,
        "no kill left a photo in `processing`"
    );
    eprintln!(
        "chaos: {kills} kills ({kills_with_in_flight} with photos in flight), {iterations} iterations"
    );

    process_to_fixpoint(&project, &[]);
    match_project(&project);
    expect_final_counts(&project);
    assert_same_dump(&expected, &dump(&project), "chaos vs uninterrupted");
}

#[test]
fn graceful_stop_leaves_nothing_in_processing_and_resuming_matches_the_baseline() {
    let fx = fixture();
    let expected = baseline(&fx);

    let project = prepare(&fx, "stopped.lumen");
    let mut args = process_args(&project);
    args.extend(["--stop-after".into(), "10".into()]);
    let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
    let out = common::run(&args, &[("LUMEN_TEST_ENGINE_DELAY_MS", "5")]);
    assert_eq!(
        out.status.code(),
        Some(130),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        count_status(&project, "processing"),
        0,
        "nothing stuck in flight"
    );
    assert!(
        count_status(&project, "pending") > 0,
        "the run really stopped early"
    );
    assert!(count_status(&project, "done") >= 10);

    process_to_fixpoint(&project, &[]);
    match_project(&project);
    assert_same_dump(
        &expected,
        &dump(&project),
        "stopped+resumed vs uninterrupted",
    );
}
