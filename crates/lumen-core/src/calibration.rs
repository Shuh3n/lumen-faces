//! Threshold calibration from human decisions.
//!
//! Every manual confirmation is a labeled positive (the score the system gave
//! the confirmed person) and every rejection a labeled negative (the score of
//! the wrong suggestion). From those, [`suggest_thresholds`] proposes
//! `t_high` / `t_low`. Pure: no I/O.

/// Fewer labeled decisions than this and no suggestion is made.
pub const MIN_LABELS: usize = 20;
/// Auto-assignments above `t_high` should be right at least this often.
pub const TARGET_PRECISION: f32 = 0.99;
/// Review should see at least this share of the true matches (`t_low`).
pub const TARGET_RECALL: f32 = 0.95;
/// Sane range for `t_high`.
pub const T_HIGH_BOUNDS: (f32, f32) = (0.30, 0.90);
/// Sane range for `t_low`.
pub const T_LOW_BOUNDS: (f32, f32) = (0.10, 0.60);
/// `t_low` is kept at least this far below `t_high`.
pub const MIN_GAP: f32 = 0.05;

/// Scores of human-labeled decisions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LabeledScores {
    /// Scores of faces a human confirmed as the suggested person.
    pub positives: Vec<f32>,
    /// Scores of faces a human rejected.
    pub negatives: Vec<f32>,
}

impl LabeledScores {
    /// Total number of labels.
    pub fn len(&self) -> usize {
        self.positives.len() + self.negatives.len()
    }

    /// True when there are no labels.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Suggested thresholds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SuggestedThresholds {
    /// Minimum score for an automatic assignment.
    pub t_high: f32,
    /// Minimum score worth a human review.
    pub t_low: f32,
}

fn sorted_finite(values: &[f32]) -> Vec<f32> {
    let mut v: Vec<f32> = values.iter().copied().filter(|s| s.is_finite()).collect();
    v.sort_by(f32::total_cmp);
    v
}

