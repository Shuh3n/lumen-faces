//! Progress math, throttling, and the sinks that turn runner/scanner callbacks into events.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use lumen_core::ports::{ProgressEvent, ProgressSink};
use lumen_ingest::scan::ScanObserver;

use super::events::{AppEvent, EngineFallback, EventSink, ProcessProgress, ScanProgress};
use std::sync::Arc;

/// At most 10 progress events per second.
pub const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// Lets an event through at most once per `interval`.
#[derive(Debug)]
pub struct Throttle {
    interval: Duration,
    last: Mutex<Option<Instant>>,
}

impl Throttle {
    pub fn new(interval: Duration) -> Self {
        Self {
            interval,
            last: Mutex::new(None),
        }
    }

    /// True when an event may be sent at `now` (and records it as sent).
    pub fn ready(&self, now: Instant) -> bool {
        let Ok(mut last) = self.last.lock() else {
            return true;
        };
        match *last {
            Some(prev) if now.saturating_duration_since(prev) < self.interval => false,
            _ => {
                *last = Some(now);
                true
            }
        }
    }
}

/// Photos per second and seconds left; `None` until there is something to measure.
pub fn rate_and_eta(
    processed: usize,
    total: usize,
    active: Duration,
) -> (Option<f64>, Option<f64>) {
    let secs = active.as_secs_f64();
    if processed == 0 || secs <= 0.0 {
        return (None, None);
    }
    let rate = processed as f64 / secs;
    let remaining = total.saturating_sub(processed) as f64;
    (Some(rate), Some(remaining / rate))
}

#[derive(Default)]
struct Clock {
    started: Option<Instant>,
    paused_at: Option<Instant>,
    paused_total: Duration,
}

impl Clock {
    fn active(&self, now: Instant) -> Duration {
        let Some(start) = self.started else {
            return Duration::ZERO;
        };
        let paused_now = self
            .paused_at
            .map_or(Duration::ZERO, |p| now.saturating_duration_since(p));
        now.saturating_duration_since(start)
            .saturating_sub(self.paused_total + paused_now)
    }
}

/// Turns the runner's events into throttled `process-progress` events.
pub struct ProcessSink {
    out: Arc<dyn EventSink>,
    throttle: Throttle,
    total: AtomicUsize,
    processed: AtomicUsize,
    failed: AtomicUsize,
    last_error: Mutex<Option<String>>,
    clock: Mutex<Clock>,
}

impl ProcessSink {
    pub fn new(out: Arc<dyn EventSink>, interval: Duration) -> Self {
        Self {
            out,
            throttle: Throttle::new(interval),
            total: AtomicUsize::new(0),
            processed: AtomicUsize::new(0),
            failed: AtomicUsize::new(0),
            last_error: Mutex::new(None),
            clock: Mutex::new(Clock::default()),
        }
    }

    fn snapshot(&self) -> ProcessProgress {
        let processed = self.processed.load(Ordering::SeqCst);
        let total = self.total.load(Ordering::SeqCst);
        let active = self
            .clock
            .lock()
            .map_or(Duration::ZERO, |c| c.active(Instant::now()));
        let (photos_per_second, eta_seconds) = rate_and_eta(processed, total, active);
        ProcessProgress {
            processed,
            total,
            failed: self.failed.load(Ordering::SeqCst),
            photos_per_second,
            eta_seconds,
            last_error: self.last_error.lock().ok().and_then(|e| e.clone()),
        }
    }

    fn send(&self, force: bool) {
        if force || self.throttle.ready(Instant::now()) {
            self.out.emit(AppEvent::ProcessProgress(self.snapshot()));
        }
    }
}

impl ProgressSink for ProcessSink {
    fn emit(&self, event: ProgressEvent) {
        match event {
            ProgressEvent::Started { total } => {
                self.total.store(total, Ordering::SeqCst);
                if let Ok(mut c) = self.clock.lock() {
                    c.started = Some(Instant::now());
                }
                self.send(true);
            }
            ProgressEvent::PhotoDone { .. } => {
                self.processed.fetch_add(1, Ordering::SeqCst);
                self.send(false);
            }
            ProgressEvent::PhotoFailed { reason, .. } => {
                self.failed.fetch_add(1, Ordering::SeqCst);
                if let Ok(mut last) = self.last_error.lock() {
                    *last = Some(reason);
                }
                self.processed.fetch_add(1, Ordering::SeqCst);
                self.send(false);
            }
            ProgressEvent::EngineFallback { reason } => {
                self.out
                    .emit(AppEvent::EngineFallback(EngineFallback { reason }));
            }
            ProgressEvent::Paused => {
                if let Ok(mut c) = self.clock.lock()
                    && c.paused_at.is_none()
                {
                    c.paused_at = Some(Instant::now());
                }
            }
            ProgressEvent::Resumed => {
                if let Ok(mut c) = self.clock.lock()
                    && let Some(at) = c.paused_at.take()
                {
                    c.paused_total += at.elapsed();
                }
            }
            ProgressEvent::Finished { .. } => self.send(true),
        }
    }
}

