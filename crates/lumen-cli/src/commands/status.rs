//! `lumen status`.

use std::path::Path;
use std::process::ExitCode;

use anyhow::Result;
use lumen_core::ports::ProjectStore;

use super::open_project;

pub fn run(dir: &Path) -> Result<ExitCode> {
    let project = open_project(dir)?;
    let store = project.store();
    let c = store.counts()?;
    println!("Photos: {}", c.total());
    println!("  pending      {}", c.pending);
    println!("  processing   {}", c.processing);
    println!("  done         {}", c.done);
    println!("  failed       {}", c.failed);
    println!("  missing      {}", c.missing);
    println!("  unsupported  {}", c.unsupported);
    println!(
        "Active model: {}",
        store
            .active_model()?
            .unwrap_or_else(|| "(none yet)".to_owned())
    );
    println!("People: {}", store.people()?.len());
    let d = store.decision_counts()?;
    println!(
        "Decisions: {} auto, {} review, {} unknown, {} manual ({} rejected)",
        d.auto, d.review, d.unknown, d.manual, d.rejected
    );
    Ok(ExitCode::SUCCESS)
}
