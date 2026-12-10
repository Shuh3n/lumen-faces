//! One module per command; `run` dispatches.

mod enroll;
mod export;
mod init;
mod matching;
mod people;
mod process;
mod roots;
mod scan;
mod status;

use std::path::Path;
use std::process::ExitCode;

use anyhow::{Context, Result};
use lumen_store::Project;

use crate::cli::{Cli, Command, RootCommand};

/// Runs the parsed command line.
pub fn run(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Command::Init { project } => init::run(&project),
        Command::Root { command } => match command {
            RootCommand::Add {
                project,
                path,
                label,
            } => roots::add(&project, &path, label.as_deref()),
            RootCommand::List { project } => roots::list(&project),
            RootCommand::Remap {
                project,
                id,
                new_path,
            } => roots::remap(&project, id, &new_path),
        },
        Command::Scan { project } => scan::run(&project),
        Command::Enroll(args) => enroll::run(&args),
        Command::Process(args) => process::run(&args),
        Command::Match(args) => matching::run(&args),
        Command::Status { project } => status::run(&project),
        Command::People { project } => people::run(&project),
        Command::Export(args) => export::run(&args),
    }
}

/// Opens an existing project with a helpful error.
pub(crate) fn open_project(dir: &Path) -> Result<Project> {
    Project::open(dir).with_context(|| {
        format!(
            "cannot open the project at {} (create it first with `lumen init`; \
             if another `lumen` is running on it, wait for it to finish)",
            dir.display()
        )
    })
}
