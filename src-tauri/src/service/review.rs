//! Review, people gallery and calibration: short synchronous use cases over the core's
//! `ReviewStore`. Answers (`decide_face`, `undo_decisions`) are quick database writes, so they
//! do not take the job slot: a person can keep reviewing while photos are still processed.
//! Changing the strictness re-runs matching, so those two do take it.

use std::collections::HashMap;

use lumen_core::calibration::MIN_LABELS;
use lumen_core::face::FaceQuality;
use lumen_core::ids::{FaceId, PersonId};
use lumen_core::matching::MatchPolicy;
use lumen_core::review::{
    DecisionKind, ReviewItem, ReviewStore, UserDecision, calibrate, effective_policy,
    suggest_policy,
};
use lumen_store::SqliteStore;

use super::error::AppError;
use super::types::{
    CalibrationDto, CandidateDto, FaceDecision, GalleryItemDto, GalleryPageDto, MatchSummary,
    PersonDto, ReviewItemDto, ReviewPageDto, Strictness, UndoResultDto,
};
use super::{AppService, JobKind};

/// Pages are small on purpose: the screens show a handful of faces at a time.
const MAX_PAGE: usize = 200;

fn strictness(policy: &MatchPolicy) -> Strictness {
    Strictness {
        high: policy.t_high,
        low: policy.t_low,
    }
}

impl From<FaceDecision> for UserDecision {
    fn from(decision: FaceDecision) -> Self {
        match decision {
            FaceDecision::Confirm { person_id } => Self::Confirm(PersonId(person_id)),
            FaceDecision::Reject => Self::Reject,
            FaceDecision::Skip => Self::Skip,
        }
    }
}

/// A face to picture each person with, looked up once per person per call.
struct Pictures<'a> {
    store: &'a SqliteStore,
    known: HashMap<PersonId, Option<FaceId>>,
    /// Every face seen, with its photo, so thumbnails can be found later.
    seen: Vec<(i64, i64)>,
}

impl<'a> Pictures<'a> {
    fn new(store: &'a SqliteStore) -> Self {
        Self {
            store,
            known: HashMap::new(),
            seen: Vec::new(),
        }
    }

    /// The most trustworthy face of the person: confirmed ones come last in their gallery,
    /// and within the automatic ones the strongest match comes last.
    fn of(&mut self, person: PersonId) -> Result<Option<FaceId>, AppError> {
        if let Some(found) = self.known.get(&person) {
            return Ok(*found);
        }
        let total = self.store.person_gallery(person, 0, 1)?.total;
        let face = match total.checked_sub(1) {
            None => None,
            Some(last) => {
                let page = self.store.person_gallery(person, last, 1)?;
                page.items.first().map(|item| {
                    self.seen.push((item.face_id.0, item.photo_id.0));
                    item.face_id
                })
            }
        };
        self.known.insert(person, face);
        Ok(face)
    }

    fn item(&mut self, item: ReviewItem) -> Result<ReviewItemDto, AppError> {
        self.seen.push((item.face_id.0, item.photo_id.0));
        let mut candidates = Vec::with_capacity(item.candidates.len());
        for candidate in item.candidates {
            candidates.push(CandidateDto {
                person_id: candidate.person.0,
                name: candidate.name,
                reference_face_id: self.of(candidate.person)?.map(|f| f.0),
            });
        }
        Ok(ReviewItemDto {
            face_id: item.face_id.0,
            photo_id: item.photo_id.0,
            unknown: item.decision == DecisionKind::Unknown,
            low_quality: item.quality == FaceQuality::LowQuality,
            candidates,
        })
    }
}

