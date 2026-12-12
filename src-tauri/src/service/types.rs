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
    /// Set when the project was damaged and Lumen restored it from a safety copy. It stays
    /// until the person dismisses the notice.
    pub recovery: Option<RecoveryNotice>,
}

/// A project that was repaired from a backup when it was opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryNotice {
    /// Unix seconds of the safety copy that was used; `None` when it cannot be told.
    pub restored_at: Option<i64>,
}

/// What a "delete the face data" run removed, in numbers a person can read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PurgeSummaryDto {
    /// Faces found in the photos that were forgotten.
    pub faces: usize,
    /// Reference photos of people that were forgotten.
    pub reference_photos: usize,
    /// Old safety copies deleted (they held the same data).
    pub backups_removed: usize,
    /// Small face pictures deleted.
    pub thumbnails_removed: usize,
    /// A clean safety copy was made afterwards.
    pub fresh_backup: bool,
}

/// A person added with photos, and where those photos are (inside the project folder).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PersonPhotosDto {
    /// The person in the project, once they have been learned (to remove them, for instance).
    pub id: Option<i64>,
    pub name: String,
    /// Full paths of the reference photos, sorted by file name.
    pub photos: Vec<String>,
}

/// What removing one person did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DeletedPersonDto {
    /// Reference photos of that person that were forgotten.
    pub reference_photos: usize,
    /// Faces that were assigned to them and are undecided again.
    pub faces_released: usize,
    /// How the faces sort now that the person is gone.
    pub matching: MatchSummary,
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
    /// Low-power mode: half the threads, so the computer stays usable meanwhile.
    pub low_power: Option<bool>,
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
    Export,
    /// Deleting face data or a person.
    Privacy,
}

// ------------------------------------------------------------------ review

/// What the person decided about a face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FaceDecision {
    /// "This is that person" (also moves a face to someone else).
    Confirm {
        #[serde(rename = "personId")]
        person_id: i64,
    },
    /// "Not this person / nobody on the list". Also removes a wrong photo from a gallery.
    Reject,
    /// "Decide later": the face goes to the end of the queue.
    Skip,
}

/// A person Lumen suggests for a face.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CandidateDto {
    pub person_id: i64,
    pub name: String,
    /// A face of that person to show next to the question; none yet when they have no photos.
    pub reference_face_id: Option<i64>,
}

/// A face that waits for a person to look at it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReviewItemDto {
    pub face_id: i64,
    pub photo_id: i64,
    /// Lumen found nobody it resembles (as opposed to "not sure").
    pub unknown: bool,
    /// Small or blurry: Lumen always asks about these.
    pub low_quality: bool,
    /// Best first, at most three.
    pub candidates: Vec<CandidateDto>,
}

/// One page of the review queue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReviewPageDto {
    pub items: Vec<ReviewItemDto>,
    /// Faces in the whole queue, not just this page.
    pub total: usize,
    /// How many answers can still be undone.
    pub undo_depth: usize,
}

/// What an undo changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UndoResultDto {
    /// Faces whose answer was taken back, the newest first.
    pub faces: Vec<i64>,
    pub undo_depth: usize,
}

/// A person of the project, for the people gallery.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PersonDto {
    pub id: i64,
    pub name: String,
    pub group: Option<String>,
    /// Photos where this person appears.
    pub photo_count: usize,
    /// A face to show as their picture; none until they appear in a photo.
    pub representative_face_id: Option<i64>,
}

/// One photo in a person's gallery.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GalleryItemDto {
    pub face_id: i64,
    pub photo_id: i64,
    /// A person said so (as opposed to Lumen being confident).
    pub confirmed: bool,
}

/// One page of a person's photos.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GalleryPageDto {
    pub items: Vec<GalleryItemDto>,
    pub total: usize,
}

/// How demanding Lumen is when it recognizes a face. Higher is stricter. The UI only ever
/// compares two of these ("stricter" / "more flexible"); it never shows the numbers.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Strictness {
    /// Needed to be sure.
    pub high: f32,
    /// Needed to be worth asking about.
    pub low: f32,
}

/// What Lumen could learn from the answers given so far.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationDto {
    /// Answers given so far.
    pub labels: usize,
    /// How many more answers are needed before Lumen can suggest anything; 0 when enough.
    pub more_needed: usize,
    /// What Lumen uses now.
    pub current: Strictness,
    /// What it would use after learning from the answers; none when it cannot tell yet.
    pub suggested: Option<Strictness>,
    /// The person already adjusted it (so "restore" makes sense).
    pub customized: bool,
}

