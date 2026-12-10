//! `lumen scan`: walk the roots, hash the files, queue the new photos.

use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use anyhow::{Result, bail};
use lumen_ingest::scan::{ScanObserver, ScanSummary, scan_root_observed};

use super::open_project;

/// Prints the scanner's warnings the way the CLI always did.
struct StderrWarnings;

impl ScanObserver for StderrWarnings {
    fn warning(&self, message: &str) {
        eprintln!("warning: {message}");
    }
}

pub fn run(project: &Path) -> Result<ExitCode> {
    let project = open_project(project)?;
    let store = project.store();
    let roots = store.roots()?;
    if roots.is_empty() {
        bail!("the project has no library roots; add one with `lumen root add`");
    }
    let started = Instant::now();
    let mut total = ScanSummary::default();
    let mut failed_roots = 0usize;
    for root in &roots {
        match scan_root_observed(store, root, &StderrWarnings) {
            Ok(summary) => {
                println!(
                    "root {} ({}): {} files, {} new",
                    root.id, root.label, summary.files, summary.inserted
                );
                total.merge(summary);
            }
            Err(e) => {
                eprintln!("warning: {e:#}");
                failed_roots += 1;
            }
        }
    }
    println!(
        "Scanned {} files in {:.1}s: {} new, {} unchanged, {} moved, {} reappeared, {} missing, {} unreadable",
        total.files,
        started.elapsed().as_secs_f64(),
        total.inserted,
        total.unchanged,
        total.moved,
        total.reappeared,
        total.missing,
        total.unreadable
    );
    if total.duplicates > 0 {
        println!(
            "{} duplicate files were ignored (each photo is processed once).",
            total.duplicates
        );
    }
    if total.stale > 0 {
        println!(
            "{} finished photos are no longer on disk; their results are kept but exporting them will fail.",
            total.stale
        );
    }
    if failed_roots > 0 {
        bail!("{failed_roots} root(s) could not be scanned");
    }
    Ok(ExitCode::SUCCESS)
}
