//! Enrollment use case: turn reference photos of a person into gallery samples.

use crate::content_key::ContentKey;
use crate::face::{Embedding, FaceQuality};
use crate::ids::PersonId;
use crate::ports::{DecodedImage, EngineError, FaceEngine, ProjectStore, StoreError};

/// A reference image with a label stored as the sample's source.
#[derive(Clone, Debug)]
pub struct EnrollmentImage {
    /// Where the image came from (file name, capture step, ...).
    pub source: String,
    /// The decoded image.
    pub image: DecodedImage,
}

/// What happened with one enrollment image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFeedback {
    /// Exactly one good face: stored as a sample.
    Accepted,
    /// No face detected.
    NoFace,
    /// More than one face: ambiguous who is who.
    MultipleFaces {
        /// Faces found.
        count: usize,
    },
    /// One face, but too small.
    TooSmall,
}

/// Result of [`enroll_person`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnrollmentReport {
    /// The created person; `None` when no image was accepted (nothing stored).
    pub person: Option<PersonId>,
    /// Feedback per input image, in input order.
    pub feedback: Vec<ImageFeedback>,
}

impl EnrollmentReport {
    /// Number of accepted samples.
    pub fn accepted(&self) -> usize {
        self.feedback
            .iter()
            .filter(|f| **f == ImageFeedback::Accepted)
            .count()
    }
}

/// Enrollment failure (not per-image feedback).
#[derive(Debug, thiserror::Error)]
pub enum EnrollmentError {
    /// The engine failed.
    #[error(transparent)]
    Engine(#[from] EngineError),
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Analyzes every image, accepts those with exactly one good-quality face and
/// stores them as samples of a new person. No person is created if nothing
/// was accepted.
pub fn enroll_person<S, E>(
    store: &S,
    engine: &mut E,
    name: &str,
    group: Option<&str>,
    images: &[EnrollmentImage],
) -> Result<EnrollmentReport, EnrollmentError>
where
    S: ProjectStore + ?Sized,
    E: FaceEngine + ?Sized,
{
    let mut feedback = Vec::with_capacity(images.len());
    let mut accepted = Vec::new();
    for (i, item) in images.iter().enumerate() {
        let mut faces = engine.analyze(&item.image)?;
        let fb = match faces.len() {
            0 => ImageFeedback::NoFace,
            1 if faces[0].quality == FaceQuality::LowQuality => ImageFeedback::TooSmall,
            1 => {
                accepted.push((i, faces.remove(0)));
                ImageFeedback::Accepted
            }
            count => ImageFeedback::MultipleFaces { count },
        };
        feedback.push(fb);
    }
    if accepted.is_empty() {
        return Ok(EnrollmentReport {
            person: None,
            feedback,
        });
    }
    let person = store.add_person(name, group)?;
    for (i, face) in accepted {
        store.add_enrollment_sample(person, &face.embedding, &images[i].source)?;
    }
    Ok(EnrollmentReport {
        person: Some(person),
        feedback,
    })
}

// ------------------------------------------------- re-enrolling by folder id

/// Storage for enrollment that can be repeated: people are found again by the
/// id of their enrollment folder (`001` in `001_Ana_Perez`) and samples are
/// idempotent by the content key of the image file.
pub trait EnrollmentStore: ProjectStore {
    /// The person enrolled from folder id `folder_ref`. When none has that id
    /// yet, a person enrolled earlier without one and with the same name
    /// (case-insensitive) is adopted: it gets `folder_ref` and is returned.
    fn find_person_for_folder(
        &self,
        folder_ref: &str,
        name: &str,
    ) -> Result<Option<PersonId>, StoreError>;

    /// Creates a person tied to the enrollment folder id `folder_ref`.
    fn add_person_with_ref(
        &self,
        name: &str,
        group: Option<&str>,
        folder_ref: &str,
    ) -> Result<PersonId, StoreError>;

    /// True when `person` already has a sample from an image with this key.
    fn has_enrollment_sample(&self, person: PersonId, key: &ContentKey)
    -> Result<bool, StoreError>;

    /// Records a sample unless `person` already has one with this key.
    /// Returns whether it was added.
    fn add_keyed_enrollment_sample(
        &self,
        person: PersonId,
        embedding: &Embedding,
        source: &str,
        key: &ContentKey,
    ) -> Result<bool, StoreError>;
}

/// A reference image from an enrollment folder.
#[derive(Clone, Debug)]
pub struct FolderImage {
    /// Where the image came from (stored as the sample's source).
    pub source: String,
    /// Content key of the image file (idempotency).
    pub content_key: ContentKey,
    /// The decoded image.
    pub image: DecodedImage,
}

/// What happened with one image of a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageOutcome {
    /// Analyzed; stored as a sample when `Accepted`.
    Analyzed(ImageFeedback),
    /// The person already has a sample from this exact file.
    AlreadyEnrolled,
}

/// Result of [`enroll_folder_person`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderEnrollmentReport {
    /// The person the samples went to; `None` when there was no existing
    /// person and nothing was accepted (nothing stored).
    pub person: Option<PersonId>,
    /// True when the person was created by this call.
    pub created: bool,
    /// Outcome per input image, in input order.
    pub outcomes: Vec<ImageOutcome>,
}

