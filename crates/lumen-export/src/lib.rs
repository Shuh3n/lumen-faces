//! Lumen Faces export (milestone M4): gives every person their photos as a
//! folder, as collage sheets and/or as zips. Offline, resumable, crash-safe.
//!
//! # What is exported
//!
//! For each person, the photos that hold at least one face decided `Auto` or
//! `Manual` (confirmed) for them. `Review`, `Unknown` and `Rejected` faces
//! never export. A photo with several people goes to each of them.
//!
//! The app also exports people nobody enrolled: it hands this crate an
//! [`ExportStore`](lumen_core::export::ExportStore) that lists them as extra people
//! ("Person A", ..., "Unidentified") with negative ids, so they get folders,
//! collages and zips like everybody else (schema v4 lets items carry such ids).
//!
//! # Output layout
//!
//! ```text
//! <out>/
//!   <Person Name>/IMG_0001.jpg ...   originals (hardlink, else copy)
//!   Collages/<Person Name>_01.jpg    sheets of N photos, `_02`, ...
//!   Zips/<Person Name>.zip           or `<Person Name> (1 of 3).zip` when split
//! ```
//!
//! * Person folder names are sanitized for Windows (illegal characters,
//!   reserved names, trailing dots/spaces, 80 characters) and unique
//!   case-insensitively (`Ana`, `ana (2)`); `Collages` and `Zips` are reserved.
//! * Files keep their original name; collisions inside a person's folder
//!   become `name (2).jpg`, `name (3).jpg`, resolved in `(path, photo id)`
//!   order so the result never depends on dates or on the disk.
//! * Folders use a **hardlink** when source and destination share an NTFS
//!   volume and the OS allows it, else an atomic copy (`*.partial`, then
//!   rename). A hardlink shares the data with the original: nothing extra is
//!   stored, and editing the original in place shows through (editors that
//!   save a new file leave the link alone).
//! * **Collages**: per person, sheets of 9 photos (A4 landscape 3508 x 2480,
//!   3 x 3) or 8 (phone 1080 x 1920, 2 x 4), cover-cropped tiles, EXIF
//!   orientation applied, header strip with the person's name and the event
//!   name in Atkinson Hyperlegible (SIL OFL 1.1, `assets/OFL.txt`), JPEG
//!   quality 88. A collage needs every one of its photos readable: an
//!   unreadable photo fails the sheet (visibly) instead of silently dropping.
//! * **Zips** are *stored* (JPEGs do not compress) with fixed timestamps, so
//!   equal input gives byte-identical archives. With a size limit a person's
//!   photos are split greedily in order; a single photo larger than the limit
//!   gets its own archive. No zip64: every archive stays below 4 GB.
//! * **Order** of photos in collages and zips: EXIF `DateTimeOriginal`
//!   (then `DateTimeDigitized`, `DateTime`), else file modification time,
//!   else last; ties by path, then photo id. Deterministic.
//!
//! # Resumability and crash safety
//!
//! A run is a persisted plan (`export_runs` / `export_items`, schema v3): one
//! item per file to produce, with its final target path, the photos it needs
//! and a fingerprint of everything that determines its bytes. Planning is a
//! single transaction. Execution walks the pending items; each is written to
//! `<target>.partial`, flushed, renamed over the target, and only then
//! marked `done`. A kill at any instant therefore leaves complete files and,
//! at worst, one `.partial`; the next call deletes leftovers (`*.partial` one
//! folder deep: the suffix is reserved for the exporter), re-does the
//! interrupted item (existing files of equal size are kept, collages and zips
//! are re-rendered byte-identically) and continues. Items that fail are
//! retried once per call, up to [`lumen_core::export::EXPORT_MAX_ATTEMPTS`]
//! attempts.
//!
//! **Re-exporting after new decisions.** Calling [`Exporter::run`] again for
//! the same folder with the same options while a run is unfinished *resumes
//! that run unchanged*. When the previous run is finished it plans a *new*
//! run from the current decisions, **incrementally**: an item whose target
//! was written earlier with an identical fingerprint and still exists is
//! planned as already done. Export never deletes: files of photos that left a
//! person's set (or surplus `_03` sheets) stay in the folder. Changing the
//! options starts a new run too and supersedes any unfinished older one.
//!
//! # Privacy
//!
//! Nothing here logs or reports image bytes, embeddings or face boxes; errors
//! carry paths and OS messages only.

mod collage;
mod error;
mod exif_date;
mod exporter;
mod fsops;
mod layout;
mod names;
mod options;
mod payload;
mod plan;
mod zipw;

pub use collage::{JPEG_QUALITY as COLLAGE_JPEG_QUALITY, SheetInfo, render_sheet};
pub use error::ExportError;
pub use exif_date::{capture_time, parse_exif_datetime};
pub use exporter::{ExportOutcome, Exporter, PreparedExport};
pub use fsops::{PARTIAL_SUFFIX, Placement, partial_path, place_file, place_file_with};
pub use layout::{CollageLayout, Geometry, Rect, cover_crop, sheet_count, tile_rects};
pub use names::{NameSet, sanitize_dir_name, sanitize_file_name};
pub use options::ExportOptions;
pub use plan::{COLLAGES_DIR, ZIPS_DIR, person_dirs};
pub use zipw::{ZipWriter, archive_size, split_parts};
