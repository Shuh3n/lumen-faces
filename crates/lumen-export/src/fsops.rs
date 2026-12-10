//! Filesystem primitives: atomic writes (`*.partial` then rename), hardlink
//! with copy fallback, and cleanup of leftovers from a killed export.

use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Component, Path, PathBuf};

use crate::error::ExportError;

/// Suffix of files that are still being written. Never visible under a final name.
pub const PARTIAL_SUFFIX: &str = ".partial";

/// How a photo reached its destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// A hardlink: no extra disk space, same volume.
    Hardlink,
    /// A copy (different volume, FAT/exFAT/USB, link refused).
    Copy,
    /// The destination already held a file of the same size (a previous
    /// attempt finished it): nothing to do.
    AlreadyPresent,
}

/// `<target>.partial`, next to the target.
pub fn partial_path(target: &Path) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(PARTIAL_SUFFIX);
    target.with_file_name(name)
}

/// Joins a plan-relative target onto the output folder, refusing anything
/// that could escape it (absolute paths, `..`, drive prefixes).
pub fn resolve_target(out_dir: &Path, relative: &str) -> Result<PathBuf, ExportError> {
    let rel = Path::new(relative);
    let safe = !relative.is_empty() && rel.components().all(|c| matches!(c, Component::Normal(_)));
    if !safe {
        return Err(ExportError::Invalid(format!(
            "unsafe export target {relative:?}"
        )));
    }
    Ok(out_dir.join(rel))
}

fn ensure_parent(target: &Path) -> Result<(), ExportError> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| ExportError::io(format!("create folder {}", parent.display()), &e))?;
    }
    Ok(())
}

