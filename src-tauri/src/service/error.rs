//! The error every command returns: a stable `code` for the UI to branch on and a
//! `message` that is a plain-language sentence for the person using the app.

use std::fmt;

use lumen_core::enrollment::EnrollmentError;
use lumen_core::ports::StoreError;
use lumen_ingest::enrollment_folder::ReadError;
use lumen_ingest::scan::ScanError;
use lumen_store::ProjectError;
use serde::Serialize;
use specta::Type;

/// Stable machine codes. The UI may branch on these; messages may change.
pub mod code {
    pub const BUSY: &str = "busy";
    pub const NO_PROJECT: &str = "no_project";
    pub const NOT_A_PROJECT: &str = "not_a_project";
    pub const PROJECT_EXISTS: &str = "project_exists";
    pub const PROJECT_LOCKED: &str = "project_locked";
    pub const FOLDER_NOT_FOUND: &str = "folder_not_found";
    pub const NO_PHOTO_FOLDERS: &str = "no_photo_folders";
    pub const NO_PEOPLE_FOLDERS: &str = "no_people_folders";
    pub const NOT_RUNNING: &str = "not_running";
    pub const MODELS_MISSING: &str = "models_missing";
    pub const ENGINE_FAILED: &str = "engine_failed";
    pub const MODEL_MISMATCH: &str = "model_mismatch";
    pub const NOT_ENOUGH_ANSWERS: &str = "not_enough_answers";
    pub const NO_SPACE: &str = "no_space";
    pub const NOTHING_TO_EXPORT: &str = "nothing_to_export";
    pub const EXPORT_INSIDE_PHOTOS: &str = "export_inside_photos";
    pub const EXPORT_NOT_WRITABLE: &str = "export_not_writable";
    pub const PERSON_NOT_FOUND: &str = "person_not_found";
    pub const NAME_REQUIRED: &str = "name_required";
    pub const NO_IMAGES: &str = "no_images";
    pub const LAST_PHOTO: &str = "last_photo";
    pub const UNNAMED_NOT_FOUND: &str = "unnamed_not_found";
    pub const FOLDER_NOT_ALLOWED: &str = "folder_not_allowed";
    pub const CANNOT_OPEN_FOLDER: &str = "cannot_open_folder";
    pub const CANNOT_OPEN_PAGE: &str = "cannot_open_page";
    pub const FILES: &str = "files";
    pub const DATABASE: &str = "database";
    pub const INTERNAL: &str = "internal";
}

/// Error returned by every command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    /// Stable machine string, see [`code`].
    pub code: String,
    /// One plain sentence, no jargon, safe to show as is.
    pub message: String,
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for AppError {}

impl AppError {
    fn new(code: &'static str, message: &str) -> Self {
        Self {
            code: code.to_owned(),
            message: message.to_owned(),
        }
    }

    /// Another long job is running.
    pub fn busy() -> Self {
        Self::new(
            code::BUSY,
            "Lumen Faces is busy with another task. Wait for it to finish, or stop it first.",
        )
    }

    /// No project is open.
    pub fn no_project() -> Self {
        Self::new(code::NO_PROJECT, "Open or create a project first.")
    }

    /// The folder is missing.
    pub fn folder_not_found() -> Self {
        Self::new(
            code::FOLDER_NOT_FOUND,
            "That folder is not available. If it is on a USB drive, plug it in and try again.",
        )
    }

    /// The project has no photo folders yet.
    pub fn no_photo_folders() -> Self {
        Self::new(code::NO_PHOTO_FOLDERS, "Add a folder with photos first.")
    }

    /// The enrollment folder holds no person folders.
    pub fn no_people_folders() -> Self {
        Self::new(
            code::NO_PEOPLE_FOLDERS,
            "No person folders were found there. Each person needs a folder named with a number and their name, like 001_Ana_Perez.",
        )
    }

    /// Pause/resume without a running job.
    pub fn not_running() -> Self {
        Self::new(code::NOT_RUNNING, "Nothing is being processed right now.")
    }

    /// The recognition files are not installed.
    pub fn models_missing() -> Self {
        Self::new(
            code::MODELS_MISSING,
            "The face recognition files are missing. Please reinstall Lumen Faces.",
        )
    }

    /// The recognition engine could not start.
    pub fn engine_failed() -> Self {
        Self::new(
            code::ENGINE_FAILED,
            "Face recognition could not start on this computer. Close other heavy programs and try again.",
        )
    }

    /// The project was prepared with another recognition model.
    pub fn model_mismatch() -> Self {
        Self::new(
            code::MODEL_MISMATCH,
            "This project was prepared with a different version of face recognition, so it cannot be mixed with this one.",
        )
    }

