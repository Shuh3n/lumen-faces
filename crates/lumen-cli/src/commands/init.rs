//! `lumen init`.

use std::path::Path;
use std::process::ExitCode;

use anyhow::{Context, Result};
use lumen_store::Project;

pub fn run(dir: &Path) -> Result<ExitCode> {
    let project = Project::create(dir)
        .with_context(|| format!("cannot create a project at {}", dir.display()))?;
    println!("Created project at {}", project.dir().display());
    Ok(ExitCode::SUCCESS)
}
