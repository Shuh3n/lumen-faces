//! Data the commands return and take. Field names are camelCase on the wire.

use lumen_core::ports::StatusCounts;
use lumen_core::rematch::RematchSummary;
use lumen_store::DecisionCounts;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Photos per status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PhotoCounts {
    pub pending: usize,
    pub processing: usize,
    pub done: usize,
    pub failed: usize,
    pub missing: usize,
    pub unsupported: usize,
    pub total: usize,
}

impl From<StatusCounts> for PhotoCounts {
    fn from(c: StatusCounts) -> Self {
        Self {
            pending: c.pending,
            processing: c.processing,
            done: c.done,
            failed: c.failed,
            missing: c.missing,
            unsupported: c.unsupported,
            total: c.total(),
        }
    }
}

/// Faces per kind of decision.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Decisions {
    pub auto: usize,
    pub review: usize,
    pub unknown: usize,
    pub manual: usize,
    pub rejected: usize,
}

impl From<DecisionCounts> for Decisions {
    fn from(c: DecisionCounts) -> Self {
        Self {
            auto: c.auto,
            review: c.review,
            unknown: c.unknown,
            manual: c.manual,
            rejected: c.rejected,
        }
    }
}

/// A photo folder of the project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RootInfo {
    pub id: i64,
    pub path: String,
    pub label: String,
    /// False when the folder is not there (drive unplugged, folder moved).
    pub available: bool,
}

/// Everything the home screen needs about the open project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    pub name: String,
    pub dir: String,
    pub counts: PhotoCounts,
    pub people_count: usize,
    pub decisions: Decisions,
    pub active_model: Option<String>,
    pub roots: Vec<RootInfo>,
}

/// One entry of the recent-projects list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecentProject {
    pub dir: String,
    pub name: String,
    /// Unix seconds of the last time it was opened.
    pub last_opened: i64,
    /// False when the folder no longer exists (flagged, not dropped).
    pub exists: bool,
}

/// How many faces landed in each bucket after matching.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MatchSummary {
    pub auto: usize,
    pub review: usize,
    pub unknown: usize,
}

impl From<RematchSummary> for MatchSummary {
    fn from(s: RematchSummary) -> Self {
        Self {
            auto: s.auto,
            review: s.review,
            unknown: s.unknown,
        }
    }
}

/// Where the recognition models run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum EnginePreference {
    /// Graphics card when it works, processor otherwise.
    #[default]
    Auto,
    /// Processor only.
    Cpu,
    /// Graphics card only.
    Dml,
}

/// Which recognition model to use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum RecognizerChoice {
    /// AuraFace, full precision.
    Auraface,
    /// AuraFace, half precision (default).
    #[default]
    AurafaceFp16,
    /// SFace.
    Sface,
}

/// Options for starting a job that needs the face engine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EngineOptions {
    pub ep: Option<EnginePreference>,
    pub recognizer: Option<RecognizerChoice>,
}

/// The engine a processing run is using, so a reloaded window can show it again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EngineInfo {
    /// `dml`, `cpu` (or `test`).
    pub target: String,
    /// Why the graphics card is not in use, when it was expected.
    pub fallback_reason: Option<String>,
}

/// State of the processing run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum RunStateDto {
    Idle,
    Starting,
    Running,
    Paused,
    Stopping,
}

/// The long jobs. Only one runs at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum JobKind {
    Scan,
    Enroll,
    Process,
    Match,
}
