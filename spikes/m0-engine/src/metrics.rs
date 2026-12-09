//! Verification metrics over genuine / impostor similarity scores.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    pub count: usize,
    pub mean: f32,
    pub min: f32,
    pub max: f32,
}

pub fn summarize(values: &[f32]) -> Option<Summary> {
    if values.is_empty() {
        return None;
    }
    let sum: f32 = values.iter().sum();
    Some(Summary {
        count: values.len(),
        mean: sum / values.len() as f32,
        min: values.iter().copied().fold(f32::INFINITY, f32::min),
        max: values.iter().copied().fold(f32::NEG_INFINITY, f32::max),
    })
}

/// Best accuracy over all thresholds (predict "same person" when score >= threshold),
/// weighting every pair equally. Returns `(threshold, accuracy)`.
pub fn best_threshold_accuracy(genuine: &[f32], impostor: &[f32]) -> Option<(f32, f32)> {
    let total = genuine.len() + impostor.len();
    if genuine.is_empty() || impostor.is_empty() {
        return None;
    }
    let mut candidates: Vec<f32> = genuine.iter().chain(impostor).copied().collect();
    candidates.sort_by(f32::total_cmp);
    candidates.dedup();
    let mut best = (candidates[0], 0.0f32);
    for &t in &candidates {
        let tp = genuine.iter().filter(|&&s| s >= t).count();
        let tn = impostor.iter().filter(|&&s| s < t).count();
        let acc = (tp + tn) as f32 / total as f32;
        if acc > best.1 {
            best = (t, acc);
        }
    }
    Some(best)
}

/// True accept rate at the given false accept rate: the threshold is the smallest value whose
/// impostor acceptance is <= `far`. `None` when there are too few impostors to resolve `far`.
pub fn tar_at_far(genuine: &[f32], impostor: &[f32], far: f32) -> Option<f32> {
    if genuine.is_empty() || (impostor.len() as f32) * far < 1.0 {
        return None;
    }
    let mut imp = impostor.to_vec();
    imp.sort_by(|a, b| b.total_cmp(a)); // descending
    let allowed = (imp.len() as f32 * far).floor() as usize;
    // Accept only scores strictly above the (allowed)-th highest impostor.
    let threshold = imp[allowed.saturating_sub(1).min(imp.len() - 1)];
    let accepted = genuine.iter().filter(|&&s| s > threshold).count();
    Some(accepted as f32 / genuine.len() as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarize_basic() {
        let s = summarize(&[1.0, 2.0, 3.0]).unwrap();
        assert_eq!((s.count, s.mean, s.min, s.max), (3, 2.0, 1.0, 3.0));
        assert!(summarize(&[]).is_none());
    }

    #[test]
    fn perfectly_separable_gives_full_accuracy() {
        let (t, acc) = best_threshold_accuracy(&[0.8, 0.9], &[0.1, 0.2]).unwrap();
        assert_eq!(acc, 1.0);
        assert!(t > 0.2 && t <= 0.8);
    }

    #[test]
    fn overlapping_scores_reduce_accuracy() {
        let (_, acc) = best_threshold_accuracy(&[0.5, 0.9], &[0.1, 0.6]).unwrap();
        assert!((acc - 0.75).abs() < 1e-6);
    }

    #[test]
    fn tar_at_far_counts_genuine_above_impostor_cutoff() {
        let imp: Vec<f32> = (0..100).map(|i| i as f32 / 100.0).collect(); // 0.00..0.99
        let genuine = [0.995, 0.5, 0.999, 0.2];
        // FAR 1e-2 over 100 impostors -> 1 allowed; cutoff = highest impostor 0.99.
        assert_eq!(tar_at_far(&genuine, &imp, 1e-2), Some(0.5));
        // Not enough impostors to resolve 1e-3.
        assert_eq!(tar_at_far(&genuine, &imp, 1e-3), None);
    }
}
