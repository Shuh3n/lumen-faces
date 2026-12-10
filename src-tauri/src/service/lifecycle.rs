//! The window lifecycle without Tauri types, so it can be tested: what a second launch does,
//! and how closing the window drains the app. `lib.rs` only wires these to the real window.

use std::sync::atomic::{AtomicBool, Ordering};

use super::AppService;

/// The few things done to the main window when a second copy of the app is started.
pub trait WindowControls {
    fn unminimize(&self);
    fn show(&self);
    fn focus(&self);
}

/// A second launch: show the window that is already running (it may be minimized or hidden).
pub fn bring_to_front(window: &dyn WindowControls) {
    window.unminimize();
    window.show();
    window.focus();
}

/// Set once the window asked to close, so a second click does not start a second drain.
#[derive(Default)]
pub struct CloseGate(AtomicBool);

impl CloseGate {
    /// True for the first close request only.
    pub fn begin(&self) -> bool {
        !self.0.swap(true, Ordering::SeqCst)
    }
}

/// Stops the work gracefully, takes the last backup and lets go of the project (never fails,
/// waits a bounded time), then calls `exit`.
pub fn drain_then(service: &AppService, exit: impl FnOnce()) {
    service.shutdown();
    exit();
}
