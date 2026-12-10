//! Unnamed people: the faces nobody enrolled, grouped by similarity (see
//! `lumen_core::unnamed`), shown on the results screen, given a name on request and exported
//! next to everybody else.
//!
//! Groups are never stored: they are recomputed from the cached embeddings. Only the letters
//! are remembered (per face, schema v5), so a group keeps its letter when others are named or
//! new groups appear. A group becomes a real person only when somebody names it.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::OnceLock;

use lumen_core::export::{
    ExportCounts, ExportItem, ExportPhoto, ExportRun, ExportRunId, ExportStore, NewExportItem,
    UNIDENTIFIED_PERSON,
};
use lumen_core::face::Embedding;
use lumen_core::ids::{FaceId, PersonId, PhotoId, RootId};
use lumen_core::ports::{ProjectStore, StoreError};
use lumen_core::review::effective_policy;
use lumen_core::unnamed::{
    GroupingStore, UnnamedPeople, letter_label, unnamed_people as sort_unnamed,
};
use lumen_store::SqliteStore;

use super::error::AppError;
use super::types::{NamedPersonDto, UnnamedPeopleDto, UnnamedPersonDto};
use super::{AppService, JobKind};

/// At most this many faces of a group are kept as the new person's reference samples: enough
/// to cover how they look, few enough to keep matching fast.
const MAX_SAMPLES: usize = 60;
/// What the samples of a named group are recorded as.
const SAMPLE_SOURCE: &str = "unnamed-group";

/// `n` items of `items` spread evenly over the list, always including the first.
fn spread<T: Copy>(items: &[T], n: usize) -> Vec<T> {
    if items.len() <= n || n == 0 {
        return items.to_vec();
    }
    (0..n).map(|i| items[i * items.len() / n]).collect()
}

fn sorted_unnamed(store: &SqliteStore) -> Result<UnnamedPeople, StoreError> {
    let policy = effective_policy(store, store.active_model()?.as_deref())?;
    lumen_core::unnamed::unnamed_people_with_letters(store, policy.t_high)
}

impl AppService {
    /// The faces nobody enrolled: the people who show up in several photos (lettered, biggest
    /// first) and how many photos hold a face nobody could place.
    pub fn unnamed_people(&self) -> Result<UnnamedPeopleDto, AppError> {
        let project = self.project()?;
        let found = sorted_unnamed(project.store())?;
        Ok(UnnamedPeopleDto {
            people: found
                .groups
                .iter()
                .map(|group| UnnamedPersonDto {
                    key: group.key.0,
                    letter: letter_label(group.letter),
                    photo_count: group.photos.len(),
                    face_count: group.faces.len(),
                    representative_face_id: group.key.0,
                })
                .collect(),
            unidentified_photos: found.unidentified_photos.len(),
        })
    }

    /// Turns an unnamed person into a real one: their faces become the person's reference
    /// samples and every photo is sorted again, so the rest of their photos are found too. A
    /// name that is already in the project adds the faces to that person instead of making a
    /// second one.
    pub fn name_unnamed_person(&self, key: i64, name: &str) -> Result<NamedPersonDto, AppError> {
        let project = self.project()?;
        let _slot = self.inline_job(JobKind::Match)?;
        let name = name.trim();
        if name.is_empty() {
            return Err(AppError::name_required());
        }
        let store = project.store();
        let policy = effective_policy(store, store.active_model()?.as_deref())?;
        let faces = store.unknown_faces_for_grouping()?;
        let found = sort_unnamed(&faces, policy.t_high);
        let group = found
            .groups
            .iter()
            .find(|g| g.key.0 == key)
            .ok_or_else(AppError::unnamed_not_found)?;
        let embeddings: HashMap<FaceId, &Embedding> =
            faces.iter().map(|f| (f.face, &f.embedding)).collect();

        let existing = store
            .people()?
            .into_iter()
            .find(|p| p.name.trim().to_lowercase() == name.to_lowercase());
        let person = match existing {
            Some(person) => person.id,
            None => store.add_person(name, None)?,
        };
        for face in spread(&group.faces, MAX_SAMPLES) {
            if let Some(embedding) = embeddings.get(&face) {
                store.add_enrollment_sample(person, embedding, SAMPLE_SOURCE)?;
            }
        }
        Ok(NamedPersonDto {
            person_id: person.0,
            matching: self.rematch_now(&project)?,
        })
    }
}

// ------------------------------------------------------------------- export

/// Folder and display names of the people nobody named, in the language of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Language {
    Spanish,
    English,
}

impl Language {
    /// `es`, `es-MX`... are Spanish; anything else is English.
    pub(super) fn parse(text: &str) -> Self {
        if text.trim().to_ascii_lowercase().starts_with("es") {
            Self::Spanish
        } else {
            Self::English
        }
    }

    fn unnamed(self, letter: &str) -> String {
        match self {
            Self::Spanish => format!("Persona {letter}"),
            Self::English => format!("Person {letter}"),
        }
    }

    fn unidentified(self) -> &'static str {
        match self {
            Self::Spanish => "Sin identificar",
            Self::English => "Unidentified",
        }
    }
}

/// The export plan gives the people nobody named negative ids, which are never rows of
/// `people`: "unidentified" is -1, the unnamed person with letter index `i` is `-(i + 2)`.
const UNIDENTIFIED: PersonId = UNIDENTIFIED_PERSON;

