//! Matching policy: decides auto-assign / review / unknown for a face.

use std::collections::BTreeMap;

use crate::face::{Embedding, FaceQuality};
use crate::ids::PersonId;

/// Thresholds for [`decide`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MatchPolicy {
    /// Minimum top score for auto-assignment.
    pub t_high: f32,
    /// Minimum top score to be worth reviewing at all.
    pub t_low: f32,
    /// Minimum gap between best and second-best person for auto-assignment.
    pub margin: f32,
}

/// Invalid policy: `t_low` greater than `t_high`.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("t_low must be <= t_high")]
pub struct InvalidPolicy;

impl MatchPolicy {
    /// Builds a policy, validating `t_low <= t_high`.
    pub fn new(t_high: f32, t_low: f32, margin: f32) -> Result<Self, InvalidPolicy> {
        if t_low > t_high || t_low.is_nan() || t_high.is_nan() {
            return Err(InvalidPolicy);
        }
        Ok(Self {
            t_high,
            t_low,
            margin,
        })
    }
}

/// Enrollment samples per person.
#[derive(Clone, Debug, Default)]
pub struct Gallery {
    people: BTreeMap<PersonId, Vec<Embedding>>,
}

impl Gallery {
    /// Empty gallery.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a sample for a person.
    pub fn add_sample(&mut self, person: PersonId, sample: Embedding) {
        self.people.entry(person).or_default().push(sample);
    }

    /// True when no person has any sample.
    pub fn is_empty(&self) -> bool {
        self.people.values().all(Vec::is_empty)
    }

    fn person_scores(&self, face: &Embedding) -> Vec<(PersonId, f32)> {
        let mut scores: Vec<(PersonId, f32)> = self
            .people
            .iter()
            .filter_map(|(person, samples)| {
                // Samples of another dimension (older model) are ignored.
                samples
                    .iter()
                    .filter_map(|s| face.cosine(s).ok())
                    .max_by(f32::total_cmp)
                    .map(|best| (*person, best))
            })
            .collect();
        // Descending score; ties broken by ascending PersonId (deterministic).
        scores.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        scores
    }
}

/// Outcome of matching one face.
#[derive(Clone, Debug, PartialEq)]
pub enum MatchDecision {
    /// Confident match.
    Auto {
        /// Matched person.
        person: PersonId,
        /// Their score.
        score: f32,
    },
    /// Needs a human: up to 3 best candidates.
    Review {
        /// Best candidates, best first.
        candidates: Vec<(PersonId, f32)>,
    },
    /// No plausible match.
    Unknown {
        /// Best candidate below `t_low`, if any.
        best: Option<(PersonId, f32)>,
    },
}

