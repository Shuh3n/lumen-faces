use super::*;
use crate::photo::PhotoStatus;
use crate::testing::{FakeDecoder, FakeEngine, FakeStore, RecordingSink};
use std::time::Instant;

fn cfg() -> RunConfig {
    RunConfig {
        decode_threads: 3,
        channel_capacity: 2,
        claim_batch: 2,
        ..RunConfig::default()
    }
}

fn run_fast(store: &FakeStore, decoder: &FakeDecoder, sink: &RecordingSink) -> StatusCounts {
    let mut engine = FakeEngine::new();
    Runner::run(
        store,
        decoder,
        &mut engine,
        sink,
        &RunControl::new(),
        &cfg(),
    )
    .expect("run")
}

fn wait_until(what: &str, cond: impl Fn() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "timed out waiting for {what}"
        );
        thread::sleep(Duration::from_millis(2));
    }
}

fn done_events(sink: &RecordingSink) -> usize {
    sink.events()
        .iter()
        .filter(|e| matches!(e, ProgressEvent::PhotoDone { .. }))
        .count()
}

#[test]
fn processes_all_pending_photos_to_done() {
    let store = FakeStore::new();
    store.add_photos(25);
    let sink = RecordingSink::new();
    let counts = run_fast(&store, &FakeDecoder::new(), &sink);
    assert_eq!(
        counts,
        StatusCounts {
            done: 25,
            ..Default::default()
        }
    );
    assert_eq!(store.faces().len(), 25);
    assert_eq!(done_events(&sink), 25);
    let events = sink.events();
    assert_eq!(events.first(), Some(&ProgressEvent::Started { total: 25 }));
    assert!(matches!(
        events.last(),
        Some(ProgressEvent::Finished { .. })
    ));
}

#[test]
fn not_found_becomes_missing_and_unsupported_is_recorded() {
    let store = FakeStore::new();
    let ids = store.add_photos(3);
    let decoder = FakeDecoder::new()
        .not_found("p001.jpg")
        .unsupported("p002.jpg");
    let counts = run_fast(&store, &decoder, &RecordingSink::new());
    assert_eq!(
        counts,
        StatusCounts {
            done: 1,
            missing: 1,
            unsupported: 1,
            ..Default::default()
        }
    );
    assert_eq!(store.photo(ids[1]).status, PhotoStatus::Missing);
    assert_eq!(store.photo(ids[2]).status, PhotoStatus::Unsupported);
}

#[test]
fn corrupt_photo_fails_three_times_across_three_runs() {
    let store = FakeStore::new();
    let ids = store.add_photos(2);
    let decoder = FakeDecoder::new().corrupt("p000.jpg");
    for expected in [
        (PhotoStatus::Pending, 1),
        (PhotoStatus::Pending, 2),
        (PhotoStatus::Failed, 3),
    ] {
        run_fast(&store, &decoder, &RecordingSink::new());
        let p = store.photo(ids[0]);
        assert_eq!((p.status, p.attempts), expected);
        assert!(p.last_error.is_some());
    }
    // Failed is terminal: a fourth run leaves it alone.
    run_fast(&store, &decoder, &RecordingSink::new());
    assert_eq!(store.photo(ids[0]).attempts, 3);
    assert_eq!(store.photo(ids[1]).status, PhotoStatus::Done);
}

#[test]
fn engine_failure_counts_as_an_attempt() {
    let store = FakeStore::new();
    let ids = store.add_photos(1);
    let sink = RecordingSink::new();
    let mut engine = FakeEngine::new().device_lost_on("p000.jpg");
    Runner::run(
        &store,
        &FakeDecoder::new(),
        &mut engine,
        &sink,
        &RunControl::new(),
        &cfg(),
    )
    .expect("run");
    let p = store.photo(ids[0]);
    assert_eq!((p.status, p.attempts), (PhotoStatus::Pending, 1));
    assert!(sink.any(|e| matches!(e, ProgressEvent::EngineFallback { .. })));
    assert!(sink.any(|e| matches!(e, ProgressEvent::PhotoFailed { .. })));
}

fn run_with(store: &FakeStore, engine: &mut FakeEngine, sink: &RecordingSink) {
    Runner::run(
        store,
        &FakeDecoder::new(),
        engine,
        sink,
        &RunControl::new(),
        &cfg(),
    )
    .expect("run");
}