/// Turns the scanner's callbacks into throttled `scan-progress` events.
pub struct ScanSink {
    out: Arc<dyn EventSink>,
    throttle: Throttle,
    found: AtomicUsize,
    hashed: AtomicUsize,
    warnings: Mutex<Vec<String>>,
}

impl ScanSink {
    pub fn new(out: Arc<dyn EventSink>, interval: Duration) -> Self {
        Self {
            out,
            throttle: Throttle::new(interval),
            found: AtomicUsize::new(0),
            hashed: AtomicUsize::new(0),
            warnings: Mutex::new(Vec::new()),
        }
    }

    fn send(&self, force: bool) {
        if force || self.throttle.ready(Instant::now()) {
            self.out.emit(AppEvent::ScanProgress(ScanProgress {
                found: self.found.load(Ordering::SeqCst),
                hashed: self.hashed.load(Ordering::SeqCst),
            }));
        }
    }

    /// Emits the final counts regardless of the throttle.
    pub fn flush(&self) {
        self.send(true);
    }
}

impl ScanObserver for ScanSink {
    fn files_found(&self, count: usize) {
        self.found.fetch_add(count, Ordering::SeqCst);
        self.send(true);
    }

    fn file_hashed(&self) {
        self.hashed.fetch_add(1, Ordering::SeqCst);
        self.send(false);
    }

    fn warning(&self, message: &str) {
        eprintln!("lumen: scan warning: {message}");
        if let Ok(mut w) = self.warnings.lock() {
            w.push(message.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn throttle_lets_one_event_through_per_interval() {
        let t = Throttle::new(Duration::from_millis(100));
        let base = Instant::now();
        assert!(t.ready(base), "the first one always passes");
        assert!(!t.ready(base + Duration::from_millis(30)));
        assert!(!t.ready(base + Duration::from_millis(99)));
        assert!(t.ready(base + Duration::from_millis(100)));
        assert!(!t.ready(base + Duration::from_millis(150)));
        assert!(t.ready(base + Duration::from_millis(210)));
    }

    #[test]
    fn a_thousand_events_in_a_second_make_at_most_ten() {
        let t = Throttle::new(PROGRESS_INTERVAL);
        let base = Instant::now();
        let passed = (0..1000)
            .filter(|i| t.ready(base + Duration::from_micros(i * 1000)))
            .count();
        assert!(passed <= 10, "{passed}");
        assert!(passed >= 9, "{passed}");
    }

    #[test]
    fn rate_and_eta_extrapolate_the_current_speed() {
        // 25 of 100 in 10 s = 2.5/s, 75 left = 30 s.
        assert_eq!(
            rate_and_eta(25, 100, Duration::from_secs(10)),
            (Some(2.5), Some(30.0))
        );
        assert_eq!(
            rate_and_eta(100, 100, Duration::from_secs(10)),
            (Some(10.0), Some(0.0))
        );
    }

    #[test]
    fn rate_and_eta_are_unknown_before_the_first_photo() {
        assert_eq!(rate_and_eta(0, 100, Duration::from_secs(5)), (None, None));
        assert_eq!(rate_and_eta(5, 100, Duration::ZERO), (None, None));
    }

    #[test]
    fn paused_time_does_not_count_as_working_time() {
        let base = Instant::now();
        let clock = Clock {
            started: Some(base),
            paused_at: Some(base + Duration::from_secs(6)),
            paused_total: Duration::from_secs(2),
        };
        // 10 s since the start, 2 s paused before, 4 s paused now: 4 s of work.
        assert_eq!(
            clock.active(base + Duration::from_secs(10)),
            Duration::from_secs(4)
        );
    }
}