/// Writes `target` atomically: `write` fills `<target>.partial`, which is
/// flushed to disk and renamed over the target. A crash leaves at most the
/// `.partial`.
pub fn write_atomic(
    target: &Path,
    write: impl FnOnce(&mut BufWriter<File>) -> Result<(), ExportError>,
) -> Result<(), ExportError> {
    ensure_parent(target)?;
    let partial = partial_path(target);
    let result = (|| {
        let file = File::create(&partial)
            .map_err(|e| ExportError::io(format!("create {}", partial.display()), &e))?;
        let mut out = BufWriter::new(file);
        write(&mut out)?;
        out.flush()
            .map_err(|e| ExportError::io(format!("write {}", partial.display()), &e))?;
        out.get_ref()
            .sync_all()
            .map_err(|e| ExportError::io(format!("sync {}", partial.display()), &e))?;
        drop(out);
        fs::rename(&partial, target)
            .map_err(|e| ExportError::io(format!("finish {}", target.display()), &e))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result
}

/// Hardlinks `src` to `dst`, falling back to an atomic copy when linking is
/// not possible. A `dst` that already holds a file of the same size is kept.
pub fn place_file(src: &Path, dst: &Path) -> Result<Placement, ExportError> {
    place_file_with(src, dst, &|s, d| fs::hard_link(s, d))
}

/// [`place_file`] with an injectable linker (tests force the fallback).
pub fn place_file_with(
    src: &Path,
    dst: &Path,
    link: &dyn Fn(&Path, &Path) -> io::Result<()>,
) -> Result<Placement, ExportError> {
    let src_len = fs::metadata(src)
        .map_err(|e| ExportError::io(format!("read {}", src.display()), &e))?
        .len();
    if let Ok(existing) = fs::metadata(dst) {
        if existing.is_file() && existing.len() == src_len {
            return Ok(Placement::AlreadyPresent);
        }
        // Something else sits there (a stale or truncated file): replace it.
        fs::remove_file(dst)
            .map_err(|e| ExportError::io(format!("replace {}", dst.display()), &e))?;
    }
    ensure_parent(dst)?;
    if link(src, dst).is_ok() {
        return Ok(Placement::Hardlink);
    }
    let partial = partial_path(dst);
    let result = fs::copy(src, &partial)
        .map_err(|e| ExportError::io(format!("copy to {}", dst.display()), &e))
        .and_then(|_| {
            fs::OpenOptions::new()
                .write(true)
                .open(&partial)
                .and_then(|f| f.sync_all())
                .map_err(|e| ExportError::io(format!("sync {}", partial.display()), &e))
        })
        .and_then(|()| {
            fs::rename(&partial, dst)
                .map_err(|e| ExportError::io(format!("finish {}", dst.display()), &e))
        });
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result.map(|()| Placement::Copy)
}

/// Deletes `*.partial` files left by a killed export, in `out_dir/<folder>/`
/// (person folders, `Collages`, `Zips`). The suffix is reserved for the
/// exporter. Returns how many were removed.
pub fn remove_partials(out_dir: &Path) -> usize {
    let mut removed = 0;
    let Ok(top) = fs::read_dir(out_dir) else {
        return 0;
    };
    for entry in top.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Ok(inner) = fs::read_dir(&path) else {
            continue;
        };
        for file in inner.flatten() {
            let p = file.path();
            let is_partial = p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(PARTIAL_SUFFIX));
            if is_partial && p.is_file() && fs::remove_file(&p).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn partial_path_appends_the_suffix_to_the_file_name() {
        assert_eq!(
            partial_path(Path::new("out/Ana/a.jpg")),
            Path::new("out/Ana/a.jpg.partial")
        );
    }

    #[test]
    fn targets_cannot_escape_the_output_folder() {
        let out = Path::new("out");
        assert_eq!(
            resolve_target(out, "Ana/a.jpg").unwrap(),
            Path::new("out").join("Ana").join("a.jpg")
        );
        for bad in [
            "",
            "../x.jpg",
            "Ana/../../x",
            "/abs.jpg",
            "C:/abs.jpg",
            "C:\\x",
            "./a",
        ] {
            assert!(resolve_target(out, bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn write_atomic_publishes_only_the_finished_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("Zips").join("a.zip");
        write_atomic(&target, |w| {
            w.write_all(b"data").unwrap();
            assert!(!target.exists(), "not visible while writing");
            assert!(partial_path(&target).exists());
            Ok(())
        })
        .unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"data");
        assert!(!partial_path(&target).exists());
    }

    #[test]
    fn a_failed_write_leaves_neither_target_nor_partial() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("a.bin");
        let err = write_atomic(&target, |w| {
            w.write_all(b"half").unwrap();
            Err(ExportError::Render("boom".into()))
        });
        assert!(err.is_err());
        assert!(!target.exists());
        assert!(!partial_path(&target).exists());
    }

    #[test]
    fn write_atomic_replaces_an_existing_target() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("a.bin");
        fs::write(&target, b"old").unwrap();
        write_atomic(&target, |w| {
            w.write_all(b"new").unwrap();
            Ok(())
        })
        .unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
    }

    #[test]
    fn same_volume_files_are_hardlinked() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("lib").join("a.jpg");
        let dst = dir.path().join("out").join("Ana").join("a.jpg");
        write(&src, b"original");
        assert_eq!(place_file(&src, &dst).unwrap(), Placement::Hardlink);
        assert_eq!(fs::read(&dst).unwrap(), b"original");
        // Same inode: a write through one name shows through the other.
        fs::OpenOptions::new()
            .write(true)
            .open(&src)
            .unwrap()
            .write_all(b"ORIGINAL")
            .unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"ORIGINAL");
    }

    #[test]
    fn a_refused_link_falls_back_to_an_independent_copy() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a.jpg");
        let dst = dir.path().join("out").join("a.jpg");
        write(&src, b"original");
        let refuse = |_: &Path, _: &Path| Err(io::Error::other("cross-device link"));
        assert_eq!(
            place_file_with(&src, &dst, &refuse).unwrap(),
            Placement::Copy
        );
        assert_eq!(fs::read(&dst).unwrap(), b"original");
        assert!(!partial_path(&dst).exists());
        fs::write(&src, b"changed!").unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"original", "a copy, not a link");
    }

    #[test]
    fn an_existing_file_of_the_same_size_is_kept_and_a_different_one_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a.jpg");
        let dst = dir.path().join("out").join("a.jpg");
        write(&src, b"12345");
        write(&dst, b"abcde");
        assert_eq!(place_file(&src, &dst).unwrap(), Placement::AlreadyPresent);
        assert_eq!(fs::read(&dst).unwrap(), b"abcde");
        write(&dst, b"truncated-leftover");
        assert_eq!(place_file(&src, &dst).unwrap(), Placement::Hardlink);
        assert_eq!(fs::read(&dst).unwrap(), b"12345");
    }

    #[test]
    fn a_missing_source_is_an_error_that_names_the_path() {
        let dir = tempfile::tempdir().unwrap();
        let err = place_file(&dir.path().join("nope.jpg"), &dir.path().join("x.jpg"));
        assert!(err.unwrap_err().to_string().contains("nope.jpg"));
    }

    #[test]
    fn remove_partials_only_touches_partial_files_one_folder_deep() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path();
        write(&out.join("Ana").join("a.jpg"), b"keep");
        write(&out.join("Ana").join("b.jpg.partial"), b"junk");
        write(&out.join("Zips").join("Ana.zip.partial"), b"junk");
        write(&out.join("Collages").join("Ana_01.jpg"), b"keep");
        write(&out.join("loose.partial"), b"outside");
        assert_eq!(remove_partials(out), 2);
        assert!(out.join("Ana").join("a.jpg").exists());
        assert!(out.join("Collages").join("Ana_01.jpg").exists());
        assert!(!out.join("Ana").join("b.jpg.partial").exists());
        assert!(!out.join("Zips").join("Ana.zip.partial").exists());
        assert_eq!(remove_partials(&out.join("nonexistent")), 0);
    }
}
