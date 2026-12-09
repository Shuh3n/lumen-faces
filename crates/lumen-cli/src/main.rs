//! `lumen`: developer / debug CLI over lumen-core, lumen-store and lumen-engine.

mod cli;
mod commands;
#[cfg(feature = "test-engine")]
mod deterministic;
mod engine;
mod progress;

use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    let cli = cli::Cli::parse();
    match commands::run(cli) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}