#[test]
fn device_lost_once_is_recovered_and_the_photo_still_completes() {
    let store = FakeStore::new();
    let ids = store.add_photos(3);
    let sink = RecordingSink::new();
    let mut engine = FakeEngine::new()
        .device_lost_once_on("p001.jpg")
        .recoverable();
    run_with(&store, &mut engine, &sink);
    let p = store.photo(ids[1]);
    assert_eq!((p.status, p.attempts), (PhotoStatus::Done, 0));
    assert_eq!(store.counts().expect("counts").done, 3);
    assert_eq!(engine.recoveries(), 1);
    assert!(sink.any(|e| matches!(e, ProgressEvent::EngineFallback { .. })));
    assert!(!sink.any(|e| matches!(e, ProgressEvent::PhotoFailed { .. })));
}

#[test]
fn failed_recovery_fails_the_photo_as_an_attempt() {
    let store = FakeStore::new();
    let ids = store.add_photos(2);
    let sink = RecordingSink::new();
    // Not recoverable: `recover` returns an error.
    let mut engine = FakeEngine::new().device_lost_once_on("p000.jpg");
    run_with(&store, &mut engine, &sink);
    let p = store.photo(ids[0]);
    assert_eq!((p.status, p.attempts), (PhotoStatus::Pending, 1));
    assert_eq!(store.photo(ids[1]).status, PhotoStatus::Done);
    assert!(sink.any(|e| matches!(e, ProgressEvent::EngineFallback { .. })));
    assert!(sink.any(|e| matches!(e, ProgressEvent::PhotoFailed { .. })));
}

#[test]
fn a_photo_is_retried_only_once_after_recovery() {
    let store = FakeStore::new();
    let ids = store.add_photos(1);
    let sink = RecordingSink::new();
    // Recovery succeeds but the device keeps getting lost for this photo.
    let mut engine = FakeEngine::new().device_lost_on("p000.jpg").recoverable();
    run_with(&store, &mut engine, &sink);
    let p = store.photo(ids[0]);
    assert_eq!((p.status, p.attempts), (PhotoStatus::Pending, 1));
    assert_eq!(engine.recoveries(), 1, "one recovery, one retry, then fail");
    assert!(sink.any(|e| matches!(e, ProgressEvent::PhotoFailed { .. })));
}

#[test]
fn engines_cannot_recover_by_default() {
    struct Bare;
    impl FaceEngine for Bare {
        fn analyze(
            &mut self,
            _image: &DecodedImage,
        ) -> Result<Vec<crate::face::AnalyzedFace>, EngineError> {
            Ok(Vec::new())
        }
        fn model_id(&self) -> &str {
            "bare"
        }
    }
    assert!(matches!(
        Bare.recover("device removed"),
        Err(EngineError::Other(_))
    ));
}

#[test]
fn in_flight_photos_are_recovered_on_start_and_processed() {
    let store = FakeStore::new();
    let ids = store.add_photos(4);
    store.force_status(ids[0], PhotoStatus::Processing);
    store.force_status(ids[1], PhotoStatus::Processing);
    let counts = run_fast(&store, &FakeDecoder::new(), &RecordingSink::new());
    assert_eq!(
        counts,
        StatusCounts {
            done: 4,
            ..Default::default()
        }
    );
    assert_eq!(
        store.photo(ids[0]).attempts,
        0,
        "recovery must not count as an attempt"
    );
}

#[test]
fn pause_stops_new_claims_until_resume() {
    let store = FakeStore::new();
    store.add_photos(30);
    let sink = RecordingSink::new();
    let decoder = FakeDecoder::new();
    let control = RunControl::new();
    let config = RunConfig {
        decode_threads: 2,
        channel_capacity: 2,
        claim_batch: 1,
        ..RunConfig::default()
    };

    thread::scope(|s| {
        let handle = s.spawn(|| {
            let mut engine = FakeEngine::new().slow(Duration::from_millis(8));
            Runner::run(&store, &decoder, &mut engine, &sink, &control, &config).expect("run")
        });
        wait_until("first photo", || done_events(&sink) >= 1);
        control.pause();
        wait_until("paused event", || sink.any(|e| *e == ProgressEvent::Paused));
        thread::sleep(Duration::from_millis(80)); // let in-flight photos finish
        let claimed = store.claimed_total();
        let done = done_events(&sink);
        thread::sleep(Duration::from_millis(120));
        assert_eq!(store.claimed_total(), claimed, "no claims while paused");
        assert_eq!(
            done_events(&sink),
            done,
            "nothing new completes while paused"
        );
        assert!(claimed < 30);
        assert_eq!(
            store.counts().expect("counts").processing,
            0,
            "in-flight finished"
        );

        control.resume();
        let counts = handle.join().expect("runner thread");
        assert_eq!(counts.done, 30);
    });
    assert!(sink.any(|e| *e == ProgressEvent::Resumed));
}

