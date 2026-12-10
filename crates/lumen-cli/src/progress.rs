//! Progress math and rendering for `lumen process`, plus the console sink.

use std::io::{IsTerminal, Write};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use lumen_core::ports::{ProgressEvent, ProgressSink};
use lumen_core::processing::RunControl;

/// Photos per second so far; `None` until there is something to measure.
pub fn rate_per_sec(processed: usize, elapsed: Duration) -> Option<f64> {
    let secs = elapsed.as_secs_f64();
    (processed > 0 && secs > 0.0).then(|| processed as f64 / secs)
}

/// Estimated time left; `None` until a rate is known.
pub fn eta(processed: usize, total: usize, elapsed: Duration) -> Option<Duration> {
    let rate = rate_per_sec(processed, elapsed)?;
    let remaining = total.saturating_sub(processed) as f64;
    Some(Duration::from_secs_f64(remaining / rate))
}

/// `42s`, `3m 05s`, `1h 02m`.
pub fn format_duration(d: Duration) -> String {
    let secs = d.as_secs_f64().round() as u64;
    let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    match (h, m) {
        (0, 0) => format!("{s}s"),
        (0, _) => format!("{m}m {s:02}s"),
        _ => format!("{h}h {m:02}m"),
    }
}

/// What the progress line shows.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub processed: usize,
    pub failed: usize,
    pub total: usize,
    pub elapsed: Duration,
    pub target: String,
}

/// One-line status, e.g. `[dml] 12/40 (30%) | 3.0 photos/s | ETA 9s`.
pub fn render_line(s: &Snapshot) -> String {
    let percent = (s.processed * 100).checked_div(s.total).unwrap_or(100);
    let mut line = format!("[{}] {}/{} ({percent}%)", s.target, s.processed, s.total);
    if s.total > 0 {
        match (
            rate_per_sec(s.processed, s.elapsed),
            eta(s.processed, s.total, s.elapsed),
        ) {
            (Some(rate), Some(left)) => {
                line.push_str(&format!(
                    " | {rate:.1} photos/s | ETA {}",
                    format_duration(left)
                ));
            }
            _ => line.push_str(" | warming up"),
        }
    }
    if s.failed > 0 {
        line.push_str(&format!(" | {} failed", s.failed));
    }
    line
}

/// Prints progress to stderr and optionally stops the run after N photos
/// (the hidden `--stop-after`, used by tests).
pub struct ConsoleSink {
    start: Instant,
    target: Mutex<String>,
    total: AtomicUsize,
    processed: AtomicUsize,
    failed: AtomicUsize,
    last_draw: Mutex<Instant>,
    interactive: bool,
    stop_after: Option<(usize, RunControl)>,
}

impl ConsoleSink {
    /// `target` is the label shown in brackets (`dml`, `cpu`, ...).
    pub fn new(target: &str, stop_after: Option<(usize, RunControl)>) -> Self {
        let now = Instant::now();
        Self {
            start: now,
            target: Mutex::new(target.to_owned()),
            total: AtomicUsize::new(0),
            processed: AtomicUsize::new(0),
            failed: AtomicUsize::new(0),
            last_draw: Mutex::new(now.checked_sub(Duration::from_secs(60)).unwrap_or(now)),
            interactive: std::io::stderr().is_terminal(),
            stop_after,
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            processed: self.processed.load(Ordering::Relaxed),
            failed: self.failed.load(Ordering::Relaxed),
            total: self.total.load(Ordering::Relaxed),
            elapsed: self.start.elapsed(),
            target: self.target.lock().map(|t| t.clone()).unwrap_or_default(),
        }
    }

    fn draw(&self, force: bool) {
        let every = if self.interactive {
            Duration::from_millis(200)
        } else {
            Duration::from_secs(5)
        };
        let Ok(mut last) = self.last_draw.try_lock() else {
            return;
        };
        if !force && last.elapsed() < every {
            return;
        }
        *last = Instant::now();
        let line = render_line(&self.snapshot());
        let mut err = std::io::stderr().lock();
        let _ = if self.interactive {
            write!(err, "\r{line:<78}")
        } else {
            writeln!(err, "{line}")
        };
        let _ = err.flush();
    }

