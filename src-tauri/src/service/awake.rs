//! Keeps the computer from going to sleep while photos are processed.

/// Holds the "stay awake" request for as long as the returned guard lives.
pub trait KeepAwake: Send + Sync {
    fn hold(&self) -> Box<dyn Send>;
}

/// Does nothing (tests, non-Windows builds).
pub struct NoKeepAwake;

impl KeepAwake for NoKeepAwake {
    fn hold(&self) -> Box<dyn Send> {
        Box::new(())
    }
}