// ----------------------------------------------------------------- unnamed

/// A person nobody enrolled whom Lumen noticed in several photos.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UnnamedPersonDto {
    /// Names this person in later calls (the smallest face id of their group).
    pub key: i64,
    /// "A", "B", ... "AA": the screen writes "Person A" / "Persona A".
    pub letter: String,
    /// Photos where this person appears.
    pub photo_count: usize,
    pub face_count: usize,
    /// A face to show as their picture.
    pub representative_face_id: i64,
}

/// The faces nobody enrolled, sorted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UnnamedPeopleDto {
    /// Biggest first: the position is the letter.
    pub people: Vec<UnnamedPersonDto>,
    /// Photos with a face Lumen could not place with anyone.
    pub unidentified_photos: usize,
}

/// What giving a name to an unnamed person did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NamedPersonDto {
    /// The person now in the project.
    pub person_id: i64,
    /// How the faces sort now that they are known.
    pub matching: MatchSummary,
}

// ------------------------------------------------------------------ export

/// The sheet format of a collage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CollageLayoutDto {
    /// Landscape A4, for printing.
    #[default]
    A4,
    /// Portrait phone screen.
    Phone,
}

/// What the person chose to make. The UI keeps it as it is, and sends it back unchanged to
/// continue an unfinished export.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExportOptionsDto {
    /// A folder per person with their photos.
    pub folders: bool,
    /// Contact sheets to print or send.
    pub collages: bool,
    /// One .zip per person.
    pub zips: bool,
    pub collage_layout: CollageLayoutDto,
    /// Cut the zips so each one fits in an email.
    pub split_zips: bool,
    /// Only this person; everybody when none.
    pub person_id: Option<i64>,
    /// Printed on the collages.
    pub event_name: String,
    /// Language of the screen (`es` or `en`): names the folders of the people nobody named.
    #[serde(default)]
    pub language: String,
    /// Also make the folder of the faces nobody could identify. Off unless asked for: they may be
    /// people who gave no reference photo and no consent.
    #[serde(default)]
    pub include_unidentified: bool,
}

/// What would be exported for one person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExportPersonDto {
    pub person_id: i64,
    pub name: String,
    pub photo_count: usize,
}

/// What an export would prepare, before choosing where to save.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExportPreviewDto {
    /// People with at least one photo, by name.
    pub people: Vec<ExportPersonDto>,
    /// Photos to prepare, counted once for each person they appear with.
    pub photo_count: usize,
    /// Faces still waiting for a person to look at them: they are not exported.
    pub to_check: usize,
}

/// Files of an export per state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExportCountsDto {
    pub pending: usize,
    pub done: usize,
    pub failed: usize,
    pub total: usize,
}

impl From<lumen_core::export::ExportCounts> for ExportCountsDto {
    fn from(c: lumen_core::export::ExportCounts) -> Self {
        Self {
            pending: c.pending,
            done: c.done,
            failed: c.failed,
            total: c.total(),
        }
    }
}

/// What one exported file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ExportKindDto {
    /// A photo in the person's folder.
    File,
    /// A collage sheet.
    Collage,
    /// A zip file.
    Zip,
}

/// Why something could not be saved, in terms the UI can explain and advise on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ExportFailureReason {
    /// The original photo is gone (moved, deleted, drive unplugged).
    OriginalMissing,
    /// A photo needed for a collage could not be opened.
    PhotoUnreadable,
    /// The destination drive is full.
    NoSpace,
    /// The destination refused the file (read-only, in use, protected).
    NoAccess,
    /// The destination folder vanished while saving (a USB drive pulled out).
    DestinationMissing,
    Other,
}

/// Things that failed for one person, grouped so the list stays short.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExportFailureDto {
    pub person_name: String,
    pub kind: ExportKindDto,
    pub reason: ExportFailureReason,
    /// How many files of that kind failed for this person.
    pub count: usize,
}

/// The export that was started last in this project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LastExportDto {
    pub out_dir: String,
    pub options: ExportOptionsDto,
    /// Where it stands: for an unfinished one, what is left to do.
    pub counts: ExportCountsDto,
    /// Stopped or interrupted before every file was made: it can be continued.
    pub unfinished: bool,
    /// The destination is still there (a USB drive may have been unplugged).
    pub folder_exists: bool,
}