impl AppService {
    /// The faces a person should look at, skipped ones last.
    pub fn review_queue(
        &self,
        include_unknown: bool,
        offset: usize,
        limit: usize,
    ) -> Result<ReviewPageDto, AppError> {
        let project = self.project()?;
        let store = project.store();
        let page = store.review_queue(include_unknown, offset, limit.min(MAX_PAGE))?;
        let mut pictures = Pictures::new(store);
        let mut items = Vec::with_capacity(page.items.len());
        for item in page.items {
            items.push(pictures.item(item)?);
        }
        self.remember_faces(pictures.seen);
        Ok(ReviewPageDto {
            items,
            total: page.total,
            undo_depth: store.undo_depth()?,
        })
    }

    /// Records the answer for a face. Returns how many answers can now be undone.
    pub fn decide_face(&self, face: i64, decision: FaceDecision) -> Result<usize, AppError> {
        let project = self.project()?;
        let store = project.store();
        store.decide(FaceId(face), decision.into())?;
        Ok(store.undo_depth()?)
    }

    /// Takes back the last `n` answers.
    pub fn undo_decisions(&self, n: usize) -> Result<UndoResultDto, AppError> {
        let project = self.project()?;
        let store = project.store();
        let faces = store.undo(n)?.into_iter().map(|f| f.0).collect();
        Ok(UndoResultDto {
            faces,
            undo_depth: store.undo_depth()?,
        })
    }

    /// Everyone in the project, with a photo count and a face to picture them.
    pub fn people_list(&self) -> Result<Vec<PersonDto>, AppError> {
        let project = self.project()?;
        let store = project.store();
        let mut pictures = Pictures::new(store);
        let mut people = Vec::new();
        for entry in store.person_photo_counts()? {
            let face = pictures.of(entry.person.id)?;
            people.push(PersonDto {
                id: entry.person.id.0,
                name: entry.person.name,
                group: entry.person.group,
                photo_count: entry.auto_photos + entry.manual_photos,
                representative_face_id: face.map(|f| f.0),
            });
        }
        self.remember_faces(pictures.seen);
        Ok(people)
    }

    /// The photos of one person, the likeliest mistakes first.
    pub fn person_gallery(
        &self,
        person: i64,
        offset: usize,
        limit: usize,
    ) -> Result<GalleryPageDto, AppError> {
        let project = self.project()?;
        let page = project
            .store()
            .person_gallery(PersonId(person), offset, limit.min(MAX_PAGE))?;
        self.remember_faces(
            page.items
                .iter()
                .map(|i| (i.face_id.0, i.photo_id.0))
                .collect(),
        );
        Ok(GalleryPageDto {
            total: page.total,
            items: page
                .items
                .into_iter()
                .map(|item| GalleryItemDto {
                    face_id: item.face_id.0,
                    photo_id: item.photo_id.0,
                    confirmed: item.source == DecisionKind::Manual,
                })
                .collect(),
        })
    }

    /// What Lumen would change about itself after learning from the answers so far.
    pub fn calibration_suggestion(&self) -> Result<CalibrationDto, AppError> {
        let project = self.project()?;
        let store = project.store();
        let active = store.active_model()?;
        let labels = store.labeled_scores()?.len();
        Ok(CalibrationDto {
            labels,
            more_needed: MIN_LABELS.saturating_sub(labels),
            current: strictness(&effective_policy(store, active.as_deref())?),
            suggested: suggest_policy(store, active.as_deref())?
                .as_ref()
                .map(strictness),
            customized: store.thresholds()?.is_some(),
        })
    }

    /// Learns from the answers, then sorts the faces again.
    pub fn apply_calibration(&self) -> Result<MatchSummary, AppError> {
        let project = self.project()?;
        let _slot = self.inline_job(JobKind::Match)?;
        let store = project.store();
        if calibrate(store, store.active_model()?.as_deref())?.is_none() {
            return Err(AppError::not_enough_answers());
        }
        self.rematch_now(&project)
    }

    /// Goes back to the standard strictness, then sorts the faces again.
    pub fn reset_calibration(&self) -> Result<MatchSummary, AppError> {
        let project = self.project()?;
        let _slot = self.inline_job(JobKind::Match)?;
        project.store().clear_thresholds()?;
        self.rematch_now(&project)
    }
}