/// Suggests thresholds, or `None` when there are fewer than [`MIN_LABELS`]
/// labels or no positive at all.
///
/// - `t_high`: the lowest score at which at least [`TARGET_PRECISION`] of the
///   labeled faces at or above it are positives.
/// - `t_low`: the score that keeps [`TARGET_RECALL`] of the positives at or
///   above it.
///
/// Both are clamped to sane bounds and kept [`MIN_GAP`] apart.
pub fn suggest_thresholds(labels: &LabeledScores) -> Option<SuggestedThresholds> {
    let pos = sorted_finite(&labels.positives);
    let neg = sorted_finite(&labels.negatives);
    if pos.len() + neg.len() < MIN_LABELS || pos.is_empty() {
        return None;
    }

    let at_or_above = |sorted: &[f32], t: f32| sorted.len() - sorted.partition_point(|&s| s < t);
    let t_high = pos
        .iter()
        .copied()
        .find(|&t| {
            let tp = at_or_above(&pos, t) as f32;
            let fp = at_or_above(&neg, t) as f32;
            tp / (tp + fp) >= TARGET_PRECISION
        })
        .unwrap_or(T_HIGH_BOUNDS.1)
        .clamp(T_HIGH_BOUNDS.0, T_HIGH_BOUNDS.1);

    let skip = ((1.0 - TARGET_RECALL) * pos.len() as f32).floor() as usize;
    let mut t_low = pos[skip.min(pos.len() - 1)].clamp(T_LOW_BOUNDS.0, T_LOW_BOUNDS.1);
    if t_low > t_high - MIN_GAP {
        t_low = (t_high - MIN_GAP).max(T_LOW_BOUNDS.0);
    }
    Some(SuggestedThresholds { t_high, t_low })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hundredths(range: std::ops::Range<u32>) -> Vec<f32> {
        range.map(|i| i as f32 / 100.0).collect()
    }

    fn labels(positives: Vec<f32>, negatives: Vec<f32>) -> LabeledScores {
        LabeledScores {
            positives,
            negatives,
        }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn too_few_labels_gives_no_suggestion() {
        let l = labels(hundredths(50..60), hundredths(10..19));
        assert_eq!(l.len(), 19);
        assert_eq!(suggest_thresholds(&l), None);
        assert_eq!(suggest_thresholds(&LabeledScores::default()), None);
    }

    #[test]
    fn twenty_labels_is_enough() {
        let l = labels(hundredths(50..60), hundredths(10..20));
        assert!(suggest_thresholds(&l).is_some());
    }

    #[test]
    fn no_positives_gives_no_suggestion() {
        let l = labels(vec![], hundredths(10..40));
        assert_eq!(suggest_thresholds(&l), None);
    }

    #[test]
    fn clean_separation_puts_t_high_at_the_lowest_positive() {
        let l = labels(hundredths(50..80), hundredths(10..30));
        let s = suggest_thresholds(&l).expect("suggestion");
        assert!(close(s.t_high, 0.50), "{s:?}");
        // The 5th percentile of the positives (0.51) is capped below t_high.
        assert!(close(s.t_low, 0.45), "{s:?}");
    }

    #[test]
    fn overlapping_negatives_push_t_high_up_until_precision_holds() {
        let mut neg = hundredths(10..30);
        neg.extend([0.60, 0.62]);
        let l = labels(hundredths(50..80), neg);
        let s = suggest_thresholds(&l).expect("suggestion");
        // At 0.63 and above no negative remains.
        assert!(close(s.t_high, 0.63), "{s:?}");
    }

    #[test]
    fn one_stray_negative_in_a_hundred_is_tolerated() {
        // 100 positives from 0.50 to 0.99 plus 1 negative at 0.70:
        // precision at 0.50 is 100/101 = 0.990 -> still >= 99%.
        let l = labels(hundredths(50..100).repeat(2), vec![0.70]);
        let s = suggest_thresholds(&l).expect("suggestion");
        assert!(close(s.t_high, 0.50), "{s:?}");
    }

    #[test]
    fn t_low_keeps_95_percent_of_positives() {
        // Positives 0.40..0.79 (40 values): 5% of 40 = 2 may fall below t_low.
        // The stray negative at 0.55 lifts t_high to 0.56, so the cap does not bite.
        let mut neg = hundredths(0..10);
        neg.push(0.55);
        let l = labels(hundredths(40..80), neg);
        let s = suggest_thresholds(&l).expect("suggestion");
        assert!(close(s.t_low, 0.42), "{s:?}");
        let recall = l.positives.iter().filter(|&&p| p >= s.t_low).count() as f32 / 40.0;
        assert!(recall >= TARGET_RECALL - 1e-6, "{recall}");
    }

    #[test]
    fn t_high_is_clamped_to_the_upper_bound_when_nothing_is_precise_enough() {
        // Negatives as high as the best positives: precision never reaches 99%.
        let l = labels(hundredths(50..70), hundredths(50..70));
        let s = suggest_thresholds(&l).expect("suggestion");
        assert!(close(s.t_high, T_HIGH_BOUNDS.1), "{s:?}");
    }

    #[test]
    fn thresholds_are_clamped_to_sane_bounds() {
        let low = suggest_thresholds(&labels(hundredths(1..30), hundredths(0..1))).expect("low");
        assert!(close(low.t_high, T_HIGH_BOUNDS.0), "{low:?}");
        assert!(close(low.t_low, T_LOW_BOUNDS.0), "{low:?}");
        let high = suggest_thresholds(&labels(hundredths(90..100).repeat(3), vec![])).expect("hi");
        assert!(high.t_high <= T_HIGH_BOUNDS.1);
        assert!(high.t_low <= T_LOW_BOUNDS.1);
        assert!(high.t_low <= high.t_high - MIN_GAP + 1e-6);
    }

    #[test]
    fn non_finite_scores_are_ignored() {
        let mut pos = hundredths(50..80);
        pos.extend([f32::NAN, f32::INFINITY]);
        let l = labels(pos, hundredths(10..30));
        let s = suggest_thresholds(&l).expect("suggestion");
        assert!(close(s.t_high, 0.50), "{s:?}");
    }

    #[test]
    fn input_order_does_not_matter() {
        let mut pos = hundredths(50..80);
        let mut neg = hundredths(10..30);
        neg.extend([0.60, 0.62]);
        let a = suggest_thresholds(&labels(pos.clone(), neg.clone()));
        pos.reverse();
        neg.reverse();
        assert_eq!(a, suggest_thresholds(&labels(pos, neg)));
    }
}
