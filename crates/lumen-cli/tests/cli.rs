//! End-to-end checks of the simpler commands with the deterministic engine.
#![cfg(feature = "test-engine")]

mod common;

use common::*;

#[test]
fn commands_report_the_state_of_the_project() {
    let fx = fixture();
    let project = prepare(&fx, "p.lumen");
    let p = project.as_os_str();

    let roots = run_ok(&["root".as_ref(), "list".as_ref(), p]);
    assert!(roots.contains("library"), "{roots}");

    // Enrollment is idempotent by folder id and file content: nothing new, nobody duplicated.
    let again = run_ok(&[
        "enroll".as_ref(),
        p,
        fx.enrollment.as_os_str(),
        "--engine".as_ref(),
        "deterministic".as_ref(),
    ]);
    assert_eq!(again.matches("up to date").count(), 4, "{again}");
    assert!(again.contains("Enrolled 0 new people"), "{again}");

    let status = run_ok(&["status".as_ref(), p]);
    assert!(status.contains("Photos: 123"), "{status}");
    assert!(status.contains("pending      123"), "{status}");
    assert!(status.contains("People: 4"), "{status}");
    assert!(status.contains("deterministic-v1"), "{status}");

    let mut args = process_args(&project);
    let args: Vec<&std::ffi::OsStr> = args.iter_mut().map(|a| a.as_os_str()).collect();
    for _ in 0..3 {
        run_ok(&args);
    }
    let summary = match_project(&project);
    assert!(summary.contains("Matched faces:"), "{summary}");

    let people = run_ok(&["people".as_ref(), p]);
    assert!(
        people.contains("Ana Perez") && people.contains("Mateo Sol"),
        "{people}"
    );
    let status = run_ok(&["status".as_ref(), p]);
    assert!(status.contains("done         120"), "{status}");
    assert!(status.contains("failed       2"), "{status}");
}

#[test]
fn picking_the_enrollment_folder_again_adds_new_photos_to_the_same_people() {
    let fx = fixture();
    let project = prepare(&fx, "p.lumen");
    let p = project.as_os_str();
    let ana = fx.enrollment.join("001_Ana_Perez");
    for j in 12..24u64 {
        std::fs::write(ana.join(format!("{j:02}.jpg")), jpeg(900 + j)).expect("new photo");
    }
    let again = run_ok(&[
        "enroll".as_ref(),
        p,
        fx.enrollment.as_os_str(),
        "--engine".as_ref(),
        "deterministic".as_ref(),
    ]);
    assert!(again.contains("Enrolled 0 new people"), "{again}");
    assert!(
        again.contains("already enrolled"),
        "the first photos are recognized by content: {again}"
    );
    let status = run_ok(&["status".as_ref(), p]);
    assert!(
        status.contains("People: 4"),
        "no duplicate person: {status}"
    );
}

#[test]
fn opening_a_missing_project_fails_with_a_hint() {
    let fx = fixture();
    let out = run(&["status".as_ref(), fx.path("nope").as_os_str()], &[]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("lumen init"));
}
