//! `lumen process`: run the resumable pipeline over every pending photo.

use std::collections::HashMap;
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use lumen_core::ports::FaceEngine;
use lumen_core::processing::{RunConfig, RunControl, RunState, Runner};
use lumen_engine::FastPhotoDecoder;
use lumen_store::SqliteStore;

use super::open_project;
use crate::cli::ProcessArgs;
use crate::engine::{build_engine, default_decode_threads};
use crate::progress::ConsoleSink;

/// Exit code when the run was stopped before the queue was empty.
pub(super) const EXIT_INTERRUPTED: u8 = 130;
const BACKUP_INTERVAL: Duration = Duration::from_secs(10 * 60);

/// First Ctrl+C asks the runner to drain; the second exits at once (safe: the
/// database is crash-consistent, which is what the chaos test proves).
pub(super) fn install_ctrl_c(control: RunControl) -> Result<()> {
    let presses = AtomicUsize::new(0);
    ctrlc::set_handler(move || {
        if presses.fetch_add(1, Ordering::SeqCst) == 0 {
            eprintln!("\nStopping safely... (press Ctrl+C again to quit immediately)");
            control.stop();
        } else {
            std::process::exit(i32::from(EXIT_INTERRUPTED));
        }
    })
    .context("cannot install the Ctrl+C handler")
}

/// Takes a database snapshot every `interval` until `done` is dropped.
fn backup_loop(store: &SqliteStore, done: &mpsc::Receiver<()>, interval: Duration) {
    while let Err(RecvTimeoutError::Timeout) = done.recv_timeout(interval) {
        if let Err(e) = store.backup_now() {
            eprintln!("warning: periodic backup failed: {e}");
        }
    }
}

pub fn run(args: &ProcessArgs) -> Result<ExitCode> {
    let project = open_project(&args.project)?;
    let store = project.store();
    let roots = store.roots()?;
    if roots.is_empty() {
        bail!(
            "the project has no library roots; add one with `lumen root add` and run `lumen scan`"
        );
    }
    let paths: HashMap<_, _> = roots.into_iter().map(|r| (r.id, r.path)).collect();
    let decoder = FastPhotoDecoder::new(move |id| paths.get(&id).cloned());

    let mut engine = build_engine(&args.engine)?;
    if let Some(active) = store.active_model()?
        && active != engine.model_id()
    {
        eprintln!(
            "warning: the project's active model is {active} but this run uses {}; \
             new faces will not take part in matching until the active model is changed",
            engine.model_id()
        );
    }

    let cores = thread::available_parallelism().map_or(1, usize::from);
    let threads = args
        .decode_threads
        .unwrap_or_else(|| default_decode_threads(cores))
        .max(1);
    let config = RunConfig {
        decode_threads: threads,
        channel_capacity: threads.max(8),
        claim_batch: threads.max(4),
        ..RunConfig::default()
    };

    let control = RunControl::new();
    install_ctrl_c(control.clone())?;
    #[cfg(feature = "test-engine")]
    let stop_after = args.stop_after.map(|n| (n, control.clone()));
    #[cfg(not(feature = "test-engine"))]
    let stop_after = None;
    let sink = ConsoleSink::new(engine.target_label(), stop_after);

    println!("Processing with {threads} decode threads ({cores} logical cores)");
    let result = thread::scope(|scope| {
        let (done_tx, done_rx) = mpsc::channel::<()>();
        scope.spawn(move || backup_loop(store, &done_rx, BACKUP_INTERVAL));
        let result = Runner::run(store, &decoder, &mut engine, &sink, &control, &config);
        drop(done_tx);
        result
    });
    let counts = result.context("processing failed")?;
    if let Err(e) = store.backup_now() {
        eprintln!("warning: final backup failed: {e}");
    }

    println!(
        "Photos: {} done, {} failed, {} pending, {} missing, {} unsupported",
        counts.done, counts.failed, counts.pending, counts.missing, counts.unsupported
    );
    println!("{}", engine.describe());
    if control.state() == RunState::Stopping && counts.pending > 0 {
        println!("Stopped early; run `lumen process` again to continue.");
        return Ok(ExitCode::from(EXIT_INTERRUPTED));
    }
    if counts.pending > 0 {
        println!("{} photos will be retried on the next run.", counts.pending);
    }
    Ok(ExitCode::SUCCESS)
}
