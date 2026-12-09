//! Rematch use case: re-run matching over cached embeddings. No engine, no photos.

use crate::matching::{MatchDecision, MatchPolicy, decide};
use crate::ports::{ProjectStore, StoreError};

/// How many faces landed in each bucket.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RematchSummary {
    /// Auto-assigned.
    pub auto: usize,
    /// Sent to review.
    pub review: usize,
    /// Unknown.
    pub unknown: usize,
}

/// Matches every face without a manual decision against the current gallery
/// and saves the decisions (the store never overwrites manual ones).
pub fn rematch<S: ProjectStore + ?Sized>(
    store: &S,
    policy: &MatchPolicy,
) -> Result<RematchSummary, StoreError> {
    let gallery = store.gallery()?;
    let faces = store.faces_for_matching()?;
    let mut summary = RematchSummary::default();
    let mut decisions = Vec::with_capacity(faces.len());
    for (id, embedding, quality) in faces {
        let decision = decide(&embedding, quality, &gallery, policy);
        match decision {
            MatchDecision::Auto { .. } => summary.auto += 1,
            MatchDecision::Review { .. } => summary.review += 1,
            MatchDecision::Unknown { .. } => summary.unknown += 1,
        }
        decisions.push((id, decision));
    }
    store.save_decisions(decisions)?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::face::Embedding;
    use crate::ids::PersonId;
    use crate::ports::ProjectStore;
    use crate::testing::{FakeStore, face};

    fn policy() -> MatchPolicy {
        MatchPolicy::new(0.8, 0.5, 0.1).expect("valid policy")
    }

    fn store_with_faces() -> FakeStore {
        let store = FakeStore::new();
        let a = store.add_photo("a.jpg");
        let b = store.add_photo("b.jpg");
        store.claim_next(None, 10).expect("claim");
        store
            .complete(a, vec![face(&[1.0, 0.0], 100.0)], "m")
            .expect("complete");
        store
            .complete(b, vec![face(&[0.0, 1.0], 100.0)], "m")
            .expect("complete");
        store
    }

    fn enroll(store: &FakeStore, values: &[f32]) -> PersonId {
        let p = store.add_person("Ana", None).expect("person");
        store
            .add_enrollment_sample(p, &Embedding::new(values.to_vec()).expect("valid"), "s")
            .expect("sample");
        p
    }

    #[test]
    fn decides_every_face_and_summarizes() {
        let store = store_with_faces();
        let ana = enroll(&store, &[1.0, 0.0]);
        let summary = rematch(&store, &policy()).expect("rematch");
        assert_eq!(
            summary,
            RematchSummary {
                auto: 1,
                review: 0,
                unknown: 1
            }
        );
        let faces = store.faces();
        assert!(matches!(
            store.decision(faces[0].id),
            Some(MatchDecision::Auto { person, .. }) if person == ana
        ));
        assert!(matches!(
            store.decision(faces[1].id),
            Some(MatchDecision::Unknown { .. })
        ));
    }

    #[test]
    fn never_overwrites_manual_decisions() {
        let store = store_with_faces();
        let ana = enroll(&store, &[1.0, 0.0]);
        let first = store.faces()[0].id;
        let other = PersonId(99);
        store.set_manual(first, other);

        let summary = rematch(&store, &policy()).expect("rematch");

        assert_eq!(
            summary.auto + summary.review + summary.unknown,
            1,
            "manual face skipped"
        );
        assert_eq!(store.manual(first), Some(other));
        assert_eq!(store.decision(first), None);
        let _ = ana;
    }

    #[test]
    fn store_itself_refuses_to_overwrite_manual() {
        let store = store_with_faces();
        let first = store.faces()[0].id;
        store.set_manual(first, PersonId(5));
        store
            .save_decisions(vec![(first, MatchDecision::Unknown { best: None })])
            .expect("save");
        assert_eq!(store.decision(first), None);
    }

    #[test]
    fn empty_gallery_marks_everything_unknown() {
        let store = store_with_faces();
        let summary = rematch(&store, &policy()).expect("rematch");
        assert_eq!(
            summary,
            RematchSummary {
                auto: 0,
                review: 0,
                unknown: 2
            }
        );
    }
}