#[test]
fn stop_drains_and_leaves_remaining_pending() {
    let store = FakeStore::new();
    store.add_photos(30);
    let sink = RecordingSink::new();
    let decoder = FakeDecoder::new();
    let control = RunControl::new();

    let counts = thread::scope(|s| {
        let handle = s.spawn(|| {
            let mut engine = FakeEngine::new().slow(Duration::from_millis(8));
            Runner::run(&store, &decoder, &mut engine, &sink, &control, &cfg()).expect("run")
        });
        wait_until("some progress", || done_events(&sink) >= 3);
        control.stop();
        handle.join().expect("runner thread")
    });

    assert_eq!(counts.processing, 0, "nothing stuck in flight");
    assert!(counts.pending > 0 && counts.done >= 3);
    assert_eq!(counts.done + counts.pending, 30, "nothing lost");

    let counts = run_fast(&store, &decoder, &RecordingSink::new());
    assert_eq!(counts.done, 30);
}

#[test]
fn interrupted_then_resumed_run_equals_uninterrupted_run() {
    let decoder = FakeDecoder::new()
        .not_found("p005.jpg")
        .unsupported("p017.jpg");

    let straight = FakeStore::new();
    straight.add_photos(40);
    run_fast(&straight, &decoder, &RecordingSink::new());

    let interrupted = FakeStore::new();
    interrupted.add_photos(40);
    let sink = RecordingSink::new();
    let control = RunControl::new();
    thread::scope(|s| {
        let handle = s.spawn(|| {
            let mut engine = FakeEngine::new().slow(Duration::from_millis(3));
            Runner::run(&interrupted, &decoder, &mut engine, &sink, &control, &cfg()).expect("run")
        });
        wait_until("some progress", || done_events(&sink) >= 5);
        control.stop();
        handle.join().expect("runner thread");
    });
    run_fast(&interrupted, &decoder, &RecordingSink::new());

    assert_eq!(straight.snapshot(), interrupted.snapshot());
}

#[test]
fn already_stopped_control_claims_nothing() {
    let store = FakeStore::new();
    store.add_photos(5);
    let control = RunControl::new();
    control.stop();
    let mut engine = FakeEngine::new();
    let counts = Runner::run(
        &store,
        &FakeDecoder::new(),
        &mut engine,
        &RecordingSink::new(),
        &control,
        &cfg(),
    )
    .expect("run");
    assert_eq!(counts.pending, 5);
    assert_eq!(store.claimed_total(), 0);
}

#[test]
fn run_control_state_machine() {
    let c = RunControl::new();
    assert_eq!(c.state(), RunState::Running);
    c.pause();
    assert_eq!(c.state(), RunState::Paused);
    c.resume();
    assert_eq!(c.state(), RunState::Running);
    c.clone().stop();
    assert_eq!(c.state(), RunState::Stopping);
    c.resume();
    c.pause();
    assert_eq!(c.state(), RunState::Stopping, "stop is terminal");
}

// ------------------------------------------------------------ M5: hardening

use crate::testing::Gate;

fn watchdog_cfg(timeout_ms: u64) -> RunConfig {
    RunConfig {
        photo_timeout: Some(Duration::from_millis(timeout_ms)),
        ..cfg()
    }
}

