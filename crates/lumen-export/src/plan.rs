//! Planning: turns the confirmed decisions of the project into export items.
//!
//! Planning only reads (decisions, file metadata, the head of each JPEG for its
//! capture time); it writes nothing. The result is persisted by the store in
//! one transaction, so a plan either exists whole or not at all.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use lumen_core::export::{
    ExportKind, ExportPhoto, ExportStore, NewExportItem, UNIDENTIFIED_PERSON,
};
use lumen_core::ids::{PersonId, RootId};

use crate::collage::JPEG_QUALITY;
use crate::error::ExportError;
use crate::exif_date::capture_time;
use crate::layout::sheet_count;
use crate::names::{NameSet, sanitize_dir_name, sanitize_file_name};
use crate::options::ExportOptions;
use crate::payload::{Payload, PayloadPhoto};
use crate::zipw::split_parts;

/// Output sub-folder of collages.
pub const COLLAGES_DIR: &str = "Collages";
/// Output sub-folder of zips.
pub const ZIPS_DIR: &str = "Zips";
/// How much of a JPEG is read to find its EXIF block.
const EXIF_HEAD_BYTES: usize = 128 * 1024;

/// A photo of a person with everything planning needs.
#[derive(Clone, Debug)]
struct PlannedPhoto {
    photo: ExportPhoto,
    /// Output file name inside the person's folder / zip.
    name: String,
    size: u64,
    /// Sort key: capture time, else mtime, else "last".
    when: i64,
}

fn is_jpeg_name(rel_path: &str) -> bool {
    let lower = rel_path.to_ascii_lowercase();
    lower.ends_with(".jpg") || lower.ends_with(".jpeg")
}

fn read_head(path: &Path) -> Option<Vec<u8>> {
    let mut buf = Vec::with_capacity(EXIF_HEAD_BYTES);
    File::open(path)
        .ok()?
        .take(EXIF_HEAD_BYTES as u64)
        .read_to_end(&mut buf)
        .ok()?;
    Some(buf)
}

/// Capture date (EXIF), else file modification time, else `i64::MAX`.
fn photo_time(path: &Path, rel_path: &str, mtime: Option<i64>) -> i64 {
    let exif = if is_jpeg_name(rel_path) {
        read_head(path).and_then(|head| capture_time(&head))
    } else {
        None
    };
    exif.or(mtime).unwrap_or(i64::MAX)
}

fn mtime_secs(meta: &fs::Metadata) -> Option<i64> {
    let d = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(d.as_secs()).ok()
}

/// Names each photo (collisions resolved in `(rel_path, id)` order, so the
/// result never depends on dates or on what is already on disk) and returns
/// them in output order: oldest first, ties by path then id.
fn order_photos(photos: Vec<ExportPhoto>, roots: &HashMap<RootId, PathBuf>) -> Vec<PlannedPhoto> {
    let mut by_path = photos;
    by_path.sort_by(|a, b| {
        (a.rel_path.to_lowercase(), a.photo_id).cmp(&(b.rel_path.to_lowercase(), b.photo_id))
    });
    let mut names = NameSet::new();
    let mut planned: Vec<PlannedPhoto> = by_path
        .into_iter()
        .map(|photo| {
            let file_name = photo
                .rel_path
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(&photo.rel_path);
            let name = names.claim(&sanitize_file_name(file_name, "photo"));
            let abs = roots.get(&photo.root_id).map(|r| r.join(&photo.rel_path));
            let meta = abs.as_deref().and_then(|p| fs::metadata(p).ok());
            let size = meta.as_ref().map_or(0, fs::Metadata::len);
            let when = abs.as_deref().map_or(i64::MAX, |p| {
                photo_time(p, &photo.rel_path, meta.as_ref().and_then(mtime_secs))
            });
            PlannedPhoto {
                photo,
                name,
                size,
                when,
            }
        })
        .collect();
    planned.sort_by(|a, b| {
        (a.when, a.photo.rel_path.to_lowercase(), a.photo.photo_id).cmp(&(
            b.when,
            b.photo.rel_path.to_lowercase(),
            b.photo.photo_id,
        ))
    });
    planned
}

fn payload_photo(p: &PlannedPhoto) -> PayloadPhoto {
    PayloadPhoto {
        root: p.photo.root_id,
        rel_path: p.photo.rel_path.clone(),
        name: p.name.clone(),
    }
}

fn digest(parts: &[&str]) -> String {
    let mut h = blake3::Hasher::new();
    for p in parts {
        h.update(&(p.len() as u64).to_le_bytes());
        h.update(p.as_bytes());
    }
    h.finalize().to_hex().to_string()
}