    /// Calibration was asked for before enough faces were answered.
    pub fn not_enough_answers() -> Self {
        Self::new(
            code::NOT_ENOUGH_ANSWERS,
            "Lumen needs a few more of your answers before it can adjust itself. Keep checking faces and try again.",
        )
    }

    /// The drive has no room for what was asked.
    pub fn no_space() -> Self {
        Self::new(
            code::NO_SPACE,
            "There isn't enough free space on that drive. Free some space or choose another drive, then try again.",
        )
    }

    /// Nothing was ticked in the export screen.
    pub fn nothing_to_export() -> Self {
        Self::new(
            code::NOTHING_TO_EXPORT,
            "Choose at least one thing to make: a folder per person, collages or zip files.",
        )
    }

    /// The destination is one of the folders with the event photos.
    pub fn export_inside_photos() -> Self {
        Self::new(
            code::EXPORT_INSIDE_PHOTOS,
            "Choose another place to save. That folder holds your event photos, and the copies would get mixed in with them.",
        )
    }

    /// Nothing can be written in the destination.
    pub fn export_not_writable() -> Self {
        Self::new(
            code::EXPORT_NOT_WRITABLE,
            "Lumen can't save files in that folder. Choose another one, like a folder on your desktop or on a USB drive.",
        )
    }

    /// The person chosen for the export is gone.
    pub fn person_not_found() -> Self {
        Self::new(
            code::PERSON_NOT_FOUND,
            "That person is no longer in the project.",
        )
    }

    /// A person was given an empty name.
    pub fn name_required() -> Self {
        Self::new(code::NAME_REQUIRED, "Type a name for this person.")
    }

    /// A person was added without any usable photo.
    pub fn no_images() -> Self {
        Self::new(
            code::NO_IMAGES,
            "Add at least one JPG or PNG photo of this person.",
        )
    }

    /// Removing a photo would leave the person without any.
    pub fn last_photo() -> Self {
        Self::new(
            code::LAST_PHOTO,
            "Each person needs at least one photo. Add another one before removing this one.",
        )
    }

    /// The group of faces that was given a name is no longer there (the photos were sorted
    /// again in the meantime).
    pub fn unnamed_not_found() -> Self {
        Self::new(
            code::UNNAMED_NOT_FOUND,
            "Lumen sorted these photos again and that group changed. Look at the list and try again.",
        )
    }

    /// Asked to open a folder Lumen did not save photos in.
    pub fn folder_not_allowed() -> Self {
        Self::new(
            code::FOLDER_NOT_ALLOWED,
            "Lumen can only open the folder where it saved your photos.",
        )
    }

    /// The system could not show the folder.
    pub fn cannot_open_folder() -> Self {
        Self::new(
            code::CANNOT_OPEN_FOLDER,
            "Lumen could not open that folder. You can find it in your files.",
        )
    }

    /// The system could not open the browser.
    pub fn cannot_open_page() -> Self {
        Self::new(
            code::CANNOT_OPEN_PAGE,
            "Lumen could not open your browser. You can visit lumen.orixdevs.com to download the new version.",
        )
    }

    /// Reading or writing files failed.
    pub fn files() -> Self {
        Self::new(
            code::FILES,
            "Lumen Faces could not read or write a folder. Check that the drive is connected and try again.",
        )
    }

    /// The project data could not be read or saved.
    pub fn database() -> Self {
        Self::new(
            code::DATABASE,
            "The project data could not be read or saved. Your photos are safe. Try again, and if it keeps happening, restart Lumen Faces.",
        )
    }

    /// A bug.
    pub fn internal() -> Self {
        Self::new(
            code::INTERNAL,
            "Something unexpected went wrong. Your photos are safe. Restart Lumen Faces and try again.",
        )
    }
}

/// Logs the technical detail for support; the person only sees the plain message.
fn log_detail(error: AppError, detail: &dyn fmt::Display) -> AppError {
    eprintln!("lumen: {}: {detail}", error.code);
    error
}

impl From<lumen_export::ExportError> for AppError {
    fn from(e: lumen_export::ExportError) -> Self {
        use lumen_export::ExportError;
        let mapped = match &e {
            ExportError::Store(_) => Self::database(),
            ExportError::LowDiskSpace(_) => Self::no_space(),
            ExportError::Io { .. } => Self::files(),
            ExportError::Decode { .. } | ExportError::Render(_) | ExportError::Invalid(_) => {
                Self::internal()
            }
        };
        log_detail(mapped, &e)
    }
}

