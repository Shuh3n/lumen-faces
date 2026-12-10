//! The export use-case: prepare a persisted plan (or resume the interrupted
//! one), then execute its pending items atomically, one by one.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use lumen_core::disk::{DiskSpace, ensure_free_space};
use lumen_core::export::{
    ExportCounts, ExportEvent, ExportItem, ExportKind, ExportRun, ExportRunId, ExportSink,
    ExportStore,
};
use lumen_core::ids::{PersonId, RootId};
use lumen_core::ports::DecodedImage;
use lumen_core::processing::{RunControl, RunState};
use lumen_engine::FastPhotoDecoder;

use crate::collage::{SheetInfo, render_sheet};
use crate::error::ExportError;
use crate::fsops::{place_file, remove_partials, resolve_target, write_atomic};
use crate::options::ExportOptions;
use crate::payload::{Payload, PayloadPhoto};
use crate::plan::build_plan;
use crate::zipw::ZipWriter;

/// Long-side bound of photos decoded for collage tiles. A tile is at most
/// ~1100 px wide; this keeps cover-cropped tiles sharp without decoding full frames.
const COLLAGE_DECODE_MAX_SIDE: u32 = 2000;
const BATCH: usize = 32;
/// Room left for temp files and the filesystem on top of the estimated output.
const EXPORT_HEADROOM: u64 = 64 * 1024 * 1024;
/// Rough size of one rendered collage sheet.
const COLLAGE_SHEET_ESTIMATE: u64 = 8 * 1024 * 1024;
const PAUSE_POLL: Duration = Duration::from_millis(100);

/// A run ready to execute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedExport {
    /// The persisted run.
    pub run: ExportRun,
    /// Options the run was planned with (the interrupted run's own options
    /// when resuming).
    pub options: ExportOptions,
    /// It continues an interrupted run instead of planning a new one.
    pub resumed: bool,
}

/// What an export call achieved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportOutcome {
    /// The run.
    pub run: ExportRunId,
    /// Items per status when the call ended.
    pub counts: ExportCounts,
    /// The call continued an interrupted run.
    pub resumed: bool,
    /// The call stopped on request before the plan was exhausted.
    pub stopped: bool,
    /// The run is complete (no pending item left; failed ones stay failed).
    pub finished: bool,
}

/// The export use-case.
pub struct Exporter;

/// Absolute, normalized text of the output folder: the run's identity.
fn out_key(out_dir: &Path) -> Result<String, ExportError> {
    let abs = std::path::absolute(out_dir)
        .map_err(|e| ExportError::io(format!("resolve {}", out_dir.display()), &e))?;
    Ok(abs.to_string_lossy().into_owned())
}

impl Exporter {
    /// Resumes the interrupted run for `out_dir` with the same `options`, or
    /// plans a new one from the current decisions.
    ///
    /// Resuming finishes the persisted plan as it was (decisions made since
    /// are picked up by the next export, which plans a new, incremental
    /// run). A new run skips every file the previous runs already wrote
    /// with identical content.
    pub fn prepare<S: ExportStore + ?Sized>(
        store: &S,
        out_dir: &Path,
        options: &ExportOptions,
    ) -> Result<PreparedExport, ExportError> {
        let key = out_key(out_dir)?;
        let text = options.to_text();
        if let Some(run) = store.open_export_run(&key, &text)? {
            if store.export_counts(run.id)?.pending > 0 {
                return Ok(PreparedExport {
                    options: ExportOptions::from_text(&run.options)?,
                    run,
                    resumed: true,
                });
            }
            // Nothing left to do (all done, or only given-up failures): the
            // run is complete, so plan a fresh one from the current decisions.
            store.finish_export_run(run.id)?;
        }
        let items = build_plan(store, &key, Path::new(&key), options)?;
        let run = store.create_export_run(&key, &text, items)?;
        Ok(PreparedExport {
            run,
            options: options.clone(),
            resumed: false,
        })
    }

    /// [`Exporter::run`] that first checks the output volume has room (see
    /// [`Exporter::execute_guarded`]).
    pub fn run_guarded<S: ExportStore + ?Sized>(
        store: &S,
        out_dir: &Path,
        options: &ExportOptions,
        control: &RunControl,
        sink: &dyn ExportSink,
        disk: &dyn DiskSpace,
    ) -> Result<ExportOutcome, ExportError> {
        let prepared = Self::prepare(store, out_dir, options)?;
        Self::execute_guarded(store, out_dir, &prepared, control, sink, disk)
    }

