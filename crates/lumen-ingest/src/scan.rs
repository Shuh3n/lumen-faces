//! Scanning: walk the roots, hash the files, queue the new photos.

use std::collections::HashSet;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use lumen_core::content_key::{self, ContentKey};
use lumen_core::ids::RootId;
use lumen_core::ports::StoreError;
use lumen_store::{LibraryRoot, ScanOutcome, SqliteStore};
use rayon::prelude::*;

/// Extensions that are queued: decodable now (JPEG, PNG) or flagged `Unsupported`
/// later (HEIC and the common RAW formats).
const EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "heic", "heif", "cr2", "cr3", "nef", "nrw", "arw", "srf", "sr2", "dng",
    "raf", "orf", "rw2", "pef", "raw",
];

/// A file found under a root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScannedFile {
    /// Path relative to the root, with `/` separators.
    pub rel_path: String,
    /// Absolute path.
    pub abs_path: PathBuf,
}

/// Result of walking a folder.
#[derive(Debug, Default)]
pub struct Walk {
    /// Photo files, sorted by relative path.
    pub files: Vec<ScannedFile>,
    /// Folders that could not be read.
    pub errors: Vec<String>,
}

/// True for the extensions the scanner queues (case-insensitive).
pub fn is_scannable(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Walks `root` recursively and returns the scannable files, sorted.
pub fn collect_files(root: &Path) -> Walk {
    let mut walk = Walk::default();
    visit(root, "", &mut walk);
    walk.files.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    walk
}

fn visit(dir: &Path, prefix: &str, walk: &mut Walk) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            walk.errors.push(format!("{}: {e}", dir.display()));
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                walk.errors.push(format!("{}: {e}", dir.display()));
                continue;
            }
        };
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        match entry.file_type() {
            Ok(t) if t.is_dir() => visit(&path, &rel, walk),
            Ok(t) if t.is_file() && is_scannable(&path) => walk.files.push(ScannedFile {
                rel_path: rel,
                abs_path: path,
            }),
            Ok(_) => {}
            Err(e) => walk.errors.push(format!("{}: {e}", path.display())),
        }
    }
}

/// The content key of the file at `path`.
pub fn hash_file(path: &Path) -> io::Result<ContentKey> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    content_key::compute(&mut file, len)
}

/// What one scan changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScanSummary {
    /// Photo files found.
    pub files: usize,
    /// New photos queued.
    pub inserted: usize,
    /// Known photos at the same place.
    pub unchanged: usize,
    /// Known photos found at a new path.
    pub moved: usize,
    /// Missing photos found again.
    pub reappeared: usize,
    /// Pending photos no longer found.
    pub missing: usize,
    /// Copies of a photo that is already known and still in place (each
    /// photo is processed once; the copy is ignored).
    pub duplicates: usize,
    /// Finished photos whose file is gone. They keep their status and faces;
    /// only exporting their originals will fail.
    pub stale: usize,
    /// Files that could not be read.
    pub unreadable: usize,
}

impl ScanSummary {
    /// Adds another summary (one root) into this one.
    pub fn merge(&mut self, other: Self) {
        self.files += other.files;
        self.inserted += other.inserted;
        self.unchanged += other.unchanged;
        self.moved += other.moved;
        self.reappeared += other.reappeared;
        self.missing += other.missing;
        self.duplicates += other.duplicates;
        self.stale += other.stale;
        self.unreadable += other.unreadable;
    }
}

/// Why a root could not be scanned.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ScanError {
    /// The root's folder is not there (drive unplugged, folder moved).
    #[error(
        "root {id} ({label}) is not available: {} is not a folder. Plug the drive in or use `lumen root remap`.",
        path.display()
    )]
    RootUnavailable {
        /// The root.
        id: RootId,
        /// Its label.
        label: String,
        /// Where it was expected.
        path: PathBuf,
    },
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Receives progress and warnings while a root is scanned. Called from several threads.
pub trait ScanObserver: Sync {
    /// The walk of a root finished: it holds `count` photo files.
    fn files_found(&self, _count: usize) {}
    /// One file was hashed (successfully or not).
    fn file_hashed(&self) {}
    /// Something was skipped (unreadable folder or file); the scan goes on.
    fn warning(&self, _message: &str) {}
}

/// An observer that ignores everything.
pub struct NoObserver;

impl ScanObserver for NoObserver {}

/// Scans one root. Photos that were not seen are flagged `Missing` only when the
/// walk was complete (no unreadable folders or files), so a flaky drive never
/// hides photos.
pub fn scan_root(store: &SqliteStore, root: &LibraryRoot) -> Result<ScanSummary, ScanError> {
    scan_root_observed(store, root, &NoObserver)
}

