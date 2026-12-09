//! Review use cases: the queue of faces a human must look at, per-person
//! galleries, user decisions with undo, and calibration. Pure: the
//! adapters implement [`ReviewStore`].

use crate::calibration::{LabeledScores, suggest_thresholds};
use crate::face::{BoundingBox, FaceQuality};
use crate::ids::{FaceId, PersonId, PhotoId};
use crate::matching::MatchPolicy;
use crate::ports::{ProjectStore, StoreError};
use crate::thresholds::provisional_policy;

/// The kind of the current decision of a face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DecisionKind {
    /// Confident automatic match.
    Auto,
    /// Waiting for a human.
    Review,
    /// No plausible match.
    Unknown,
    /// A human picked the person.
    Manual,
    /// A human said "none of the above / not this person".
    Rejected,
}

/// One suggested person for a face.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    /// The person.
    pub person: PersonId,
    /// Their display name.
    pub name: String,
    /// Match score.
    pub score: f32,
}

/// A face waiting for a human decision.
#[derive(Clone, Debug, PartialEq)]
pub struct ReviewItem {
    /// The face.
    pub face_id: FaceId,
    /// Its photo.
    pub photo_id: PhotoId,
    /// Face box in the coordinates of the decoded photo.
    pub bbox: BoundingBox,
    /// Face quality (low-quality faces always land here).
    pub quality: FaceQuality,
    /// `Review` or `Unknown`.
    pub decision: DecisionKind,
    /// Up to 3 suggestions, best first.
    pub candidates: Vec<Candidate>,
}

/// One page of the review queue.
#[derive(Clone, Debug, PartialEq)]
pub struct ReviewPage {
    /// Items of this page, in queue order.
    pub items: Vec<ReviewItem>,
    /// Size of the whole queue (not just this page).
    pub total: usize,
}

/// A face assigned to a person.
#[derive(Clone, Debug, PartialEq)]
pub struct GalleryItem {
    /// The face.
    pub face_id: FaceId,
    /// Its photo.
    pub photo_id: PhotoId,
    /// Face box in the coordinates of the decoded photo.
    pub bbox: BoundingBox,
    /// Face quality.
    pub quality: FaceQuality,
    /// `Auto` or `Manual`.
    pub source: DecisionKind,
    /// Match score, when known.
    pub score: Option<f32>,
}

/// One page of a person's gallery.
#[derive(Clone, Debug, PartialEq)]
pub struct GalleryPage {
    /// Items of this page.
    pub items: Vec<GalleryItem>,
    /// Faces assigned to the person (not just this page).
    pub total: usize,
}

/// What the user does with a face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserDecision {
    /// "This is that person": confirms a suggestion or reassigns to anyone.
    Confirm(PersonId),
    /// "Not this person / nobody on the list". Also removes a wrong photo
    /// from a gallery.
    Reject,
    /// "Decide later": the face moves to the end of the queue.
    Skip,
}

/// Review, decisions, undo and calibration storage.
///
/// Rules every implementation upholds:
/// - A human decision (`Confirm` or `Reject`) is never overwritten by
///   automatic matching; the face leaves `faces_for_matching`.
/// - Every user decision is recorded so [`ReviewStore::undo`] can revert it,
///   even after a restart. Automatic matching never enters the undo stack.
/// - A decision that changes nothing (same person again, rejecting a rejected
///   face, skipping a face that is not in the queue) is a silent no-op.
pub trait ReviewStore: ProjectStore {
    /// The review queue: faces whose decision is `Review` (and `Unknown` when
    /// `include_unknown`), skipped faces last, then grouped by top
    /// candidate, best score first. Stable between calls when nothing changes.
    fn review_queue(
        &self,
        include_unknown: bool,
        offset: usize,
        limit: usize,
    ) -> Result<ReviewPage, StoreError>;

    /// Faces assigned to `person` (automatic and manual). Automatic first,
    /// weakest score first, so the likeliest mistakes are seen early.
    fn person_gallery(
        &self,
        person: PersonId,
        offset: usize,
        limit: usize,
    ) -> Result<GalleryPage, StoreError>;

    /// Applies a user decision. Errors when the face or person is unknown.
    fn decide(&self, face: FaceId, decision: UserDecision) -> Result<(), StoreError>;

    /// Reverts the last `n` user decisions, newest first. Returns the faces
    /// touched, in the order they were reverted (fewer than `n` when the
    /// stack is shorter).
    fn undo(&self, n: usize) -> Result<Vec<FaceId>, StoreError>;

    /// How many user decisions can still be undone.
    fn undo_depth(&self) -> Result<usize, StoreError>;

    /// Scores of the manual confirmations (positives) and rejections
    /// (negatives), for calibration.
    fn labeled_scores(&self) -> Result<LabeledScores, StoreError>;

    /// The project's thresholds, when calibrated or set by the user.
    fn thresholds(&self) -> Result<Option<MatchPolicy>, StoreError>;

    /// Stores the project's thresholds.
    fn set_thresholds(&self, policy: &MatchPolicy) -> Result<(), StoreError>;

    /// Forgets the project's thresholds (back to the provisional defaults).
    fn clear_thresholds(&self) -> Result<(), StoreError>;
}

/// The policy matching must use: the project's stored thresholds, else the
/// provisional defaults of the active model.
pub fn effective_policy<S: ReviewStore + ?Sized>(
    store: &S,
    active_model: Option<&str>,
) -> Result<MatchPolicy, StoreError> {
    Ok(store
        .thresholds()?
        .unwrap_or_else(|| provisional_policy(active_model)))
}

/// A calibration proposal, not yet applied.
pub fn suggest_policy<S: ReviewStore + ?Sized>(
    store: &S,
    active_model: Option<&str>,
) -> Result<Option<MatchPolicy>, StoreError> {
    let current = effective_policy(store, active_model)?;
    let labels = store.labeled_scores()?;
    Ok(suggest_thresholds(&labels).map(|s| MatchPolicy {
        t_high: s.t_high,
        t_low: s.t_low,
        margin: current.margin,
    }))
}

/// Computes the suggestion and stores it as the project's thresholds.
/// Returns the stored policy, or `None` when there were too few labels
/// (nothing is changed then).
pub fn calibrate<S: ReviewStore + ?Sized>(
    store: &S,
    active_model: Option<&str>,
) -> Result<Option<MatchPolicy>, StoreError> {
    let Some(policy) = suggest_policy(store, active_model)? else {
        return Ok(None);
    };
    store.set_thresholds(&policy)?;
    Ok(Some(policy))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeStore;

    fn policy(t_high: f32, t_low: f32, margin: f32) -> MatchPolicy {
        MatchPolicy::new(t_high, t_low, margin).expect("valid policy")
    }

    #[test]
    fn effective_policy_falls_back_to_provisional_then_uses_stored() {
        let store = FakeStore::new();
        assert_eq!(
            effective_policy(&store, None).expect("policy"),
            provisional_policy(None)
        );
        store.set_thresholds(&policy(0.7, 0.4, 0.1)).expect("set");
        assert_eq!(
            effective_policy(&store, None).expect("policy"),
            policy(0.7, 0.4, 0.1)
        );
        store.clear_thresholds().expect("clear");
        assert_eq!(
            effective_policy(&store, None).expect("policy"),
            provisional_policy(None)
        );
    }

    #[test]
    fn calibrate_needs_enough_labels_and_changes_nothing_otherwise() {
        let store = FakeStore::new();
        assert_eq!(calibrate(&store, None).expect("calibrate"), None);
        assert_eq!(store.thresholds().expect("thresholds"), None);
    }
}
