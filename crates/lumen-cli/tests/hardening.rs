//! M5 hardening through the real binary: a library root that is unplugged must
//! never turn photos `missing` or `failed`; they wait and finish once the drive
//! is back or the root is remapped. Needs the deterministic engine.
#![cfg(feature = "test-engine")]

mod common;

use std::fs;

use common::*;

fn process_once(project: &std::path::Path) {
    let args = process_args(project);
    let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
    let out = common::run(&args, &[]);
    assert!(
        out.status.success(),
        "process failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn process_to_fixpoint(project: &std::path::Path) {
    for _ in 0..6 {
        process_once(project);
        if count_status(project, "pending") == 0 {
            return;
        }
    }
    panic!("queue never emptied");
}

fn assert_all_waiting(project: &std::path::Path, total: usize) {
    assert_eq!(count_status(project, "pending"), total, "all stay pending");
    for status in ["missing", "failed", "done", "processing", "unsupported"] {
        assert_eq!(count_status(project, status), 0, "{status}");
    }
}

fn assert_final(project: &std::path::Path) {
    assert_eq!(count_status(project, "done"), PHOTOS);
    assert_eq!(count_status(project, "failed"), 2, "the corrupt photos");
    assert_eq!(count_status(project, "unsupported"), 1, "the heic");
    assert_eq!(count_status(project, "missing"), 0);
}

#[test]
fn an_unplugged_root_keeps_its_photos_pending_and_they_finish_when_it_returns() {
    let fx = fixture();
    let project = prepare(&fx, "unplugged.lumen");
    let total = count_status(&project, "pending");
    assert!(total > PHOTOS);

    let away = fx.path("library-unplugged");
    fs::rename(&fx.library, &away).expect("unplug the drive");
    process_once(&project);
    process_once(&project);
    assert_all_waiting(&project, total);

    fs::rename(&away, &fx.library).expect("plug it back");
    process_to_fixpoint(&project);
    assert_final(&project);
}

#[test]
fn an_unplugged_root_that_is_remapped_resumes_without_a_rescan() {
    let fx = fixture();
    let project = prepare(&fx, "remapped.lumen");
    let total = count_status(&project, "pending");

    let moved = fx.path("library-new-drive");
    fs::rename(&fx.library, &moved).expect("drive letter changed");
    process_once(&project);
    assert_all_waiting(&project, total);

    run_ok(&[
        "root".as_ref(),
        "remap".as_ref(),
        project.as_os_str(),
        "1".as_ref(),
        moved.as_os_str(),
    ]);
    process_to_fixpoint(&project);
    assert_final(&project);
}