/// Like [`scan_root`], reporting progress and warnings to `observer`.
pub fn scan_root_observed(
    store: &SqliteStore,
    root: &LibraryRoot,
    observer: &dyn ScanObserver,
) -> Result<ScanSummary, ScanError> {
    if !root.path.is_dir() {
        return Err(ScanError::RootUnavailable {
            id: root.id,
            label: root.label.clone(),
            path: root.path.clone(),
        });
    }
    let walk = collect_files(&root.path);
    for error in &walk.errors {
        observer.warning(&format!("cannot read folder {error}"));
    }
    observer.files_found(walk.files.len());
    let hashed: Vec<_> = walk
        .files
        .par_iter()
        .map(|f| {
            let key = hash_file(&f.abs_path);
            observer.file_hashed();
            (f, key)
        })
        .collect();

    let mut summary = ScanSummary {
        files: walk.files.len(),
        ..ScanSummary::default()
    };
    let mut seen = HashSet::new();
    for (file, key) in hashed {
        let key = match key {
            Ok(key) => key,
            Err(e) => {
                observer.warning(&format!("cannot read {}: {e}", file.abs_path.display()));
                summary.unreadable += 1;
                continue;
            }
        };
        seen.insert(key);
        match store.upsert_scanned_photo(root.id, &file.rel_path, key)? {
            ScanOutcome::Inserted => summary.inserted += 1,
            ScanOutcome::Unchanged => summary.unchanged += 1,
            ScanOutcome::Moved => summary.moved += 1,
            ScanOutcome::Reappeared => summary.reappeared += 1,
            ScanOutcome::Duplicate => summary.duplicates += 1,
        }
    }
    if walk.errors.is_empty() && summary.unreadable == 0 {
        summary.missing = store.mark_missing_except(root.id, &seen)?;
        summary.stale = store.count_stale_done(root.id, &seen)?;
    } else {
        observer.warning(&format!(
            "some files or folders could not be read, so missing photos were not flagged for root {}",
            root.id
        ));
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use lumen_store::Project;

    use super::*;

    #[test]
    fn photo_and_raw_extensions_are_scannable_case_insensitively() {
        for name in [
            "a.jpg", "a.JPG", "a.jpeg", "a.PNG", "a.heic", "a.HEIF", "a.CR2", "a.nef", "a.dng",
        ] {
            assert!(is_scannable(Path::new(name)), "{name}");
        }
        for name in ["a.txt", "a", "a.jpg.bak", ".jpg", "a.mp4", "a.gif"] {
            assert!(!is_scannable(Path::new(name)), "{name}");
        }
    }

    fn write(root: &Path, rel: &str, bytes: &[u8]) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, bytes).expect("write");
    }

    #[test]
    fn collect_walks_recursively_sorted_with_forward_slashes() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(dir.path(), "b.jpg", b"1");
        write(dir.path(), "a/z.PNG", b"2");
        write(dir.path(), "a/deep/c.heic", b"3");
        write(dir.path(), "notes.txt", b"ignored");
        let walk = collect_files(dir.path());
        let rels: Vec<_> = walk.files.iter().map(|f| f.rel_path.as_str()).collect();
        assert_eq!(rels, ["a/deep/c.heic", "a/z.PNG", "b.jpg"]);
        assert!(walk.errors.is_empty());
        assert!(walk.files.iter().all(|f| f.abs_path.is_file()));
    }

    #[test]
    fn an_unreadable_folder_is_reported_not_fatal() {
        let walk = collect_files(Path::new("Z:/definitely/not/here"));
        assert!(walk.files.is_empty());
        assert_eq!(walk.errors.len(), 1);
    }

    struct Fixture {
        _dir: tempfile::TempDir,
        lib: PathBuf,
        project: Project,
        root: LibraryRoot,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().expect("tempdir");
        let lib = dir.path().join("lib");
        fs::create_dir_all(&lib).expect("mkdir");
        let project = Project::create(&dir.path().join("p.lumen")).expect("project");
        let id = project.store().add_root(&lib, "lib").expect("root");
        let root = project.store().roots().expect("roots").remove(0);
        assert_eq!(root.id, id);
        Fixture {
            _dir: dir,
            lib,
            project,
            root,
        }
    }

    fn scan(f: &Fixture) -> ScanSummary {
        scan_root(f.project.store(), &f.root).expect("scan")
    }

    #[test]
    fn scan_queues_new_photos_and_rescan_is_a_no_op() {
        let f = fixture();
        write(&f.lib, "a.jpg", b"alpha");
        write(&f.lib, "sub/b.PNG", b"bravo");
        write(&f.lib, "c.heic", b"charlie");
        write(&f.lib, "notes.txt", b"ignored");
        let first = scan(&f);
        assert_eq!((first.files, first.inserted), (3, 3));
        let second = scan(&f);
        assert_eq!(
            (second.unchanged, second.inserted, second.missing),
            (3, 0, 0)
        );
    }

    #[test]
    fn scan_notices_renames_removals_and_returns() {
        let f = fixture();
        write(&f.lib, "a.jpg", b"alpha");
        write(&f.lib, "b.jpg", b"bravo");
        scan(&f);

        fs::rename(f.lib.join("a.jpg"), f.lib.join("a2.jpg")).expect("rename");
        let s = scan(&f);
        assert_eq!((s.moved, s.unchanged), (1, 1));

        fs::remove_file(f.lib.join("b.jpg")).expect("remove");
        assert_eq!(scan(&f).missing, 1);

        write(&f.lib, "b.jpg", b"bravo");
        assert_eq!(scan(&f).reappeared, 1);
    }

    #[test]
    fn scanning_a_root_that_is_not_there_fails_and_flags_nothing() {
        let f = fixture();
        write(&f.lib, "a.jpg", b"alpha");
        scan(&f);
        fs::remove_dir_all(&f.lib).expect("unplug");
        assert!(matches!(
            scan_root(f.project.store(), &f.root),
            Err(ScanError::RootUnavailable { .. })
        ));
        use lumen_core::ports::ProjectStore;
        assert_eq!(f.project.store().counts().expect("counts").missing, 0);
    }

    fn finish_photo(f: &Fixture, rel: &str) -> lumen_core::ids::PhotoId {
        use lumen_core::ports::ProjectStore;
        let photo = f
            .project
            .store()
            .photo_by_rel_path(f.root.id, rel)
            .expect("lookup")
            .expect("known photo");
        let claimed = f.project.store().claim_next(None, 100).expect("claim");
        assert!(claimed.iter().any(|p| p.id == photo.id));
        f.project
            .store()
            .complete(photo.id, vec![lumen_core::testing::face(&[1.0], 80.0)], "m")
            .expect("complete");
        photo.id
    }

    #[test]
    fn a_finished_photo_whose_file_disappears_stays_done_and_is_counted_stale() {
        use lumen_core::photo::PhotoStatus;
        use lumen_core::ports::ProjectStore;
        let f = fixture();
        write(&f.lib, "a.jpg", b"alpha");
        scan(&f);
        let id = finish_photo(&f, "a.jpg");

        fs::remove_file(f.lib.join("a.jpg")).expect("delete original");
        let s = scan(&f);
        assert_eq!((s.stale, s.missing), (1, 0));
        let photo = f.project.store().photo(id).expect("read").expect("row");
        assert_eq!(photo.status, PhotoStatus::Done, "finished work is kept");
        assert_eq!(
            f.project.store().faces_of_photo(id).expect("faces").len(),
            1,
            "its faces and decisions stay"
        );
        assert_eq!(f.project.store().counts().expect("counts").done, 1);

        // The file comes back: the same row is found again, nothing re-queued.
        write(&f.lib, "a.jpg", b"alpha");
        let s = scan(&f);
        assert_eq!((s.stale, s.unchanged, s.inserted), (0, 1, 0));
    }

    #[test]
    fn duplicate_files_are_processed_once_and_the_copy_is_ignored() {
        use lumen_core::ports::ProjectStore;
        let f = fixture();
        write(&f.lib, "a.jpg", b"same bytes");
        write(&f.lib, "copy/a-copy.jpg", b"same bytes");
        let first = scan(&f);
        assert_eq!(
            (first.files, first.inserted, first.duplicates),
            (2, 1, 1),
            "first path in sorted order wins"
        );
        assert_eq!(f.project.store().counts().expect("counts").pending, 1);
        let kept = f
            .project
            .store()
            .photo_by_rel_path(f.root.id, "a.jpg")
            .expect("lookup");
        assert!(kept.is_some(), "the first copy owns the row");

        // Rescans are stable: no flapping between the two paths.
        let again = scan(&f);
        assert_eq!((again.unchanged, again.duplicates, again.moved), (1, 1, 0));

        // If the owning copy is deleted, the surviving copy takes over the row.
        fs::remove_file(f.lib.join("a.jpg")).expect("remove first copy");
        let s = scan(&f);
        assert_eq!((s.moved, s.duplicates, s.missing), (1, 0, 0));
        assert!(
            f.project
                .store()
                .photo_by_rel_path(f.root.id, "copy/a-copy.jpg")
                .expect("lookup")
                .is_some()
        );
    }

    #[test]
    fn the_observer_sees_the_file_count_and_every_hash() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        #[derive(Default)]
        struct Counting {
            found: AtomicUsize,
            hashed: AtomicUsize,
        }
        impl ScanObserver for Counting {
            fn files_found(&self, count: usize) {
                self.found.store(count, Ordering::SeqCst);
            }
            fn file_hashed(&self) {
                self.hashed.fetch_add(1, Ordering::SeqCst);
            }
        }

        let f = fixture();
        for i in 0..5 {
            write(
                &f.lib,
                &format!("p{i}.jpg"),
                format!("photo {i}").as_bytes(),
            );
        }
        let observer = Counting::default();
        scan_root_observed(f.project.store(), &f.root, &observer).expect("scan");
        assert_eq!(observer.found.load(Ordering::SeqCst), 5);
        assert_eq!(observer.hashed.load(Ordering::SeqCst), 5);
    }
}
