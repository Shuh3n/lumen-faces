//! `lumen match`: re-run matching over the cached embeddings.

use std::process::ExitCode;

use anyhow::{Context, Result};
use lumen_core::matching::MatchPolicy;
use lumen_core::rematch::rematch;
use lumen_core::review::ReviewStore;
use lumen_core::thresholds::provisional_policy;

use super::open_project;
use crate::cli::MatchArgs;

/// Builds the policy from explicit options over the `base` policy (the
/// project's stored thresholds, else the provisional defaults).
pub fn resolve_policy(
    base: MatchPolicy,
    t_high: Option<f32>,
    t_low: Option<f32>,
    margin: Option<f32>,
) -> Result<MatchPolicy> {
    MatchPolicy::new(
        t_high.unwrap_or(base.t_high),
        t_low.unwrap_or(base.t_low),
        margin.unwrap_or(base.margin),
    )
    .context("invalid thresholds: --t-low must not be greater than --t-high")
}

pub fn run(args: &MatchArgs) -> Result<ExitCode> {
    let project = open_project(&args.project)?;
    let store = project.store();
    let active = store.active_model()?;
    let stored = store.thresholds()?;
    let base = stored.unwrap_or_else(|| provisional_policy(active.as_deref()));
    let policy = resolve_policy(base, args.t_high, args.t_low, args.margin)?;
    let overridden = args.t_high.is_some() || args.t_low.is_some() || args.margin.is_some();
    if store.people()?.is_empty() {
        eprintln!("warning: nobody is enrolled yet, so every face will be unknown");
    }
    let summary = rematch(store, &policy).context("matching failed")?;
    println!(
        "Thresholds: t_high {}, t_low {}, margin {}{}",
        policy.t_high,
        policy.t_low,
        policy.margin,
        match (overridden, stored.is_some()) {
            (true, _) => "",
            (false, true) => " (calibrated for this project)",
            (false, false) => " (provisional defaults, not calibrated)",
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
    fn explicit_options_override_individually() {
        let p =
            resolve_policy(provisional_policy(None), Some(0.9), None, Some(0.1)).expect("policy");
        assert_eq!((p.t_high, p.t_low, p.margin), (0.9, 0.30, 0.1));
    }

    #[test]
    fn options_override_the_stored_thresholds_not_just_the_defaults() {
        let stored = MatchPolicy::new(0.7, 0.4, 0.08).expect("policy");
        let p = resolve_policy(stored, None, Some(0.35), None).expect("policy");
        assert_eq!((p.t_high, p.t_low, p.margin), (0.7, 0.35, 0.08));
    }

    #[test]
    fn inverted_thresholds_are_rejected() {
        assert!(resolve_policy(provisional_policy(None), Some(0.2), Some(0.5), None).is_err());
    }
}
