//! Adding a person from inside the app: a name and some photos, with no folder to prepare.
//!
//! The photos are copied into the project (`people/<number>_<Name>`), so the person keeps
//! working if the originals are moved, and the same folder convention as the folder import is
//! used from there on. Forgetting face data forgets these copies too (see `privacy`).

use std::fs;
use std::path::{Path, PathBuf};

use lumen_core::enrollment::EnrollmentStore;
use lumen_engine::FastPhotoDecoder;
use lumen_engine::thumbs::photo_thumbnail;
use lumen_ingest::enrollment_folder::{
    EnrollmentLayout, PersonFolder, list_images, parse_person_folder,
};
use lumen_ingest::scan::hash_file;

use super::error::AppError;
use super::types::{JobKind, PersonPhotosDto};
use super::{AppService, jobs};

/// Where the copies of the reference photos live, inside the project folder.
pub(super) const PEOPLE_DIR: &str = "people";

impl AppService {
    /// Adds (or adds photos to) a person. Only JPEG and PNG files are used. Returns at once;
    /// progress arrives as `enroll-progress` and `enroll-finished`.
    pub fn add_person(&self, name: &str, images: &[PathBuf]) -> Result<(), AppError> {
        let project = self.project()?;
        self.ensure_idle()?;
        let name = clean_name(name);
        if name.is_empty() {
            return Err(AppError::name_required());
        }
        let images: Vec<&PathBuf> = images.iter().filter(|p| is_photo(p)).collect();
        if images.is_empty() {
            return Err(AppError::no_images());
        }
        let (id, dir) = person_folder(&project.dir().join(PEOPLE_DIR), &name)?;
        fs::create_dir_all(&dir).map_err(|_| AppError::files())?;
        for image in images {
            copy_unique(image, &dir)?;
        }
        let layout = EnrollmentLayout {
            people: vec![(PersonFolder { id, name }, dir)],
            skipped: Vec::new(),
        };
        self.spawn_job(JobKind::Enroll, None, vec![], move |inner, project| {
            jobs::enroll(inner, project, layout)
        })
    }
}

impl AppService {
    /// Adds photos to a person and/or removes some of theirs (at least one must remain).
    /// Added photos are learned in the background (`enroll-*` events); removed ones stop
    /// counting at once and the photos are sorted again.
    pub fn update_person_photos(
        &self,
        name: &str,
        add: &[PathBuf],
        remove: &[PathBuf],
    ) -> Result<(), AppError> {
        let project = self.project()?;
        self.ensure_idle()?;
        let name = clean_name(name);
        let (id, dir) = person_folder(&project.dir().join(PEOPLE_DIR), &name)?;
        if !dir.is_dir() {
            return Err(AppError::person_not_found());
        }
        let add: Vec<&PathBuf> = add.iter().filter(|p| is_photo(p)).collect();
        let current = list_images(&dir).map_err(|_| AppError::files())?;
        let mut doomed: Vec<PathBuf> = Vec::new();
        for wanted in remove {
            let wanted = fs::canonicalize(wanted).map_err(|_| AppError::folder_not_found())?;
            let found = current
                .iter()
                .find(|c| fs::canonicalize(c).is_ok_and(|c| c == wanted))
                .ok_or_else(AppError::folder_not_allowed)?;
            if !doomed.contains(found) {
                doomed.push(found.clone());
            }
        }
        if current.len() - doomed.len() + add.len() == 0 {
            return Err(AppError::last_photo());
        }
        for image in &add {
            copy_unique(image, &dir)?;
        }
        if !doomed.is_empty() {
            let _slot = self.inline_job(JobKind::Privacy)?;
            let store = project.store();
            if let Some(person) = store.find_person_for_folder(&id, &name)? {
                for path in &doomed {
                    if let Ok(key) = hash_file(path) {
                        store.remove_enrollment_sample(person, &key)?;
                    }
                }
            }
            for path in &doomed {
                fs::remove_file(path).map_err(|_| AppError::files())?;
            }
            self.rematch_now(&project)?;
        }
        if add.is_empty() {
            return Ok(());
        }
        let layout = EnrollmentLayout {
            people: vec![(PersonFolder { id, name }, dir)],
            skipped: Vec::new(),
        };
        self.spawn_job(JobKind::Enroll, None, vec![], move |inner, project| {
            jobs::enroll(inner, project, layout)
        })
    }

