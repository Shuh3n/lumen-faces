//! Provisional matching thresholds per recognizer.

use crate::matching::MatchPolicy;

/// Default thresholds `(t_high, t_low, margin)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Defaults {
    /// Minimum score for an automatic assignment.
    pub t_high: f32,
    /// Minimum score to be worth a review.
    pub t_low: f32,
    /// Minimum gap between the best and second-best person.
    pub margin: f32,
}

// TODO(calibration): PROVISIONAL values, not measured. Replace with thresholds
// calibrated on consented photos (M0 `verify` / the calibration screen).
const AURAFACE: Defaults = Defaults {
    t_high: 0.45,
    t_low: 0.30,
    margin: 0.06,
};
// TODO(calibration): PROVISIONAL, see above.
const SFACE: Defaults = Defaults {
    t_high: 0.45,
    t_low: 0.30,
    margin: 0.06,
};

/// Provisional defaults for the project's active model id.
pub fn provisional_defaults(active_model: Option<&str>) -> Defaults {
    if active_model.is_some_and(|m| m.to_ascii_lowercase().contains("sface")) {
        SFACE
    } else {
        AURAFACE
    }
}

/// The provisional policy for the project's active model id.
pub fn provisional_policy(active_model: Option<&str>) -> MatchPolicy {
    let d = provisional_defaults(active_model);
    MatchPolicy::new(d.t_high, d.t_low, d.margin)
        .expect("the provisional defaults satisfy t_low <= t_high")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_provisional_per_recognizer() {
        assert_eq!(
            provisional_defaults(Some("yunet-2023mar/sface-2021dec/align-v1")),
            SFACE
        );
        assert_eq!(
            provisional_defaults(Some("yunet-2023mar/auraface-v1-fp16/align-v1")),
            AURAFACE
        );
        assert_eq!(provisional_defaults(None), AURAFACE);
    }

    #[test]
    fn the_provisional_policy_is_valid() {
        let p = provisional_policy(None);
        assert_eq!((p.t_high, p.t_low, p.margin), (0.45, 0.30, 0.06));
    }
}
