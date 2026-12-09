//! Enrollment folders: `<id>_<Name_Surname>/*.jpg` (PLAN section 10).

use std::path::{Path, PathBuf};

/// A person folder name split into its parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonFolder {
    /// The part before the first `_` (e.g. `001`).
    pub id: String,
    /// Display name: the rest, with `_` turned into spaces.
    pub name: String,
}

/// Parses `<id>_<Name_Surname>`; `None` when the folder does not follow the convention.
pub fn parse_person_folder(folder_name: &str) -> Option<PersonFolder> {
    let (id, rest) = folder_name.trim().split_once('_')?;
    let id = id.trim();
    let name = rest
        .split('_')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!id.is_empty() && !name.is_empty()).then(|| PersonFolder {
        id: id.to_owned(),
        name,
    })
}

/// What was found in an enrollment folder.
#[derive(Debug, Default)]
pub struct EnrollmentLayout {
    /// People folders that follow the convention, sorted by folder name.
    pub people: Vec<(PersonFolder, PathBuf)>,
    /// Sub-folders that do not follow it.
    pub skipped: Vec<String>,
}

/// A folder could not be read.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("cannot read {path}: {reason}")]
pub struct ReadError {
    /// The folder.
    pub path: String,
    /// What the system said.
    pub reason: String,
}

fn read_error(dir: &Path, e: &std::io::Error) -> ReadError {
    ReadError {
        path: dir.display().to_string(),
        reason: e.to_string(),
    }
}

/// Lists the person folders under `dir`.
pub fn list_person_folders(dir: &Path) -> Result<EnrollmentLayout, ReadError> {
    let mut layout = EnrollmentLayout::default();
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| read_error(dir, &e))?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        match parse_person_folder(&name) {
            Some(person) => layout.people.push((person, entry.path())),
            None => layout.skipped.push(name),
        }
    }
    Ok(layout)
}

/// JPEG/PNG files directly inside `dir`, sorted by name.
pub fn list_images(dir: &Path) -> Result<Vec<PathBuf>, ReadError> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| read_error(dir, &e))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                    matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png")
                })
        })
        .collect();
    files.sort();
    Ok(files)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn pf(id: &str, name: &str) -> Option<PersonFolder> {
        Some(PersonFolder {
            id: id.to_owned(),
            name: name.to_owned(),
        })
    }

    #[test]
    fn name_is_everything_after_the_first_underscore_with_spaces() {
        assert_eq!(parse_person_folder("001_Ana_Perez"), pf("001", "Ana Perez"));
        assert_eq!(parse_person_folder("7_Juan"), pf("7", "Juan"));
        assert_eq!(
            parse_person_folder("003_Maria_del_Carmen_Lopez"),
            pf("003", "Maria del Carmen Lopez")
        );
    }

    #[test]
    fn stray_underscores_and_spaces_are_tidied() {
        assert_eq!(
            parse_person_folder(" 001__Ana___Perez_ "),
            pf("001", "Ana Perez")
        );
    }

    #[test]
    fn folders_off_the_convention_are_rejected() {
        for name in ["Ana", "001_", "_Ana", "001___", "", "_"] {
            assert_eq!(parse_person_folder(name), None, "{name:?}");
        }
    }

    #[test]
    fn layout_lists_people_sorted_and_reports_the_rest() {
        let dir = tempfile::tempdir().expect("tempdir");
        for d in ["002_Juan_Gomez", "001_Ana_Perez", "random", ".hidden"] {
            fs::create_dir(dir.path().join(d)).expect("mkdir");
        }
        fs::write(dir.path().join("003_File_Not_Dir"), b"x").expect("write");
        let layout = list_person_folders(dir.path()).expect("layout");
        let names: Vec<_> = layout.people.iter().map(|(p, _)| p.name.as_str()).collect();
        assert_eq!(names, ["Ana Perez", "Juan Gomez"]);
        assert_eq!(layout.skipped, [".hidden", "random"]);
    }

    #[test]
    fn images_are_jpeg_or_png_sorted() {
        let dir = tempfile::tempdir().expect("tempdir");
        for f in ["02.JPG", "01.jpg", "03.png", "notes.txt", "04.heic"] {
            fs::write(dir.path().join(f), b"x").expect("write");
        }
        let names: Vec<_> = list_images(dir.path())
            .expect("images")
            .iter()
            .map(|p| p.file_name().expect("name").to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["01.jpg", "02.JPG", "03.png"]);
    }

    #[test]
    fn a_missing_folder_is_a_read_error() {
        assert!(list_person_folders(Path::new("Z:/definitely/not/here")).is_err());
        assert!(list_images(Path::new("Z:/definitely/not/here")).is_err());
    }
}
