//! Command-line definition (clap derive).

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

/// Lumen Faces: sort event photos by person (developer / debug CLI).
#[derive(Parser, Debug)]
#[command(name = "lumen", version, about)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Create a new project folder.
    Init {
        /// Project folder to create.
        project: PathBuf,
    },
    /// Manage library roots (the folders that hold the photos).
    Root {
        #[command(subcommand)]
        command: RootCommand,
    },
    /// Find photos under every root and queue the new ones.
    Scan {
        /// Project folder.
        project: PathBuf,
    },
    /// Enroll people from `<id>_<Name_Surname>/*.jpg` folders.
    Enroll(EnrollArgs),
    /// Detect and embed faces in every pending photo (resumable).
    Process(ProcessArgs),
    /// Match all faces against the enrolled people.
    Match(MatchArgs),
    /// Show counts by status, model and decisions.
    Status {
        /// Project folder.
        project: PathBuf,
    },
    /// List people with their photo counts.
    People {
        /// Project folder.
        project: PathBuf,
    },
}

#[derive(Subcommand, Debug)]
pub enum RootCommand {
    /// Register a folder of photos.
    Add {
        /// Project folder.
        project: PathBuf,
        /// Folder with the photos.
        path: PathBuf,
        /// Display label (default: the folder name).
        #[arg(long)]
        label: Option<String>,
    },
    /// List the registered roots.
    List {
        /// Project folder.
        project: PathBuf,
    },
    /// Point a root at another folder (drive letter changed, folder moved).
    Remap {
        /// Project folder.
        project: PathBuf,
        /// Root id (see `root list`).
        id: i64,
        /// The new folder.
        new_path: PathBuf,
    },
}

/// Execution provider choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum EpArg {
    /// DirectML when it works, CPU otherwise.
    Auto,
    /// CPU only.
    Cpu,
    /// DirectML only (fail instead of falling back).
    Dml,
}

/// Face embedding model choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum RecognizerArg {
    /// AuraFace, FP32 weights.
    Auraface,
    /// AuraFace, FP16 weights (default).
    AurafaceFp16,
    /// SFace.
    Sface,
}

/// Which engine implementation to build (tests only).
#[cfg(feature = "test-engine")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum EngineKind {
    /// The ONNX engine.
    Real,
    /// Hash-derived fake faces; no models needed.
    Deterministic,
}

/// Options shared by commands that need a face engine.
#[derive(Args, Debug)]
pub struct EngineArgs {
    /// Execution provider.
    #[arg(long, value_enum, default_value = "auto")]
    pub ep: EpArg,
    /// Embedding model.
    #[arg(long, value_enum, default_value = "auraface-fp16")]
    pub recognizer: RecognizerArg,
    /// Folder with the ONNX models (default: `LUMEN_MODELS_DIR`, `./models`, next to the exe).
    #[arg(long)]
    pub models: Option<PathBuf>,
    /// Engine implementation (tests only).
    #[cfg(feature = "test-engine")]
    #[arg(long, hide = true, value_enum, default_value = "real")]
    pub engine: EngineKind,
}

#[derive(Args, Debug)]
pub struct EnrollArgs {
    /// Project folder.
    pub project: PathBuf,
    /// Folder with one `<id>_<Name_Surname>` sub-folder per person.
    pub enrollment_dir: PathBuf,
    /// Enroll people even if a person with the same name already exists
    /// (creates a second person with that name).
    #[arg(long)]
    pub force: bool,
    #[command(flatten)]
    pub engine: EngineArgs,
}

#[derive(Args, Debug)]
pub struct ProcessArgs {
    /// Project folder.
    pub project: PathBuf,
    /// Parallel decode threads (default: logical cores - 1, at least 1).
    #[arg(long)]
    pub decode_threads: Option<usize>,
    /// Stop gracefully after this many photos (tests only).
    #[cfg(feature = "test-engine")]
    #[arg(long, hide = true)]
    pub stop_after: Option<usize>,
    #[command(flatten)]
    pub engine: EngineArgs,
}

#[derive(Args, Debug)]
pub struct MatchArgs {
    /// Project folder.
    pub project: PathBuf,
    /// Minimum score for an automatic assignment.
    #[arg(long)]
    pub t_high: Option<f32>,
    /// Minimum score to be worth a review.
    #[arg(long)]
    pub t_low: Option<f32>,
    /// Minimum gap between the best and second-best person for auto-assignment.
    #[arg(long)]
    pub margin: Option<f32>,
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn process_defaults() {
        let cli = Cli::try_parse_from(["lumen", "process", "p"]).expect("parse");
        let Command::Process(args) = cli.command else {
            panic!("expected process");
        };
        assert_eq!(args.engine.ep, EpArg::Auto);
        assert_eq!(args.engine.recognizer, RecognizerArg::AurafaceFp16);
        assert_eq!(args.decode_threads, None);
    }

    #[test]
    fn root_remap_takes_an_id_and_a_path() {
        let cli =
            Cli::try_parse_from(["lumen", "root", "remap", "p", "2", "D:/photos"]).expect("parse");
        assert!(matches!(
            cli.command,
            Command::Root {
                command: RootCommand::Remap { id: 2, .. }
            }
        ));
    }

    #[cfg(not(feature = "test-engine"))]
    #[test]
    fn test_only_flags_do_not_exist_in_normal_builds() {
        assert!(Cli::try_parse_from(["lumen", "process", "p", "--stop-after", "3"]).is_err());
        assert!(
            Cli::try_parse_from(["lumen", "process", "p", "--engine", "deterministic"]).is_err()
        );
    }
}