impl From<ProjectError> for AppError {
    fn from(e: ProjectError) -> Self {
        let mapped = match &e {
            ProjectError::Locked { .. } => Self::new(
                code::PROJECT_LOCKED,
                "This project is already open in another window. Close it there and try again.",
            ),
            ProjectError::NotAProject(_) => Self::new(
                code::NOT_A_PROJECT,
                "That folder is not a Lumen Faces project.",
            ),
            ProjectError::AlreadyExists(_) => Self::new(
                code::PROJECT_EXISTS,
                "A project already exists there. Open it, or choose another name.",
            ),
            ProjectError::Io(_) => Self::files(),
            ProjectError::Store(_) => Self::database(),
        };
        log_detail(mapped, &e)
    }
}

impl From<StoreError> for AppError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::LowDiskSpace(_) => log_detail(Self::no_space(), &e),
            _ => log_detail(Self::database(), &e),
        }
    }
}

impl From<ScanError> for AppError {
    fn from(e: ScanError) -> Self {
        match e {
            ScanError::RootUnavailable { .. } => Self::folder_not_found(),
            ScanError::Store(inner) => inner.into(),
        }
    }
}

impl From<ReadError> for AppError {
    fn from(e: ReadError) -> Self {
        log_detail(Self::folder_not_found(), &e)
    }
}

impl From<EnrollmentError> for AppError {
    fn from(e: EnrollmentError) -> Self {
        match e {
            EnrollmentError::Engine(inner) => log_detail(Self::engine_failed(), &inner),
            EnrollmentError::Store(inner) => inner.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_errors() -> Vec<AppError> {
        vec![
            AppError::busy(),
            AppError::no_project(),
            AppError::folder_not_found(),
            AppError::no_photo_folders(),
            AppError::no_people_folders(),
            AppError::not_running(),
            AppError::models_missing(),
            AppError::engine_failed(),
            AppError::model_mismatch(),
            AppError::not_enough_answers(),
            AppError::no_space(),
            AppError::nothing_to_export(),
            AppError::export_inside_photos(),
            AppError::export_not_writable(),
            AppError::person_not_found(),
            AppError::no_images(),
            AppError::last_photo(),
            AppError::folder_not_allowed(),
            AppError::cannot_open_folder(),
            AppError::cannot_open_page(),
            lumen_export::ExportError::Io {
                context: "write C:/out/Ana/a.jpg".into(),
                message: "Access is denied. (os error 5)".into(),
            }
            .into(),
            AppError::files(),
            AppError::database(),
            AppError::internal(),
            ProjectError::Locked {
                pid: Some(1),
                since: None,
            }
            .into(),
            ProjectError::NotAProject("C:/x".into()).into(),
            ProjectError::AlreadyExists("C:/x".into()).into(),
            ProjectError::Io("create backups: Access is denied. (os error 5)".into()).into(),
            ProjectError::Store(StoreError::Backend("SQLITE_CORRUPT".into())).into(),
            StoreError::Backend("no such table: photos".into()).into(),
        ]
    }

    #[test]
    fn messages_are_plain_sentences_without_jargon_or_internals() {
        let banned = [
            "embedding",
            "threshold",
            "onnx",
            "directml",
            "sqlite",
            "database error",
            "os error",
            "panic",
            "backend",
            "mutex",
            "pid",
            "wal",
            "io error",
            "c:/",
            "unwrap",
        ];
        for error in all_errors() {
            let message = error.message.to_lowercase();
            assert!(
                error.message.ends_with('.') && error.message.starts_with(char::is_uppercase),
                "not a sentence: {}",
                error.message
            );
            for word in banned {
                assert!(
                    !message.contains(word),
                    "{} leaks {word:?}: {}",
                    error.code,
                    error.message
                );
            }
            assert!(
                error.message.len() <= 200,
                "too long to read at a glance: {}",
                error.message
            );
        }
    }

    #[test]
    fn codes_are_stable_snake_case_strings() {
        for error in all_errors() {
            assert!(
                !error.code.is_empty()
                    && error
                        .code
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c == '_'),
                "{}",
                error.code
            );
        }
        assert_eq!(AppError::busy().code, "busy");
        assert_eq!(
            AppError::from(ProjectError::Locked {
                pid: None,
                since: None
            })
            .code,
            "project_locked"
        );
        assert_eq!(
            AppError::from(ProjectError::NotAProject(String::new())).code,
            "not_a_project"
        );
        assert_eq!(
            AppError::from(ScanError::RootUnavailable {
                id: lumen_core::ids::RootId(1),
                label: "usb".into(),
                path: "E:/photos".into()
            })
            .code,
            "folder_not_found"
        );
    }

    #[test]
    fn serializes_as_code_and_message() {
        let json = serde_json::to_value(AppError::busy()).expect("json");
        let object = json.as_object().expect("object");
        assert_eq!(object.len(), 2);
        assert_eq!(object["code"], "busy");
        assert!(object["message"].is_string());
    }
}
