//! `lumen export`: folders (hardlinks), collages and zips per person; resumable.

use std::io::{IsTerminal, Write};
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use lumen_core::export::{ExportEvent, ExportKind, ExportSink};
use lumen_core::processing::RunControl;
use lumen_export::{CollageLayout, ExportOptions, Exporter};

use super::open_project;
use super::process::{EXIT_INTERRUPTED, install_ctrl_c};
use crate::cli::{ExportArgs, LayoutArg};

/// Exit code when the export ended with failed items.
const EXIT_PARTIAL: u8 = 2;

fn kind_label(kind: ExportKind) -> &'static str {
    match kind {
        ExportKind::File => "photo",
        ExportKind::Collage => "collage",
        ExportKind::Zip => "zip",
    }
}

/// Prints `done/total` progress to stderr.
struct ConsoleSink {
    start: Instant,
    last_draw: Mutex<Instant>,
    interactive: bool,
    failed: AtomicUsize,
    /// Tests only: slow every item down so a run lasts long enough to be killed.
    #[cfg(feature = "test-engine")]
    delay: Duration,
}

impl ConsoleSink {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            start: now,
            last_draw: Mutex::new(now.checked_sub(Duration::from_secs(60)).unwrap_or(now)),
            interactive: std::io::stderr().is_terminal(),
            failed: AtomicUsize::new(0),
            #[cfg(feature = "test-engine")]
            delay: Duration::from_millis(
                std::env::var("LUMEN_TEST_EXPORT_DELAY_MS")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0),
            ),
        }
    }

    fn line(&self, done: usize, total: usize, current: &str) {
        let percent = (done * 100).checked_div(total).unwrap_or(100);
        let mut line = format!("{done}/{total} ({percent}%) {current}");
        let failed = self.failed.load(Ordering::Relaxed);
        if failed > 0 {
            line.push_str(&format!(" | {failed} failed"));
        }
        let mut err = std::io::stderr().lock();
        let _ = if self.interactive {
            write!(err, "\r{line:<78}")
        } else {
            writeln!(err, "{line}")
        };
        let _ = err.flush();
    }

    fn throttled(&self, done: usize, total: usize, current: &str) {
        let every = if self.interactive {
            Duration::from_millis(200)
        } else {
            Duration::from_secs(5)
        };
        let Ok(mut last) = self.last_draw.try_lock() else {
            return;
        };
        if done < total && last.elapsed() < every {
            return;
        }
        *last = Instant::now();
        drop(last);
        self.line(done, total, current);
    }
}

impl ExportSink for ConsoleSink {
    #[cfg(feature = "test-engine")]
    fn item_staged(&self, _item: &lumen_core::export::ExportItem) {
        std::thread::sleep(self.delay);
    }

    #[cfg(feature = "test-engine")]
    fn item_published(&self, _item: &lumen_core::export::ExportItem) {
        std::thread::sleep(self.delay);
    }

    fn emit(&self, event: ExportEvent) {
        match event {
            ExportEvent::Planned {
                run,
                total,
                done,
                resumed,
            } => {
                let how = if resumed { "Resuming" } else { "Exporting" };
                eprintln!("{how} run {run}: {total} items, {done} already done");
            }
            ExportEvent::ItemDone {
                person_name,
                kind,
                done,
                total,
                ..
            } => {
                self.throttled(
                    done,
                    total,
                    &format!("{person_name} ({})", kind_label(kind)),
                );
            }
            ExportEvent::ItemFailed {
                person_name,
                kind,
                reason,
                ..
            } => {
                self.failed.fetch_add(1, Ordering::Relaxed);
                if self.interactive {
                    eprintln!();
                }
                eprintln!("failed: {person_name} ({}): {reason}", kind_label(kind));
            }
            ExportEvent::Finished { counts, .. } => {
                if self.interactive {
                    eprintln!();
                }
                let secs = self.start.elapsed().as_secs_f64();
                eprintln!(
                    "{} done, {} failed, {} pending in {secs:.1}s",
                    counts.done, counts.failed, counts.pending
                );
            }
        }
    }
}

fn layout(arg: LayoutArg) -> CollageLayout {
    match arg {
        LayoutArg::A4 => CollageLayout::A4,
        LayoutArg::Phone => CollageLayout::Phone,
    }
}

pub fn run(args: &ExportArgs) -> Result<ExitCode> {
    let project = open_project(&args.project)?;
    let store = project.store();

    // No output kind given: the folders.
    let folders = args.folders || !(args.collages || args.zips);
    let event_name = args.event.clone().unwrap_or_else(|| {
        args.project
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    });
    let options = ExportOptions {
        folders,
        collages: args.collages,
        zips: args.zips,
        collage_layout: layout(args.collage_layout),
        zip_max_bytes: args.zip_max_mb.map(|mb| mb * 1024 * 1024),
        person: args.person.clone(),
        event_name,
        include_unidentified: args.include_unidentified,
    };

    let control = RunControl::new();
    install_ctrl_c(control.clone())?;
    let sink = ConsoleSink::new();
    let outcome = Exporter::run_guarded(
        store,
        &args.out,
        &options,
        &control,
        &sink,
        &lumen_store::SystemDisk,
    )
    .with_context(|| format!("export into {} failed", args.out.display()))?;

    if let Err(e) = store.backup_now() {
        eprintln!("warning: final backup failed: {e}");
    }
    if outcome.stopped {
        println!("Stopped early; run `lumen export` again to continue.");
        return Ok(ExitCode::from(EXIT_INTERRUPTED));
    }
    println!(
        "Exported {} items into {} ({} failed)",
        outcome.counts.done,
        args.out.display(),
        outcome.counts.failed
    );
    if outcome.counts.failed > 0 {
        println!("Failed items are retried the next time you export.");
        return Ok(ExitCode::from(EXIT_PARTIAL));
    }
    Ok(ExitCode::SUCCESS)
}
