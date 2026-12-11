//! Adding a person from inside the app: a name and some photos, with no folder to prepare.
//!
//! The photos are copied into the project (`people/<number>_<Name>`), so the person keeps
//! working if the originals are moved, and the same folder convention as the folder import is
//! used from there on. Forgetting face data forgets these copies too (see `privacy`).

use std::fs;
use std::path::{Path, PathBuf};

use lumen_ingest::enrollment_folder::{EnrollmentLayout, PersonFolder, parse_person_folder};

use super::error::AppError;
use super::types::JobKind;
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
