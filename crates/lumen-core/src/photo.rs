//! Photo lifecycle: status state machine driven by events.

use crate::content_key::ContentKey;
use crate::ids::{PhotoId, RootId};

/// Attempts after which a repeatedly failing photo becomes `Failed`.
pub const MAX_ATTEMPTS: u32 = 3;

/// Processing status of a photo (also the queue state).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PhotoStatus {
    /// Waiting to be processed.
    Pending,
    /// Claimed by a runner.
    Processing,
    /// Faces extracted and stored.
    Done,
    /// Gave up after `MAX_ATTEMPTS`.
    Failed,
    /// File not found on disk.
    Missing,
    /// Format not supported (HEIC, RAW, ...).
    Unsupported,
}

/// Events that drive status changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhotoEvent {
    /// `Pending -> Processing`.
    Claim,
    /// `Processing -> Done`.
    Complete,
    /// `Processing -> Pending` (attempts + 1), or `Failed` at `MAX_ATTEMPTS`.
    Fail,
    /// `Pending | Processing -> Missing`.
    NotFound,
    /// `Missing -> Pending`.
    Found,
    /// `Processing -> Unsupported`.
    Unsupported,
    /// `Processing -> Pending`, attempts unchanged (startup after a crash).
    RecoverInFlight,
}

/// An event that is not valid for the current status.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("invalid photo transition: {event:?} while {from:?}")]
pub struct TransitionError {
    /// Status the photo was in.
    pub from: PhotoStatus,
    /// Event that was rejected.
    pub event: PhotoEvent,
}

/// Pure transition function: returns the new `(status, attempts)`.
pub fn transition(
    status: PhotoStatus,
    attempts: u32,
    event: PhotoEvent,
) -> Result<(PhotoStatus, u32), TransitionError> {
    use PhotoEvent as E;
    use PhotoStatus as S;
    match (status, event) {
        (S::Pending, E::Claim) => Ok((S::Processing, attempts)),
        (S::Processing, E::Complete) => Ok((S::Done, attempts)),
        (S::Processing, E::Fail) => {
            let attempts = attempts + 1;
            let next = if attempts >= MAX_ATTEMPTS {
                S::Failed
            } else {
                S::Pending
            };
            Ok((next, attempts))
        }
        (S::Pending | S::Processing, E::NotFound) => Ok((S::Missing, attempts)),
        (S::Missing, E::Found) => Ok((S::Pending, attempts)),
        (S::Processing, E::Unsupported) => Ok((S::Unsupported, attempts)),
        (S::Processing, E::RecoverInFlight) => Ok((S::Pending, attempts)),
        _ => Err(TransitionError {
            from: status,
            event,
        }),
    }
}

/// A photo known to the project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Photo {
    /// Row id.
    pub id: PhotoId,
    /// Content-derived identity.
    pub content_key: ContentKey,
    /// Library root the photo lives under.
    pub root_id: RootId,
    /// Path relative to the root.
    pub rel_path: String,
    /// Current status.
    pub status: PhotoStatus,
    /// Failed attempts so far.
    pub attempts: u32,
    /// Reason of the last failure, if any.
    pub last_error: Option<String>,
}

impl Photo {
    /// Applies an event in place, or returns an error leaving the photo untouched.
    pub fn apply(&mut self, event: PhotoEvent) -> Result<(), TransitionError> {
        let (status, attempts) = transition(self.status, self.attempts, event)?;
        self.status = status;
        self.attempts = attempts;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::PhotoEvent as E;
    use super::PhotoStatus as S;
    use super::*;

    const ALL_STATUS: [S; 6] = [
        S::Pending,
        S::Processing,
        S::Done,
        S::Failed,
        S::Missing,
        S::Unsupported,
    ];
    const ALL_EVENTS: [E; 7] = [
        E::Claim,
        E::Complete,
        E::Fail,
        E::NotFound,
        E::Found,
        E::Unsupported,
        E::RecoverInFlight,
    ];

    #[test]
    fn valid_transitions() {
        let cases = [
            (S::Pending, E::Claim, S::Processing),
            (S::Processing, E::Complete, S::Done),
            (S::Processing, E::Fail, S::Pending),
            (S::Pending, E::NotFound, S::Missing),
            (S::Processing, E::NotFound, S::Missing),
            (S::Missing, E::Found, S::Pending),
            (S::Processing, E::Unsupported, S::Unsupported),
            (S::Processing, E::RecoverInFlight, S::Pending),
        ];
        for (from, ev, to) in cases {
            assert_eq!(
                transition(from, 0, ev).map(|t| t.0),
                Ok(to),
                "{from:?} {ev:?}"
            );
        }
    }

    #[test]
    fn every_other_combination_is_invalid() {
        let valid = [
            (S::Pending, E::Claim),
            (S::Processing, E::Complete),
            (S::Processing, E::Fail),
            (S::Pending, E::NotFound),
            (S::Processing, E::NotFound),
            (S::Missing, E::Found),
            (S::Processing, E::Unsupported),
            (S::Processing, E::RecoverInFlight),
        ];
        for from in ALL_STATUS {
            for ev in ALL_EVENTS {
                if valid.contains(&(from, ev)) {
                    continue;
                }
                assert_eq!(
                    transition(from, 0, ev),
                    Err(TransitionError { from, event: ev }),
                    "{from:?} {ev:?}"
                );
            }
        }
    }

    #[test]
    fn fail_increments_attempts_and_becomes_failed_at_max() {
        assert_eq!(transition(S::Processing, 0, E::Fail), Ok((S::Pending, 1)));
        assert_eq!(transition(S::Processing, 1, E::Fail), Ok((S::Pending, 2)));
        assert_eq!(
            transition(S::Processing, MAX_ATTEMPTS - 1, E::Fail),
            Ok((S::Failed, MAX_ATTEMPTS))
        );
    }

    #[test]
    fn recover_in_flight_keeps_attempts() {
        assert_eq!(
            transition(S::Processing, 2, E::RecoverInFlight),
            Ok((S::Pending, 2))
        );
    }

    #[test]
    fn photo_apply_leaves_photo_untouched_on_error() {
        let mut p = Photo {
            id: PhotoId(1),
            content_key: ContentKey::from_bytes([0; 32]),
            root_id: RootId(1),
            rel_path: "a.jpg".into(),
            status: S::Done,
            attempts: 1,
            last_error: None,
        };
        assert!(p.apply(E::Claim).is_err());
        assert_eq!((p.status, p.attempts), (S::Done, 1));
    }
}