#[test]
fn a_hung_engine_times_out_the_photo_halts_cleanly_and_a_new_run_finishes() {
    let store = FakeStore::new();
    let ids = store.add_photos(6);
    let gate = Gate::new();
    let sink = RecordingSink::new();
    let config = watchdog_cfg(40);

    let counts = thread::scope(|s| {
        let handle = s.spawn(|| {
            let mut engine = FakeEngine::new().hang_on("p001.jpg", &gate);
            Runner::run(
                &store,
                &FakeDecoder::new(),
                &mut engine,
                &sink,
                &RunControl::new(),
                &config,
            )
            .expect("run")
        });
        wait_until("engine_stuck watchdog event", || {
            sink.any(|e| {
                matches!(
                    e,
                    ProgressEvent::WatchdogFired {
                        engine_stuck: true,
                        ..
                    }
                )
            })
        });
        // The native call never returns on its own; the test frees it so the
        // run thread can end (a real host abandons the thread instead).
        gate.open();
        handle.join().expect("runner thread")
    });

    let hung = store.photo(ids[1]);
    assert_eq!(
        (hung.status, hung.attempts),
        (PhotoStatus::Pending, 1),
        "timeout counts as an attempt"
    );
    assert_eq!(hung.last_error.as_deref(), Some("timed out"));
    assert_eq!(counts.processing, 0, "claimed photos were handed back");
    assert_eq!(counts.failed, 0);
    // Parallel decoding may hand the engine p001 before p000, so how many finished before the
    // hang is not fixed; what must hold is that nothing is lost: every photo is done or pending.
    assert!(counts.pending >= 1, "the hung photo is back to pending");
    assert_eq!(counts.done + counts.pending, 6);
    assert!(sink.any(|e| matches!(
        e,
        ProgressEvent::WatchdogFired { photo, .. } if *photo == ids[1]
    )));

    // The host rebuilds the engine and runs again: everything completes.
    let counts = run_fast(&store, &FakeDecoder::new(), &RecordingSink::new());
    assert_eq!(counts.done, 6);
    assert_eq!(store.photo(ids[1]).attempts, 1, "no extra attempt charged");
}

#[test]
fn a_slow_call_that_returns_in_the_grace_period_fails_only_its_photo() {
    let store = FakeStore::new();
    let ids = store.add_photos(5);
    let gate = Gate::new();
    let sink = RecordingSink::new();
    let config = watchdog_cfg(150);

    let counts = thread::scope(|s| {
        let handle = s.spawn(|| {
            let mut engine = FakeEngine::new().hang_on("p002.jpg", &gate);
            Runner::run(
                &store,
                &FakeDecoder::new(),
                &mut engine,
                &sink,
                &RunControl::new(),
                &config,
            )
            .expect("run")
        });
        // Decoding is parallel, so the hung photo is not necessarily the second one: wait for
        // the call itself to start, not for another photo to finish.
        wait_until("the hung call to start", || gate.entered() >= 1);
        // Past the first timeout (150 ms), inside the grace period (300 ms).
        thread::sleep(Duration::from_millis(220));
        gate.open();
        handle.join().expect("runner thread")
    });

    assert!(sink.any(|e| matches!(
        e,
        ProgressEvent::WatchdogFired {
            engine_stuck: false,
            ..
        }
    )));
    let slow = store.photo(ids[2]);
    assert_eq!((slow.status, slow.attempts), (PhotoStatus::Pending, 1));
    assert_eq!(slow.last_error.as_deref(), Some("timed out"));
    assert_eq!(counts.done, 4, "the run carried on with the other photos");
    assert_eq!(counts.processing, 0);
}

#[test]
fn a_disabled_watchdog_never_fires() {
    let store = FakeStore::new();
    store.add_photos(3);
    let sink = RecordingSink::new();
    let config = RunConfig {
        photo_timeout: None,
        ..cfg()
    };
    let mut engine = FakeEngine::new().slow(Duration::from_millis(20));
    let counts = Runner::run(
        &store,
        &FakeDecoder::new(),
        &mut engine,
        &sink,
        &RunControl::new(),
        &config,
    )
    .expect("run");
    assert_eq!(counts.done, 3);
    assert!(!sink.any(|e| matches!(e, ProgressEvent::WatchdogFired { .. })));
}

#[test]
fn photos_of_an_unplugged_root_stay_pending_not_missing_and_resume_later() {
    let store = FakeStore::new();
    let ids = store.add_photos(4);
    let sink = RecordingSink::new();
    let unplugged = FakeDecoder::new()
        .root_unavailable("p001.jpg")
        .root_unavailable("p002.jpg");
    let counts = run_fast(&store, &unplugged, &sink);
    assert_eq!(
        counts,
        StatusCounts {
            done: 2,
            pending: 2,
            ..Default::default()
        },
        "nothing is flagged missing or failed"
    );
    for id in [ids[1], ids[2]] {
        let p = store.photo(id);
        assert_eq!((p.status, p.attempts), (PhotoStatus::Pending, 0));
    }
    let announced = sink
        .events()
        .iter()
        .filter(|e| matches!(e, ProgressEvent::RootUnavailable { .. }))
        .count();
    assert_eq!(announced, 1, "announced once per root, not once per photo");
    assert!(!sink.any(|e| matches!(e, ProgressEvent::PhotoFailed { .. })));

    // The drive comes back: the same queue finishes without a rescan.
    let counts = run_fast(&store, &FakeDecoder::new(), &RecordingSink::new());
    assert_eq!(counts.done, 4);
}