    /// The people who have reference photos inside the project, with those photos.
    pub fn people_photos(&self) -> Result<Vec<PersonPhotosDto>, AppError> {
        let project = self.project()?;
        let people = project.dir().join(PEOPLE_DIR);
        let Ok(entries) = fs::read_dir(&people) else {
            return Ok(Vec::new());
        };
        let mut found: Vec<(String, PersonPhotosDto)> = Vec::new();
        for entry in entries.filter_map(Result::ok) {
            let folder = entry.file_name().to_string_lossy().into_owned();
            let Some(person) = parse_person_folder(&folder) else {
                continue;
            };
            let photos = list_images(&entry.path())
                .map_err(|_| AppError::files())?
                .into_iter()
                .map(|p| p.display().to_string())
                .collect();
            let id = project
                .store()
                .find_person_for_folder(&person.id, &person.name)?
                .map(|p| p.0);
            found.push((
                folder,
                PersonPhotosDto {
                    id,
                    name: person.name,
                    photos,
                },
            ));
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(found.into_iter().map(|(_, dto)| dto).collect())
    }

    /// A small JPEG of a photo, as a `data:` address the window can show. Only JPEG and PNG
    /// files are read, and nothing is written.
    pub fn preview_image(&self, path: &Path, long_side: u32) -> Result<String, AppError> {
        if !is_photo(path) {
            return Err(AppError::no_images());
        }
        let long_side = long_side.clamp(32, 2000);
        let image = FastPhotoDecoder::new(|_| None)
            .decode_path(path)
            .map_err(|_| AppError::files())?;
        let jpeg = photo_thumbnail(&image, long_side).map_err(|_| AppError::files())?;
        Ok(format!("data:image/jpeg;base64,{}", base64(&jpeg)))
    }

    /// Shows the project folder in the file manager.
    pub fn open_project_folder(&self) -> Result<(), AppError> {
        let project = self.project()?;
        self.inner.deps.opener.open(project.dir())
    }
}

/// Copies the photos of imported people into the project (skipping names already there), so
/// they can be shown later and survive the originals being moved.
pub(super) fn keep_copies(project_dir: &Path, layout: &EnrollmentLayout) {
    let people = project_dir.join(PEOPLE_DIR);
    for (person, source) in &layout.people {
        if fs::canonicalize(source)
            .is_ok_and(|s| fs::canonicalize(&people).is_ok_and(|p| s.starts_with(p)))
        {
            continue;
        }
        let Ok((_, dir)) = person_folder(&people, &person.name) else {
            continue;
        };
        let Ok(images) = list_images(source) else {
            continue;
        };
        if fs::create_dir_all(&dir).is_err() {
            continue;
        }
        for image in images {
            let Some(file) = image.file_name() else {
                continue;
            };
            let target = dir.join(file);
            if !target.exists()
                && let Err(e) = fs::copy(&image, &target)
            {
                eprintln!("lumen: could not keep a copy of a reference photo: {e}");
            }
        }
    }
}

/// Standard base64 (with padding), enough for a small picture.
fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(char::from(TABLE[(n >> 18) as usize & 63]));
        out.push(char::from(TABLE[(n >> 12) as usize & 63]));
        out.push(if chunk.len() > 1 {
            char::from(TABLE[(n >> 6) as usize & 63])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(TABLE[n as usize & 63])
        } else {
            '='
        });
    }
    out
}

/// Deletes the copied photos of the person called `name`, if any.
pub(super) fn remove_person_copies(project_dir: &Path, name: &str) {
    let people = project_dir.join(PEOPLE_DIR);
    let Ok(entries) = fs::read_dir(&people) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let folder = entry.file_name().to_string_lossy().into_owned();
        if parse_person_folder(&folder).is_some_and(|p| p.name.eq_ignore_ascii_case(name))
            && let Err(e) = fs::remove_dir_all(entry.path())
        {
            eprintln!("lumen: could not remove the photos of a person: {e}");
        }
    }
}

/// Deletes every copied reference photo of the project.
pub(super) fn remove_all_copies(project_dir: &Path) {
    let people = project_dir.join(PEOPLE_DIR);
    if people.exists()
        && let Err(e) = fs::remove_dir_all(&people)
    {
        eprintln!("lumen: could not remove the reference photos: {e}");
    }
}

/// A display name that is safe as part of a folder name: no path or reserved characters,
/// no underscores (they separate the parts of the folder name), single spaces.
fn clean_name(name: &str) -> String {
    let spaced: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*_".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    spaced
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches('.')
        .trim()
        .to_owned()
}

fn is_photo(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png"))
}

/// The folder of the person called `name`: the existing one, or the next free number.
fn person_folder(people: &Path, name: &str) -> Result<(String, PathBuf), AppError> {
    let mut highest = 0_u32;
    if let Ok(entries) = fs::read_dir(people) {
        for entry in entries.filter_map(Result::ok) {
            let folder = entry.file_name().to_string_lossy().into_owned();
            let Some(person) = parse_person_folder(&folder) else {
                continue;
            };
            if person.name.eq_ignore_ascii_case(name) {
                return Ok((person.id, entry.path()));
            }
            highest = highest.max(person.id.parse().unwrap_or(0));
        }
    }
    let id = format!("{:03}", highest + 1);
    let folder = format!("{id}_{}", name.replace(' ', "_"));
    Ok((id, people.join(folder)))
}

/// Copies `source` into `dir`, keeping its name unless that name is taken by another file.
fn copy_unique(source: &Path, dir: &Path) -> Result<(), AppError> {
    let file = source.file_name().ok_or_else(AppError::files)?;
    let mut target = dir.join(file);
    let mut n = 2;
    while target.exists() {
        let stem = source
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        let ext = source
            .extension()
            .map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()));
        target = dir.join(format!("{stem}_{n}{ext}"));
        n += 1;
    }
    fs::copy(source, &target).map_err(|_| AppError::files())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_cleaned_for_use_in_a_folder_name() {
        assert_eq!(clean_name("  Ana   Pérez "), "Ana Pérez");
        assert_eq!(clean_name("Ana_Pérez/../x"), "Ana Pérez .. x");
        assert_eq!(clean_name("<>:*?"), "");
        assert_eq!(clean_name("..."), "");
    }

    #[test]
    fn base64_matches_the_standard_examples() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn a_new_person_gets_the_next_number_and_an_existing_one_is_reused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let people = dir.path().join("people");
        fs::create_dir_all(people.join("001_Ana_Perez")).expect("mkdir");
        fs::create_dir_all(people.join("007_Juan_Gomez")).expect("mkdir");
        let (id, path) = person_folder(&people, "Luisa Rey").expect("folder");
        assert_eq!(id, "008");
        assert!(path.ends_with("008_Luisa_Rey"));
        let (id, path) = person_folder(&people, "ana perez").expect("folder");
        assert_eq!(id, "001");
        assert!(path.ends_with("001_Ana_Perez"));
    }
}