    fn note(&self, message: &str) {
        let mut err = std::io::stderr().lock();
        let _ = if self.interactive {
            writeln!(err, "\r{message:<78}")
        } else {
            writeln!(err, "{message}")
        };
    }

    fn photo_finished(&self) {
        let n = self.processed.fetch_add(1, Ordering::Relaxed) + 1;
        if let Some((limit, control)) = &self.stop_after
            && n >= *limit
        {
            control.stop();
        }
        self.draw(false);
    }
}

impl ProgressSink for ConsoleSink {
    fn emit(&self, event: ProgressEvent) {
        match event {
            ProgressEvent::Started { total } => {
                self.total.store(total, Ordering::Relaxed);
                self.draw(true);
            }
            ProgressEvent::PhotoDone { .. } => self.photo_finished(),
            ProgressEvent::PhotoFailed { .. } => {
                self.failed.fetch_add(1, Ordering::Relaxed);
                self.photo_finished();
            }
            ProgressEvent::EngineFallback { reason } => {
                if let Ok(mut t) = self.target.lock() {
                    *t = "cpu (fallback)".to_owned();
                }
                self.note(&format!(
                    "GPU problem ({reason}); retrying this photo on the CPU."
                ));
            }
            ProgressEvent::RootUnavailable { root } => {
                self.note(&format!(
                    "Library folder {root} is not reachable (drive unplugged?); its photos stay pending."
                ));
            }
            ProgressEvent::WatchdogFired {
                engine_stuck,
                timeout,
                ..
            } => {
                let secs = timeout.as_secs();
                if engine_stuck {
                    self.note(&format!(
                        "A photo took more than {secs} s and the engine is stuck; stopping. Run `lumen process` again to continue."
                    ));
                } else {
                    self.note(&format!("A photo took more than {secs} s and was skipped."));
                }
            }
            ProgressEvent::Paused | ProgressEvent::Resumed => {}
            ProgressEvent::Finished { .. } => {
                self.draw(true);
                if self.interactive {
                    let _ = writeln!(std::io::stderr());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn rate_is_photos_over_seconds() {
        assert_eq!(rate_per_sec(30, secs(10)), Some(3.0));
    }

    #[test]
    fn rate_is_unknown_without_progress_or_time() {
        assert_eq!(rate_per_sec(0, secs(10)), None);
        assert_eq!(rate_per_sec(5, Duration::ZERO), None);
    }

    #[test]
    fn eta_extrapolates_the_current_rate() {
        // 25 of 100 in 10 s = 2.5/s, 75 left = 30 s.
        assert_eq!(eta(25, 100, secs(10)), Some(secs(30)));
    }

    #[test]
    fn eta_is_zero_when_done_and_unknown_before_the_first_photo() {
        assert_eq!(eta(100, 100, secs(10)), Some(Duration::ZERO));
        assert_eq!(eta(120, 100, secs(10)), Some(Duration::ZERO));
        assert_eq!(eta(0, 100, secs(10)), None);
    }

    #[test]
    fn durations_are_human_readable() {
        assert_eq!(format_duration(secs(0)), "0s");
        assert_eq!(format_duration(secs(59)), "59s");
        assert_eq!(format_duration(secs(65)), "1m 05s");
        assert_eq!(format_duration(secs(3725)), "1h 02m");
        assert_eq!(format_duration(secs(7200)), "2h 00m");
        assert_eq!(format_duration(Duration::from_millis(1400)), "1s");
    }

    fn snap(processed: usize, failed: usize, total: usize, elapsed: u64) -> Snapshot {
        Snapshot {
            processed,
            failed,
            total,
            elapsed: secs(elapsed),
            target: "dml".into(),
        }
    }

    #[test]
    fn line_shows_target_counts_rate_and_eta() {
        assert_eq!(
            render_line(&snap(12, 0, 40, 4)),
            "[dml] 12/40 (30%) | 3.0 photos/s | ETA 9s"
        );
    }

    #[test]
    fn line_mentions_failures_and_survives_an_empty_start() {
        assert_eq!(
            render_line(&snap(0, 0, 40, 0)),
            "[dml] 0/40 (0%) | warming up"
        );
        assert!(render_line(&snap(10, 2, 40, 5)).ends_with(" | 2 failed"));
        assert_eq!(render_line(&snap(0, 0, 0, 1)), "[dml] 0/0 (100%)");
    }
}