    /// Like [`Exporter::execute`], but fails early with
    /// [`ExportError::LowDiskSpace`] when the volume of `out_dir` cannot hold
    /// the pending output. Nothing is written in that case and the run stays
    /// resumable: free some space and call again.
    ///
    /// Estimate: zips need the size of their photos, a collage sheet is
    /// counted as 8 MiB, plain files as 0 (they are hard links when the
    /// source is on the same volume), plus 64 MiB of headroom.
    pub fn execute_guarded<S: ExportStore + ?Sized>(
        store: &S,
        out_dir: &Path,
        prepared: &PreparedExport,
        control: &RunControl,
        sink: &dyn ExportSink,
        disk: &dyn DiskSpace,
    ) -> Result<ExportOutcome, ExportError> {
        let needed = estimate_pending_bytes(store, prepared.run.id)?;
        ensure_free_space(disk, out_dir, needed)?;
        Self::execute(store, out_dir, prepared, control, sink)
    }

    /// Prepares and executes in one call.
    pub fn run<S: ExportStore + ?Sized>(
        store: &S,
        out_dir: &Path,
        options: &ExportOptions,
        control: &RunControl,
        sink: &dyn ExportSink,
    ) -> Result<ExportOutcome, ExportError> {
        let prepared = Self::prepare(store, out_dir, options)?;
        Self::execute(store, out_dir, &prepared, control, sink)
    }

    /// Executes the pending items of a prepared run. Every item is written to
    /// a `.partial` next to its target and renamed, then marked done, so a
    /// kill at any instant leaves only complete files plus ignorable
    /// partials, which the next call removes. Failed items (fewer than
    /// `EXPORT_MAX_ATTEMPTS` attempts) are retried once per call.
    pub fn execute<S: ExportStore + ?Sized>(
        store: &S,
        out_dir: &Path,
        prepared: &PreparedExport,
        control: &RunControl,
        sink: &dyn ExportSink,
    ) -> Result<ExportOutcome, ExportError> {
        let run = prepared.run.id;
        let out_dir = std::path::absolute(out_dir)
            .map_err(|e| ExportError::io(format!("resolve {}", out_dir.display()), &e))?;
        let names: HashMap<PersonId, String> = store.export_people()?.into_iter().collect();
        let roots: HashMap<RootId, PathBuf> = store.export_root_paths()?.into_iter().collect();

        remove_partials(&out_dir);
        store.retry_failed_export_items(run)?;
        let counts = store.export_counts(run)?;
        let total = counts.total();
        let mut done = counts.done;
        sink.emit(ExportEvent::Planned {
            run,
            total,
            done,
            resumed: prepared.resumed,
        });

        let ctx = ItemContext {
            out_dir: &out_dir,
            roots: &roots,
            options: &prepared.options,
            names: &names,
            decoder: FastPhotoDecoder::new(|_| None).with_max_side(COLLAGE_DECODE_MAX_SIDE),
            sink,
        };
        let mut stopped = false;
        'run: loop {
            let batch = store.pending_export_items(run, None, BATCH)?;
            if batch.is_empty() {
                break;
            }
            for item in batch {
                loop {
                    match control.state() {
                        RunState::Running => break,
                        RunState::Paused => thread::sleep(PAUSE_POLL),
                        RunState::Stopping => {
                            stopped = true;
                            break 'run;
                        }
                    }
                }
                let person_name = names.get(&item.person).cloned().unwrap_or_default();
                match ctx.write(&item) {
                    Ok(()) => {
                        store.mark_export_item_done(item.id)?;
                        done += 1;
                        sink.emit(ExportEvent::ItemDone {
                            person: item.person,
                            person_name,
                            kind: item.kind,
                            done,
                            total,
                        });
                    }
                    Err(error) => {
                        let reason = error.to_string();
                        store.mark_export_item_failed(item.id, &reason)?;
                        sink.emit(ExportEvent::ItemFailed {
                            person: item.person,
                            person_name,
                            kind: item.kind,
                            reason,
                            done,
                            total,
                        });
                    }
                }
            }
        }

        remove_partials(&out_dir);
        let counts = store.export_counts(run)?;
        let finished = !stopped && counts.pending == 0;
        if finished {
            store.finish_export_run(run)?;
        }
        sink.emit(ExportEvent::Finished {
            run,
            counts,
            stopped,
        });
        Ok(ExportOutcome {
            run,
            counts,
            resumed: prepared.resumed,
            stopped,
            finished,
        })
    }
}