impl FolderEnrollmentReport {
    /// Number of new samples stored.
    pub fn accepted(&self) -> usize {
        self.count(ImageOutcome::Analyzed(ImageFeedback::Accepted))
    }

    /// Number of images skipped because they were enrolled before.
    pub fn already_enrolled(&self) -> usize {
        self.count(ImageOutcome::AlreadyEnrolled)
    }

    fn count(&self, wanted: ImageOutcome) -> usize {
        self.outcomes.iter().filter(|o| **o == wanted).count()
    }
}

/// Enrolls the images of folder `folder_ref` for `name`: adds them to the
/// person already enrolled from that folder (or created before under that
/// name), or creates the person when at least one image is accepted. Images
/// already enrolled (same content key) are skipped without analysis, so
/// running it twice changes nothing.
pub fn enroll_folder_person<S, E>(
    store: &S,
    engine: &mut E,
    folder_ref: &str,
    name: &str,
    group: Option<&str>,
    images: &[FolderImage],
) -> Result<FolderEnrollmentReport, EnrollmentError>
where
    S: EnrollmentStore + ?Sized,
    E: FaceEngine + ?Sized,
{
    let existing = store.find_person_for_folder(folder_ref, name)?;
    let mut outcomes = Vec::with_capacity(images.len());
    let mut accepted = Vec::new();
    for (i, item) in images.iter().enumerate() {
        if let Some(person) = existing
            && store.has_enrollment_sample(person, &item.content_key)?
        {
            outcomes.push(ImageOutcome::AlreadyEnrolled);
            continue;
        }
        let mut faces = engine.analyze(&item.image)?;
        let feedback = match faces.len() {
            0 => ImageFeedback::NoFace,
            1 if faces[0].quality == FaceQuality::LowQuality => ImageFeedback::TooSmall,
            1 => {
                accepted.push((i, faces.remove(0)));
                ImageFeedback::Accepted
            }
            count => ImageFeedback::MultipleFaces { count },
        };
        outcomes.push(ImageOutcome::Analyzed(feedback));
    }
    if accepted.is_empty() {
        return Ok(FolderEnrollmentReport {
            person: existing,
            created: false,
            outcomes,
        });
    }
    let (person, created) = match existing {
        Some(p) => (p, false),
        None => (store.add_person_with_ref(name, group, folder_ref)?, true),
    };
    for (i, face) in accepted {
        let item = &images[i];
        let added = store.add_keyed_enrollment_sample(
            person,
            &face.embedding,
            &item.source,
            &item.content_key,
        )?;
        if !added {
            // The same file appeared twice in this batch.
            outcomes[i] = ImageOutcome::AlreadyEnrolled;
        }
    }
    Ok(FolderEnrollmentReport {
        person: Some(person),
        created,
        outcomes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeEngine, FakeStore, face, image_named};

    fn folder_img(name: &str) -> FolderImage {
        FolderImage {
            source: name.to_owned(),
            content_key: ContentKey::from_bytes(*blake3::hash(name.as_bytes()).as_bytes()),
            image: image_named(name),
        }
    }

    #[test]
    fn folder_enrollment_creates_the_person_once_and_adds_to_them_later() {
        let store = FakeStore::new();
        let mut engine = FakeEngine::new();
        let first = enroll_folder_person(
            &store,
            &mut engine,
            "001",
            "Ana Perez",
            None,
            &[folder_img("a.jpg")],
        )
        .expect("first");
        assert!(first.created);
        let ana = first.person.expect("person");
        assert_eq!(first.accepted(), 1);

        // Same folder id again with one old and one new image.
        let second = enroll_folder_person(
            &store,
            &mut engine,
            "001",
            "Ana Perez",
            None,
            &[folder_img("a.jpg"), folder_img("b.jpg")],
        )
        .expect("second");
        assert!(!second.created);
        assert_eq!(second.person, Some(ana));
        assert_eq!(
            second.outcomes,
            vec![
                ImageOutcome::AlreadyEnrolled,
                ImageOutcome::Analyzed(ImageFeedback::Accepted)
            ]
        );
        assert_eq!(store.person_count(), 1);
        assert_eq!(store.sample_sources().len(), 2);
    }

    #[test]
    fn folder_enrollment_is_idempotent_and_skips_analysis_of_known_files() {
        let store = FakeStore::new();
        let mut engine = FakeEngine::new();
        let images = [folder_img("a.jpg"), folder_img("b.jpg")];
        enroll_folder_person(&store, &mut engine, "001", "Ana", None, &images).expect("first");
        // A failing engine proves known files are not analyzed again.
        let mut broken = FakeEngine::new().failing_on("a.jpg").failing_on("b.jpg");
        let again =
            enroll_folder_person(&store, &mut broken, "001", "Ana", None, &images).expect("second");
        assert_eq!(again.already_enrolled(), 2);
        assert_eq!(again.accepted(), 0);
        assert_eq!(store.sample_sources().len(), 2);
    }

    #[test]
    fn a_duplicate_file_inside_one_batch_is_stored_once() {
        let store = FakeStore::new();
        let mut engine = FakeEngine::new();
        let images = [folder_img("a.jpg"), folder_img("a.jpg")];
        let report =
            enroll_folder_person(&store, &mut engine, "001", "Ana", None, &images).expect("enroll");
        assert_eq!(report.accepted(), 1);
        assert_eq!(report.already_enrolled(), 1);
        assert_eq!(store.sample_sources().len(), 1);
    }

    #[test]
    fn folder_enrollment_adopts_a_person_enrolled_before_by_name() {
        let store = FakeStore::new();
        let legacy = store.add_person("ana perez", None).expect("legacy person");
        let mut engine = FakeEngine::new();
        let report = enroll_folder_person(
            &store,
            &mut engine,
            "001",
            "Ana Perez",
            None,
            &[folder_img("a.jpg")],
        )
        .expect("enroll");
        assert_eq!(report.person, Some(legacy));
        assert!(!report.created);
        assert_eq!(store.person_count(), 1);
        // Now found by id even under another name.
        assert_eq!(
            store
                .find_person_for_folder("001", "Someone Else")
                .expect("find"),
            Some(legacy)
        );
    }

    #[test]
    fn different_folder_ids_are_different_people_even_with_the_same_name() {
        let store = FakeStore::new();
        let mut engine = FakeEngine::new();
        let a = enroll_folder_person(
            &store,
            &mut engine,
            "001",
            "Ana",
            None,
            &[folder_img("a.jpg")],
        )
        .expect("a");
        let b = enroll_folder_person(
            &store,
            &mut engine,
            "002",
            "Ana",
            None,
            &[folder_img("b.jpg")],
        )
        .expect("b");
        assert_ne!(a.person, b.person);
        assert_eq!(store.person_count(), 2);
    }

    #[test]
    fn folder_enrollment_with_nothing_accepted_creates_nobody() {
        let store = FakeStore::new();
        let mut engine = FakeEngine::new().with_faces("none.jpg", vec![]);
        let report = enroll_folder_person(
            &store,
            &mut engine,
            "001",
            "Ana",
            None,
            &[folder_img("none.jpg")],
        )
        .expect("enroll");
        assert_eq!(report.person, None);
        assert!(!report.created);
        assert_eq!(store.person_count(), 0);
    }

    fn img(name: &str) -> EnrollmentImage {
        EnrollmentImage {
            source: name.to_owned(),
            image: image_named(name),
        }
    }

    #[test]
    fn accepts_single_good_face_and_stores_sample() {
        let store = FakeStore::new();
        let mut engine = FakeEngine::new();
        let report = enroll_person(&store, &mut engine, "Ana", Some("A"), &[img("a.jpg")])
            .expect("enrollment");
        assert_eq!(report.feedback, vec![ImageFeedback::Accepted]);
        assert_eq!(report.accepted(), 1);
        let person = report.person.expect("person created");
        assert_eq!(store.sample_sources(), vec![(person, "a.jpg".to_owned())]);
    }

    #[test]
    fn reports_per_image_feedback() {
        let store = FakeStore::new();
        let mut engine = FakeEngine::new()
            .with_faces("none.jpg", vec![])
            .with_faces(
                "two.jpg",
                vec![face(&[1.0, 0.0], 100.0), face(&[0.0, 1.0], 100.0)],
            )
            .with_faces("small.jpg", vec![face(&[1.0, 0.0], 20.0)]);
        let images = [
            img("ok.jpg"),
            img("none.jpg"),
            img("two.jpg"),
            img("small.jpg"),
        ];
        let report = enroll_person(&store, &mut engine, "Ana", None, &images).expect("enrollment");
        assert_eq!(
            report.feedback,
            vec![
                ImageFeedback::Accepted,
                ImageFeedback::NoFace,
                ImageFeedback::MultipleFaces { count: 2 },
                ImageFeedback::TooSmall,
            ]
        );
        assert_eq!(store.sample_sources().len(), 1);
    }

    #[test]
    fn no_person_created_when_nothing_accepted() {
        let store = FakeStore::new();
        let mut engine = FakeEngine::new().with_faces("none.jpg", vec![]);
        let report = enroll_person(&store, &mut engine, "Ana", None, &[img("none.jpg")])
            .expect("enrollment");
        assert_eq!(report.person, None);
        assert_eq!(store.person_count(), 0);
    }

    #[test]
    fn engine_failure_is_an_error_and_stores_nothing() {
        let store = FakeStore::new();
        let mut engine = FakeEngine::new().failing_on("bad.jpg");
        let err = enroll_person(
            &store,
            &mut engine,
            "Ana",
            None,
            &[img("ok.jpg"), img("bad.jpg")],
        );
        assert!(matches!(err, Err(EnrollmentError::Engine(_))));
        assert_eq!(store.person_count(), 0);
    }
}