// ------------------------------------------------------- decode watchdog

fn counts_of(store: &FakeStore) -> StatusCounts {
    store.counts().expect("counts")
}

#[test]
fn a_decode_that_blocks_fails_only_that_photo_and_the_pipeline_goes_on() {
    let store = FakeStore::new();
    let ids = store.add_photos(6);
    let gate = Gate::new();
    let sink = RecordingSink::new();
    let config = watchdog_cfg(40);
    let decoder = FakeDecoder::new().hang_on("p001.jpg", &gate);

    let counts = thread::scope(|s| {
        let handle = s.spawn(|| {
            let mut engine = FakeEngine::new();
            Runner::run(
                &store,
                &decoder,
                &mut engine,
                &sink,
                &RunControl::new(),
                &config,
            )
            .expect("run")
        });
        // The other five photos finish while the decode is still blocked.
        wait_until("the other photos", || counts_of(&store).done == 5);
        wait_until("the watchdog", || {
            sink.any(
                |e| matches!(e, ProgressEvent::WatchdogFired { photo, .. } if *photo == ids[1]),
            )
        });
        gate.open(); // lets the blocked call (and so the run) end
        handle.join().expect("runner thread")
    });

    let hung = store.photo(ids[1]);
    assert_eq!((hung.status, hung.attempts), (PhotoStatus::Pending, 1));
    assert_eq!(hung.last_error.as_deref(), Some("timed out"));
    assert_eq!((counts.done, counts.failed, counts.processing), (5, 0, 0));
    assert!(!sink.any(|e| matches!(
        e,
        ProgressEvent::WatchdogFired {
            engine_stuck: true,
            ..
        }
    )));
}

#[test]
fn a_decode_that_blocks_on_a_dead_drive_leaves_its_photos_pending() {
    let store = FakeStore::new();
    let ids = store.add_photos(6);
    let gate = Gate::new();
    let sink = RecordingSink::new();
    let config = watchdog_cfg(40);
    let decoder = FakeDecoder::new()
        .hang_on("p001.jpg", &gate)
        .with_root_gone();

    let counts = thread::scope(|s| {
        let handle = s.spawn(|| {
            let mut engine = FakeEngine::new();
            Runner::run(
                &store,
                &decoder,
                &mut engine,
                &sink,
                &RunControl::new(),
                &config,
            )
            .expect("run")
        });
        wait_until("the drive to be reported", || {
            sink.any(|e| matches!(e, ProgressEvent::RootUnavailable { .. }))
        });
        wait_until("nothing in flight", || counts_of(&store).processing == 0);
        gate.open();
        handle.join().expect("runner thread")
    });

    let hung = store.photo(ids[1]);
    assert_eq!((hung.status, hung.attempts), (PhotoStatus::Pending, 0));
    assert_eq!((counts.failed, counts.processing), (0, 0));
    assert_eq!(counts.done + counts.pending, 6);
    let announced = sink
        .events()
        .iter()
        .filter(|e| matches!(e, ProgressEvent::RootUnavailable { .. }))
        .count();
    assert_eq!(announced, 1, "once per root");
}

#[test]
fn a_dead_drive_costs_one_wait_not_one_per_photo() {
    let store = FakeStore::new();
    store.add_photos(40);
    let gate = Gate::new();
    // Every photo would block, but once the drive is known to be gone the rest are
    // handed back without a decode attempt.
    let mut decoder = FakeDecoder::new().with_root_gone();
    for i in 0..40 {
        decoder = decoder.hang_on(&format!("p{i:03}.jpg"), &gate);
    }
    let sink = RecordingSink::new();
    let config = RunConfig {
        decode_threads: 2,
        ..watchdog_cfg(60)
    };
    let started = Instant::now();
    let counts = thread::scope(|s| {
        let handle = s.spawn(|| {
            let mut engine = FakeEngine::new();
            Runner::run(
                &store,
                &decoder,
                &mut engine,
                &sink,
                &RunControl::new(),
                &config,
            )
            .expect("run")
        });
        wait_until("everything handed back", || {
            let c = counts_of(&store);
            store.claimed_total() == 40 && c.processing == 0 && c.pending == 40
        });
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "waited once per decode worker, not once per photo"
        );
        gate.open();
        handle.join().expect("runner thread")
    });
    assert_eq!((counts.pending, counts.failed, counts.done), (40, 0, 0));
}
