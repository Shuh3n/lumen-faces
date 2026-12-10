//! Help when something went wrong: the notice after an automatic repair and the report a person
//! can save and send to whoever helps them.

use std::path::Path;

use lumen_store::{DiagnosticsInput, Recovery, build_diagnostics};

use super::error::AppError;
use super::types::RecoveryNotice;
use super::{AppService, now_secs};

/// What the person is told after a repair.
pub(super) fn notice_of(recovery: &Recovery) -> RecoveryNotice {
    RecoveryNotice {
        restored_at: backup_time(&recovery.restored_from),
    }
}

/// When a backup was made, in Unix seconds: from its name (`backup-<milliseconds>.db`), or from
/// the file itself when the name does not say.
fn backup_time(path: &Path) -> Option<i64> {
    let from_name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .and_then(|stem| stem.split_once('-'))
        .map(|(_, rest)| {
            rest.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
        })
        .and_then(|digits| digits.parse::<i64>().ok())
        .map(|millis| millis / 1000)
        .filter(|secs| *secs > 0);
    from_name.or_else(|| {
        let modified = path.metadata().ok()?.modified().ok()?;
        let since = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
        i64::try_from(since.as_secs()).ok()
    })
}

impl AppService {
    /// The person has read the "your project was repaired" notice.
    pub fn dismiss_recovery_notice(&self) {
        self.inner.lock().recovery = None;
    }

    /// Writes the support report to `dest` (a `.zip` the person chose). It holds counts,
    /// versions and the latest error reasons, and never photos, names, paths or faces.
    pub fn save_diagnostics(&self, dest: &Path) -> Result<(), AppError> {
        if !dest
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
        {
            return Err(AppError::export_not_writable());
        }
        let project = self.project()?;
        let engine = {
            let st = self.inner.lock();
            st.job
                .as_ref()
                .and_then(|j| j.engine.clone())
                .or_else(|| st.last_engine.clone())
        };
        let input = DiagnosticsInput {
            app_version: self.inner.deps.app.version.clone(),
            os: self.inner.deps.app.os.clone(),
            engine_target: engine
                .as_ref()
                .map_or_else(|| "not used yet".to_owned(), |e| e.target.clone()),
            engine_fallback_reason: engine.and_then(|e| e.fallback_reason),
            model_versions: project.store().active_model()?.into_iter().collect(),
        };
        let zip = build_diagnostics(&project, &input)?;
        write_atomically(dest, &zip)
    }
}

/// Writes next to the destination, then renames, so a half-written report never has the
/// chosen name.
fn write_atomically(dest: &Path, bytes: &[u8]) -> Result<(), AppError> {
    let tmp = dest.with_extension(format!("zip.{}.tmp", now_secs()));
    let written = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, dest));
    written.map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        eprintln!("lumen: could not save the support report: {e}");
        if e.kind() == std::io::ErrorKind::StorageFull {
            AppError::no_space()
        } else {
            AppError::files()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backup_says_when_it_was_made_in_its_name() {
        assert_eq!(
            backup_time(Path::new("backups/backup-1700000123456.db")),
            Some(1_700_000_123)
        );
        assert_eq!(
            backup_time(Path::new("backups/premigrate-1700000123456v2.db")),
            Some(1_700_000_123)
        );
    }

    #[test]
    fn a_backup_without_a_readable_name_or_file_has_no_date() {
        assert_eq!(backup_time(Path::new("backups/other.db")), None);
        assert_eq!(backup_time(Path::new("backups/backup-x.db")), None);
    }
}