/// Decides what to do with a face. A person's score is the max cosine over
/// their samples.
pub fn decide(
    face: &Embedding,
    quality: FaceQuality,
    gallery: &Gallery,
    policy: &MatchPolicy,
) -> MatchDecision {
    let scores = gallery.person_scores(face);
    let Some(&(top_person, top1)) = scores.first() else {
        return MatchDecision::Unknown { best: None };
    };
    if top1 < policy.t_low {
        return MatchDecision::Unknown {
            best: Some((top_person, top1)),
        };
    }
    let gap_ok = scores
        .get(1)
        .is_none_or(|&(_, top2)| top1 - top2 >= policy.margin);
    if top1 >= policy.t_high && gap_ok && quality == FaceQuality::Good {
        return MatchDecision::Auto {
            person: top_person,
            score: top1,
        };
    }
    MatchDecision::Review {
        candidates: scores.into_iter().take(3).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emb(v: &[f32]) -> Embedding {
        Embedding::new(v.to_vec()).expect("valid embedding")
    }

    /// Unit vector at `cos` similarity to [1, 0].
    fn at(cos: f32) -> Embedding {
        emb(&[cos, (1.0 - cos * cos).sqrt()])
    }

    fn policy() -> MatchPolicy {
        MatchPolicy::new(0.8, 0.5, 0.1).expect("valid policy")
    }

    fn gallery(people: &[(i64, Embedding)]) -> Gallery {
        let mut g = Gallery::new();
        for (id, e) in people {
            g.add_sample(PersonId(*id), e.clone());
        }
        g
    }

    #[test]
    fn policy_rejects_inverted_thresholds() {
        assert_eq!(MatchPolicy::new(0.4, 0.5, 0.1), Err(InvalidPolicy));
        assert!(MatchPolicy::new(0.5, 0.5, 0.0).is_ok());
    }

    #[test]
    fn auto_when_high_and_clear_margin() {
        let g = gallery(&[(1, at(0.9)), (2, at(0.3))]);
        match decide(&emb(&[1.0, 0.0]), FaceQuality::Good, &g, &policy()) {
            MatchDecision::Auto { person, score } => {
                assert_eq!(person, PersonId(1));
                assert!((score - 0.9).abs() < 1e-5);
            }
            other => panic!("expected Auto, got {other:?}"),
        }
    }

    #[test]
    fn review_when_between_thresholds() {
        let g = gallery(&[(1, at(0.7))]);
        let d = decide(&emb(&[1.0, 0.0]), FaceQuality::Good, &g, &policy());
        assert!(matches!(d, MatchDecision::Review { ref candidates } if candidates.len() == 1));
    }

    #[test]
    fn review_when_margin_too_small() {
        let g = gallery(&[(1, at(0.9)), (2, at(0.85))]);
        let d = decide(&emb(&[1.0, 0.0]), FaceQuality::Good, &g, &policy());
        match d {
            MatchDecision::Review { candidates } => {
                assert_eq!(candidates[0].0, PersonId(1));
                assert_eq!(candidates[1].0, PersonId(2));
            }
            other => panic!("expected Review, got {other:?}"),
        }
    }

    #[test]
    fn review_when_low_quality_even_if_perfect() {
        let g = gallery(&[(1, at(0.99))]);
        let d = decide(&emb(&[1.0, 0.0]), FaceQuality::LowQuality, &g, &policy());
        assert!(matches!(d, MatchDecision::Review { .. }));
    }

    #[test]
    fn unknown_below_t_low_keeps_best() {
        let g = gallery(&[(1, at(0.2))]);
        match decide(&emb(&[1.0, 0.0]), FaceQuality::Good, &g, &policy()) {
            MatchDecision::Unknown { best: Some((p, s)) } => {
                assert_eq!(p, PersonId(1));
                assert!((s - 0.2).abs() < 1e-5);
            }
            other => panic!("expected Unknown with best, got {other:?}"),
        }
    }

    #[test]
    fn unknown_on_empty_gallery() {
        let d = decide(
            &emb(&[1.0, 0.0]),
            FaceQuality::Good,
            &Gallery::new(),
            &policy(),
        );
        assert_eq!(d, MatchDecision::Unknown { best: None });
    }

    #[test]
    fn ties_are_ordered_by_person_id() {
        let g = gallery(&[(7, at(0.9)), (3, at(0.9)), (5, at(0.9))]);
        let d = decide(&emb(&[1.0, 0.0]), FaceQuality::Good, &g, &policy());
        match d {
            MatchDecision::Review { candidates } => {
                let ids: Vec<_> = candidates.iter().map(|c| c.0).collect();
                assert_eq!(ids, vec![PersonId(3), PersonId(5), PersonId(7)]);
            }
            other => panic!("expected Review (zero margin gap), got {other:?}"),
        }
    }

    #[test]
    fn candidates_are_capped_at_three() {
        let g = gallery(&[(1, at(0.9)), (2, at(0.89)), (3, at(0.88)), (4, at(0.87))]);
        match decide(&emb(&[1.0, 0.0]), FaceQuality::Good, &g, &policy()) {
            MatchDecision::Review { candidates } => assert_eq!(candidates.len(), 3),
            other => panic!("expected Review, got {other:?}"),
        }
    }

    #[test]
    fn person_score_is_max_over_samples() {
        let mut g = Gallery::new();
        g.add_sample(PersonId(1), at(0.1));
        g.add_sample(PersonId(1), at(0.95));
        g.add_sample(PersonId(1), at(0.4));
        match decide(&emb(&[1.0, 0.0]), FaceQuality::Good, &g, &policy()) {
            MatchDecision::Auto { person, score } => {
                assert_eq!(person, PersonId(1));
                assert!((score - 0.95).abs() < 1e-5);
            }
            other => panic!("expected Auto, got {other:?}"),
        }
    }

    #[test]
    fn single_person_has_no_margin_constraint() {
        let g = gallery(&[(1, at(0.81))]);
        assert!(matches!(
            decide(&emb(&[1.0, 0.0]), FaceQuality::Good, &g, &policy()),
            MatchDecision::Auto { .. }
        ));
    }

    #[test]
    fn samples_of_other_dimension_are_ignored() {
        let g = gallery(&[(1, emb(&[1.0, 0.0, 0.0]))]);
        let d = decide(&emb(&[1.0, 0.0]), FaceQuality::Good, &g, &policy());
        assert_eq!(d, MatchDecision::Unknown { best: None });
    }
}