fn unnamed_person_id(index: usize) -> PersonId {
    PersonId(-(i64::try_from(index).unwrap_or(i64::MAX - 2) + 2))
}

struct Extra {
    /// Synthetic people, in the order they are listed (unnamed by letter, then unidentified).
    people: Vec<(PersonId, String)>,
    photos: BTreeMap<PersonId, Vec<PhotoId>>,
}

/// The project as the export sees it: everybody enrolled plus the people nobody named and the
/// unidentified, as if they were enrolled too. Everything else is the store's own. The groups
/// are worked out the first time they are needed, and only once.
pub(super) struct ExportView<'a> {
    store: &'a SqliteStore,
    language: Language,
    extra: OnceLock<Extra>,
}

impl<'a> ExportView<'a> {
    pub(super) fn new(store: &'a SqliteStore, language: &str) -> Self {
        Self {
            store,
            language: Language::parse(language),
            extra: OnceLock::new(),
        }
    }

    fn extra(&self) -> Result<&Extra, StoreError> {
        if let Some(extra) = self.extra.get() {
            return Ok(extra);
        }
        let found = sorted_unnamed(self.store)?;
        let mut people = Vec::new();
        let mut photos = BTreeMap::new();
        for group in &found.groups {
            let id = unnamed_person_id(group.letter);
            people.push((id, self.language.unnamed(&letter_label(group.letter))));
            photos.insert(id, group.photos.clone());
        }
        if !found.unidentified_photos.is_empty() {
            people.push((UNIDENTIFIED, self.language.unidentified().to_owned()));
            photos.insert(UNIDENTIFIED, found.unidentified_photos);
        }
        Ok(self.extra.get_or_init(|| Extra { people, photos }))
    }
}

impl ExportStore for ExportView<'_> {
    fn export_people(&self) -> Result<Vec<(PersonId, String)>, StoreError> {
        let mut people = self.store.export_people()?;
        people.extend(self.extra()?.people.iter().cloned());
        Ok(people)
    }

    fn exportable_photos(&self, person: PersonId) -> Result<Vec<ExportPhoto>, StoreError> {
        if person.0 >= 0 {
            return self.store.exportable_photos(person);
        }
        let mut out = Vec::new();
        for id in self.extra()?.photos.get(&person).into_iter().flatten() {
            if let Some(photo) = self.store.photo(*id)? {
                out.push(ExportPhoto {
                    photo_id: photo.id,
                    content_key: photo.content_key,
                    root_id: photo.root_id,
                    rel_path: photo.rel_path,
                });
            }
        }
        Ok(out)
    }

    fn export_root_paths(&self) -> Result<Vec<(RootId, PathBuf)>, StoreError> {
        self.store.export_root_paths()
    }

    fn open_export_run(
        &self,
        out_dir: &str,
        options: &str,
    ) -> Result<Option<ExportRun>, StoreError> {
        self.store.open_export_run(out_dir, options)
    }

    fn previous_export_fingerprint(
        &self,
        out_dir: &str,
        target_path: &str,
    ) -> Result<Option<String>, StoreError> {
        self.store.previous_export_fingerprint(out_dir, target_path)
    }

    fn create_export_run(
        &self,
        out_dir: &str,
        options: &str,
        items: Vec<NewExportItem>,
    ) -> Result<ExportRun, StoreError> {
        self.store.create_export_run(out_dir, options, items)
    }

    fn retry_failed_export_items(&self, run: ExportRunId) -> Result<usize, StoreError> {
        self.store.retry_failed_export_items(run)
    }

    fn pending_export_items(
        &self,
        run: ExportRunId,
        after: Option<i64>,
        limit: usize,
    ) -> Result<Vec<ExportItem>, StoreError> {
        self.store.pending_export_items(run, after, limit)
    }

    fn mark_export_item_done(&self, item: i64) -> Result<(), StoreError> {
        self.store.mark_export_item_done(item)
    }

    fn mark_export_item_failed(&self, item: i64, error: &str) -> Result<(), StoreError> {
        self.store.mark_export_item_failed(item, error)
    }

    fn export_counts(&self, run: ExportRunId) -> Result<ExportCounts, StoreError> {
        self.store.export_counts(run)
    }

    fn export_items(&self, run: ExportRunId) -> Result<Vec<ExportItem>, StoreError> {
        self.store.export_items(run)
    }

    fn finish_export_run(&self, run: ExportRunId) -> Result<(), StoreError> {
        self.store.finish_export_run(run)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spread_keeps_short_lists_and_samples_long_ones_evenly() {
        assert_eq!(spread(&[1, 2, 3], 5), vec![1, 2, 3]);
        let long: Vec<usize> = (0..100).collect();
        let picked = spread(&long, 4);
        assert_eq!(picked, vec![0, 25, 50, 75]);
        assert_eq!(spread(&long, 0).len(), 100);
    }

    #[test]
    fn the_language_is_read_from_the_start_of_its_tag() {
        assert_eq!(Language::parse("es"), Language::Spanish);
        assert_eq!(Language::parse("es-MX"), Language::Spanish);
        assert_eq!(Language::parse("en"), Language::English);
        assert_eq!(Language::parse(""), Language::English);
    }

    #[test]
    fn synthetic_ids_are_negative_and_distinct() {
        assert_eq!(unnamed_person_id(0), PersonId(-2));
        assert_eq!(unnamed_person_id(1), PersonId(-3));
        assert_ne!(unnamed_person_id(0), UNIDENTIFIED);
    }
}
