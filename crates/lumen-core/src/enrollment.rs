//! Enrollment use case: turn reference photos of a person into gallery samples.

use crate::face::FaceQuality;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeEngine, FakeStore, face, image_named};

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
