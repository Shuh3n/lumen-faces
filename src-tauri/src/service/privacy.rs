//! Privacy: forgetting the face data of a whole project, or of one person.
//!
//! Both are irreversible and take the job slot, so nothing is being written to the same data
//! while it is deleted. The window asks the person to confirm before it calls them.

use std::path::Path;

use lumen_core::ids::PersonId;
use lumen_engine::thumbs::ThumbCache;

use super::AppService;
use super::error::AppError;
use super::types::{DeletedPersonDto, JobKind, PurgeSummaryDto};

impl AppService {
    /// Deletes everything that recognizes a face: the faces found in the photos, the reference
    /// photos of the people, the decisions made on them, the small face pictures and every old
    /// backup that holds the same data. Photos, exported files and the people's names stay.
    /// `busy` while any job runs.
    pub fn purge_biometrics(&self) -> Result<PurgeSummaryDto, AppError> {
        let project = self.project()?;
        let _slot = self.inline_job(JobKind::Privacy)?;
        let purged = project.purge_biometrics()?;
        super::people::remove_all_copies(project.dir());
        // The pictures of faces the review screens cut out are cached apart from the project's
        // own `cache/faces`: they identify people just as well, so they go too (the whole
        // thumbnail cache is rebuilt on demand).
        let cache = ThumbCache::new(project.dir().join("cache").join("thumbs"));
        let cached = count_files(cache.dir());
        cache.clear().map_err(|e| {
            eprintln!("lumen: could not clear the thumbnail cache: {e}");
            AppError::files()
        })?;
        Ok(PurgeSummaryDto {
            faces: purged.store.faces,
            reference_photos: purged.store.enrollment_samples,
            backups_removed: purged.store.backups_removed,
            thumbnails_removed: purged.thumbnails_removed + cached,
            fresh_backup: purged.store.fresh_backup,
        })
    }

    /// Removes one person (name, reference photos, decisions about them), then sorts the faces
    /// again so the ones that were theirs are asked about or left unknown. Exported files are
    /// not touched.
    pub fn delete_person(&self, person: i64) -> Result<DeletedPersonDto, AppError> {
        let project = self.project()?;
        let _slot = self.inline_job(JobKind::Privacy)?;
        let store = project.store();
        if !store.people()?.iter().any(|p| p.id == PersonId(person)) {
            return Err(AppError::person_not_found());
        }
        let name = store
            .people()?
            .into_iter()
            .find(|p| p.id == PersonId(person))
            .map(|p| p.name);
        let deleted = store.delete_person(PersonId(person))?;
        if let Some(name) = name {
            super::people::remove_person_copies(project.dir(), &name);
        }
        let matching = self.rematch_now(&project)?;
        Ok(DeletedPersonDto {
            reference_photos: deleted.samples,
            faces_released: deleted.decisions,
            matching,
        })
    }
}

/// Files under `dir`, at any depth (0 when it does not exist).
fn count_files(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| {
            let path = entry.path();
            if path.is_dir() { count_files(&path) } else { 1 }
        })
        .sum()
}
