//! `lumen match`: re-run matching over the cached embeddings.

use std::process::ExitCode;

use anyhow::{Context, Result};
use lumen_core::matching::MatchPolicy;
use lumen_core::rematch::rematch;

use super::open_project;
use crate::cli::MatchArgs;

/// Default thresholds `(t_high, t_low, margin)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Defaults {
    pub t_high: f32,
    pub t_low: f32,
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

/// Builds the policy from explicit options over the provisional defaults.
pub fn resolve_policy(
    active_model: Option<&str>,
    t_high: Option<f32>,
    t_low: Option<f32>,
    margin: Option<f32>,
) -> Result<MatchPolicy> {
    let d = provisional_defaults(active_model);
    MatchPolicy::new(
        t_high.unwrap_or(d.t_high),
        t_low.unwrap_or(d.t_low),
        margin.unwrap_or(d.margin),
    )
    .context("invalid thresholds: --t-low must not be greater than --t-high")
}

pub fn run(args: &MatchArgs) -> Result<ExitCode> {
    let project = open_project(&args.project)?;
    let store = project.store();
    let active = store.active_model()?;
    let policy = resolve_policy(active.as_deref(), args.t_high, args.t_low, args.margin)?;
    if store.people()?.is_empty() {
        eprintln!("warning: nobody is enrolled yet, so every face will be unknown");
    }
    let summary = rematch(store, &policy).context("matching failed")?;
    println!(
        "Thresholds: t_high {}, t_low {}, margin {}{}",
        policy.t_high,
        policy.t_low,
        policy.margin,
        if args.t_high.is_none() && args.t_low.is_none() && args.margin.is_none() {
            " (provisional defaults, not calibrated)"
        } else {
            ""
        }
    );
    println!(
        "Matched faces: {} auto, {} review, {} unknown",
        summary.auto, summary.review, summary.unknown
    );
    Ok(ExitCode::SUCCESS)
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
    fn explicit_options_override_individually() {
        let p = resolve_policy(None, Some(0.9), None, Some(0.1)).expect("policy");
        assert_eq!((p.t_high, p.t_low, p.margin), (0.9, 0.30, 0.1));
    }

    #[test]
    fn inverted_thresholds_are_rejected() {
        assert!(resolve_policy(None, Some(0.2), Some(0.5), None).is_err());
    }
}
