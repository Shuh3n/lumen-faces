//! Progress math, throttling, and the sinks that turn runner/scanner callbacks into events.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use lumen_core::export::{ExportEvent, ExportSink};
use lumen_core::ports::{ProgressEvent, ProgressSink};
use lumen_ingest::scan::ScanObserver;

use super::events::{
    AppEvent, EngineFallback, EventSink, ExportProgress, ProcessProgress, ScanProgress,
};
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

/// Working time of a run: wall time without the pauses.
#[derive(Default)]
pub struct Clock {
    started: Option<Instant>,
    paused_at: Option<Instant>,
    paused_total: Duration,
}

impl Clock {
    pub fn start(&mut self, now: Instant) {
        self.started = Some(now);
    }

    pub fn pause(&mut self, now: Instant) {
        if self.paused_at.is_none() {
            self.paused_at = Some(now);
        }
    }

    pub fn resume(&mut self, now: Instant) {
        if let Some(at) = self.paused_at.take() {
            self.paused_total += now.saturating_duration_since(at);
        }
    }

    pub fn active(&self, now: Instant) -> Duration {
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
                // A run started again after a stuck one counts on from what was already done.
                self.total.store(
                    self.processed.load(Ordering::SeqCst) + total,
                    Ordering::SeqCst,
                );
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
            // Handled by the job, which knows the folders and whether the engine is stuck.
            ProgressEvent::RootUnavailable { .. } | ProgressEvent::WatchdogFired { .. } => {}
        }
    }
}

#[derive(Default)]
struct ExportTally {
    total: usize,
    done: usize,
    /// Files already made before this call (a resumed export).
    first_done: usize,
    failed: usize,
    person: Option<String>,
}

/// Turns the exporter's events into throttled `export-progress` events. The clock is shared
/// with whoever sees pauses, so the time left does not count the time spent paused.
pub struct ExportProgressSink {
    out: Arc<dyn EventSink>,
    throttle: Throttle,
    clock: Arc<Mutex<Clock>>,
    tally: Mutex<ExportTally>,
}

impl ExportProgressSink {
    pub fn new(out: Arc<dyn EventSink>, interval: Duration, clock: Arc<Mutex<Clock>>) -> Self {
        Self {
            out,
            throttle: Throttle::new(interval),
            clock,
            tally: Mutex::new(ExportTally::default()),
        }
    }

    fn snapshot(&self) -> Option<ExportProgress> {
        let tally = self.tally.lock().ok()?;
        let active = self
            .clock
            .lock()
            .map_or(Duration::ZERO, |c| c.active(Instant::now()));
        // A failed file took its time too, and it is not waiting any more.
        let attempted = tally.done.saturating_sub(tally.first_done) + tally.failed;
        let planned = tally.total.saturating_sub(tally.first_done);
        let (_, eta_seconds) = rate_and_eta(attempted, planned, active);
        Some(ExportProgress {
            done: tally.done,
            total: tally.total,
            failed: tally.failed,
            person_name: tally.person.clone(),
            eta_seconds,
        })
    }

    fn send(&self, force: bool) {
        if (force || self.throttle.ready(Instant::now()))
            && let Some(progress) = self.snapshot()
        {
            self.out.emit(AppEvent::ExportProgress(progress));
        }
    }

    fn update(&self, change: impl FnOnce(&mut ExportTally)) {
        if let Ok(mut tally) = self.tally.lock() {
            change(&mut tally);
        }
    }
}

impl ExportSink for ExportProgressSink {
    fn emit(&self, event: ExportEvent) {
        match event {
            ExportEvent::Planned { total, done, .. } => {
                self.update(|t| {
                    t.total = total;
                    t.done = done;
                    t.first_done = done;
                });
                if let Ok(mut clock) = self.clock.lock() {
                    clock.start(Instant::now());
                }
                self.send(true);
            }
            ExportEvent::ItemDone {
                person_name,
                done,
                total,
                ..
            } => {
                self.update(|t| {
                    t.done = done;
                    t.total = total;
                    t.person = Some(person_name);
                });
                self.send(false);
            }
            ExportEvent::ItemFailed {
                person_name,
                done,
                total,
                ..
            } => {
                self.update(|t| {
                    t.done = done;
                    t.total = total;
                    t.failed += 1;
                    t.person = Some(person_name);
                });
                self.send(false);
            }
            ExportEvent::Finished { .. } => self.send(true),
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

    #[derive(Default)]
    struct Collect(Mutex<Vec<ExportProgress>>);

    impl EventSink for Collect {
        fn emit(&self, event: AppEvent) {
            if let AppEvent::ExportProgress(p) = event {
                self.0.lock().expect("collect").push(p);
            }
        }
    }

    fn export_sink(interval: Duration) -> (Arc<Collect>, ExportProgressSink) {
        let out = Arc::new(Collect::default());
        let sink = ExportProgressSink::new(
            Arc::clone(&out) as Arc<dyn EventSink>,
            interval,
            Arc::new(Mutex::new(Clock::default())),
        );
        (out, sink)
    }

    fn item_done(done: usize, total: usize) -> ExportEvent {
        ExportEvent::ItemDone {
            person: lumen_core::ids::PersonId(1),
            person_name: "Ana".to_owned(),
            kind: lumen_core::export::ExportKind::File,
            done,
            total,
        }
    }

    fn planned(total: usize, done: usize) -> ExportEvent {
        ExportEvent::Planned {
            run: lumen_core::export::ExportRunId(1),
            total,
            done,
            resumed: done > 0,
        }
    }

    #[test]
    fn a_thousand_exported_files_in_a_burst_make_a_handful_of_events() {
        let (out, sink) = export_sink(PROGRESS_INTERVAL);
        sink.emit(planned(1000, 0));
        for done in 1..=1000 {
            sink.emit(item_done(done, 1000));
        }
        sink.emit(ExportEvent::Finished {
            run: lumen_core::export::ExportRunId(1),
            counts: lumen_core::export::ExportCounts {
                pending: 0,
                done: 1000,
                failed: 0,
            },
            stopped: false,
        });
        let events = out.0.lock().expect("collect");
        assert!(events.len() <= 5, "{} events", events.len());
        let last = events.last().expect("a last event");
        assert_eq!((last.done, last.total), (1000, 1000));
        assert_eq!(last.person_name.as_deref(), Some("Ana"));
    }

    #[test]
    fn export_progress_starts_where_a_resumed_export_left_off_and_has_no_eta_yet() {
        let (out, sink) = export_sink(PROGRESS_INTERVAL);
        sink.emit(planned(50, 20));
        let events = out.0.lock().expect("collect");
        assert_eq!((events[0].done, events[0].total), (20, 50));
        assert_eq!(events[0].eta_seconds, None);
        assert_eq!(events[0].person_name, None);
    }

    #[test]
    fn failed_files_are_counted_and_do_not_move_the_bar() {
        let (out, sink) = export_sink(Duration::ZERO);
        sink.emit(planned(10, 0));
        sink.emit(ExportEvent::ItemFailed {
            person: lumen_core::ids::PersonId(1),
            person_name: "Ana".to_owned(),
            kind: lumen_core::export::ExportKind::File,
            reason: "boom".to_owned(),
            done: 0,
            total: 10,
        });
        let events = out.0.lock().expect("collect");
        let last = events.last().expect("event");
        assert_eq!((last.done, last.failed), (0, 1));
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