/// Estimated bytes the pending items of `run` will write.
fn estimate_pending_bytes<S: ExportStore + ?Sized>(
    store: &S,
    run: ExportRunId,
) -> Result<u64, ExportError> {
    let roots: HashMap<RootId, PathBuf> = store.export_root_paths()?.into_iter().collect();
    let mut needed = EXPORT_HEADROOM;
    let mut after = None;
    loop {
        let batch = store.pending_export_items(run, after, BATCH)?;
        let Some(last) = batch.last() else {
            return Ok(needed);
        };
        after = Some(last.id);
        for item in &batch {
            match item.kind {
                ExportKind::File => {}
                ExportKind::Collage => needed = needed.saturating_add(COLLAGE_SHEET_ESTIMATE),
                ExportKind::Zip => {
                    let Ok(payload) = Payload::decode(&item.payload) else {
                        continue;
                    };
                    for photo in &payload.photos {
                        let size = roots
                            .get(&photo.root)
                            .and_then(|r| fs::metadata(r.join(&photo.rel_path)).ok())
                            .map_or(0, |m| m.len());
                        needed = needed.saturating_add(size);
                    }
                }
            }
        }
    }
}

struct ItemContext<'a> {
    out_dir: &'a Path,
    roots: &'a HashMap<RootId, PathBuf>,
    options: &'a ExportOptions,
    names: &'a HashMap<PersonId, String>,
    decoder: FastPhotoDecoder,
    sink: &'a dyn ExportSink,
}

impl ItemContext<'_> {
    fn source(&self, photo: &PayloadPhoto) -> Result<PathBuf, ExportError> {
        let root = self.roots.get(&photo.root).ok_or_else(|| {
            ExportError::Invalid(format!("library root {} no longer exists", photo.root))
        })?;
        Ok(root.join(&photo.rel_path))
    }

    fn write(&self, item: &ExportItem) -> Result<(), ExportError> {
        let target = resolve_target(self.out_dir, &item.target_path)?;
        let payload = Payload::decode(&item.payload)?;
        match item.kind {
            ExportKind::File => self.write_file(item, &payload, &target)?,
            ExportKind::Collage => self.write_collage(item, &payload, &target)?,
            ExportKind::Zip => self.write_zip(item, &payload, &target)?,
        }
        self.sink.item_published(item);
        Ok(())
    }

    fn write_file(
        &self,
        item: &ExportItem,
        payload: &Payload,
        target: &Path,
    ) -> Result<(), ExportError> {
        let [photo] = payload.photos.as_slice() else {
            return Err(ExportError::Invalid("a file item needs one photo".into()));
        };
        let source = self.source(photo)?;
        self.sink.item_staged(item);
        place_file(&source, target).map(|_| ())
    }

    fn write_collage(
        &self,
        item: &ExportItem,
        payload: &Payload,
        target: &Path,
    ) -> Result<(), ExportError> {
        let (page, pages) = payload
            .sheet
            .ok_or_else(|| ExportError::Invalid("a collage item needs a sheet header".into()))?;
        let mut images: Vec<DecodedImage> = Vec::with_capacity(payload.photos.len());
        for photo in &payload.photos {
            let path = self.source(photo)?;
            images.push(
                self.decoder
                    .decode_path(&path)
                    .map_err(|e| ExportError::Decode {
                        path: path.display().to_string(),
                        message: e.to_string(),
                    })?,
            );
        }
        let person_name = self.names.get(&item.person).map_or("", String::as_str);
        let info = SheetInfo {
            person: person_name,
            event: &self.options.event_name,
            page,
            pages,
        };
        let jpeg = render_sheet(self.options.collage_layout, &info, &images)?;
        write_atomic(target, |out| {
            out.write_all(&jpeg)
                .map_err(|e| ExportError::io(format!("write {}", target.display()), &e))?;
            self.sink.item_staged(item);
            Ok(())
        })
    }

    fn write_zip(
        &self,
        item: &ExportItem,
        payload: &Payload,
        target: &Path,
    ) -> Result<(), ExportError> {
        write_atomic(target, |out| {
            let mut zip = ZipWriter::new(out);
            for photo in &payload.photos {
                let path = self.source(photo)?;
                let data = fs::read(&path)
                    .map_err(|e| ExportError::io(format!("read {}", path.display()), &e))?;
                zip.add(&photo.name, &data)
                    .map_err(|e| ExportError::io(format!("zip {}", photo.name), &e))?;
            }
            zip.finish()
                .map_err(|e| ExportError::io(format!("finish {}", target.display()), &e))?;
            self.sink.item_staged(item);
            Ok(())
        })
    }
}
