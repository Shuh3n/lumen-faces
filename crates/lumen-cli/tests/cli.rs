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

    // Enrollment is idempotent by name.
    let again = run_ok(&[
        "enroll".as_ref(),
        p,
        fx.enrollment.as_os_str(),
        "--engine".as_ref(),
        "deterministic".as_ref(),
    ]);
    assert_eq!(again.matches("already enrolled").count(), 4, "{again}");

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
fn opening_a_missing_project_fails_with_a_hint() {
    let fx = fixture();
    let out = run(&["status".as_ref(), fx.path("nope").as_os_str()], &[]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("lumen init"));
}