fn key_hex(p: &PlannedPhoto) -> String {
    p.photo
        .content_key
        .as_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Whether `target` was already produced with this exact fingerprint by an
/// earlier run into the same folder and still exists.
fn already_done<S: ExportStore + ?Sized>(
    store: &S,
    out_key: &str,
    out_dir: &Path,
    target: &str,
    fingerprint: &str,
) -> Result<bool, ExportError> {
    Ok(store
        .previous_export_fingerprint(out_key, target)?
        .is_some_and(|f| f == fingerprint)
        && out_dir.join(target).is_file())
}

/// Folder names of every person, by id, unique case-insensitively and never
/// colliding with the `Collages` / `Zips` folders. Stable: it depends only on
/// the people and their order, not on who has photos.
pub fn person_dirs(people: &[(PersonId, String)]) -> HashMap<PersonId, String> {
    let mut taken = NameSet::new();
    taken.claim(COLLAGES_DIR);
    taken.claim(ZIPS_DIR);
    people
        .iter()
        .map(|(id, name)| {
            let fallback = format!("Person {id}");
            (*id, taken.claim(&sanitize_dir_name(name, &fallback)))
        })
        .collect()
}

/// Builds the items of an export. `out_key` identifies the output folder in
/// the database; `out_dir` is where files are checked for incremental skips.
pub fn build_plan<S: ExportStore + ?Sized>(
    store: &S,
    out_key: &str,
    out_dir: &Path,
    options: &ExportOptions,
) -> Result<Vec<NewExportItem>, ExportError> {
    let mut people = store.export_people()?;
    if !options.include_unidentified {
        people.retain(|(id, _)| *id != UNIDENTIFIED_PERSON);
    }
    let dirs = person_dirs(&people);
    let wanted: Vec<&(PersonId, String)> = match &options.person {
        None => people.iter().collect(),
        Some(name) => {
            let found: Vec<_> = people
                .iter()
                .filter(|(_, n)| n.trim().eq_ignore_ascii_case(name.trim()))
                .collect();
            if found.is_empty() {
                return Err(ExportError::Invalid(format!("no person named {name:?}")));
            }
            found
        }
    };
    let roots: HashMap<RootId, PathBuf> = store.export_root_paths()?.into_iter().collect();
    let per_sheet = options.collage_layout.per_sheet();

    let mut items = Vec::new();
    for (person, display) in wanted {
        let photos = order_photos(store.exportable_photos(*person)?, &roots);
        if photos.is_empty() {
            continue;
        }
        let dir = &dirs[person];
        let mut push = |kind: ExportKind,
                        seq: usize,
                        target: String,
                        payload: &Payload,
                        fingerprint: String|
         -> Result<(), ExportError> {
            let done = already_done(store, out_key, out_dir, &target, &fingerprint)?;
            items.push(NewExportItem {
                person: *person,
                kind,
                seq: seq as u32,
                target_path: target,
                payload: payload.encode(),
                fingerprint,
                already_done: done,
            });
            Ok(())
        };

        if options.folders {
            for (i, p) in photos.iter().enumerate() {
                let payload = Payload {
                    sheet: None,
                    photos: vec![payload_photo(p)],
                };
                push(
                    ExportKind::File,
                    i,
                    format!("{dir}/{}", p.name),
                    &payload,
                    digest(&["file", &key_hex(p)]),
                )?;
            }
        }

        if options.collages {
            let pages = sheet_count(photos.len(), per_sheet);
            for (i, chunk) in photos.chunks(per_sheet).enumerate() {
                let page = i + 1;
                let payload = Payload {
                    sheet: Some((page as u32, pages as u32)),
                    photos: chunk.iter().map(payload_photo).collect(),
                };
                let keys: Vec<String> = chunk.iter().map(key_hex).collect();
                let mut parts = vec![
                    "collage",
                    options.collage_layout.name(),
                    display.as_str(),
                    options.event_name.as_str(),
                ];
                let numbers = format!("{page}/{pages}/{JPEG_QUALITY}");
                parts.push(&numbers);
                parts.extend(keys.iter().map(String::as_str));
                push(
                    ExportKind::Collage,
                    i,
                    format!("{COLLAGES_DIR}/{dir}_{page:02}.jpg"),
                    &payload,
                    digest(&parts),
                )?;
            }
        }

        if options.zips {
            let entries: Vec<(String, u64)> =
                photos.iter().map(|p| (p.name.clone(), p.size)).collect();
            let parts = split_parts(&entries, options.zip_max_bytes);
            let total = parts.len();
            for (i, range) in parts.into_iter().enumerate() {
                let slice = &photos[range];
                let target = if total == 1 {
                    format!("{ZIPS_DIR}/{dir}.zip")
                } else {
                    format!("{ZIPS_DIR}/{dir} ({} of {total}).zip", i + 1)
                };
                let payload = Payload {
                    sheet: None,
                    photos: slice.iter().map(payload_photo).collect(),
                };
                let mut parts: Vec<String> = vec!["zip".into()];
                for p in slice {
                    parts.push(p.name.clone());
                    parts.push(key_hex(p));
                }
                let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
                push(ExportKind::Zip, i, target, &payload, digest(&refs))?;
            }
        }
    }
    Ok(items)
}
