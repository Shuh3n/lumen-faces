//! The optional "new version available" check.
//!
//! Lumen works offline. This is the one connection it can make, and only after the person said
//! yes: it reads the latest release from GitHub (a version number and the release notes) and sends
//! nothing about photos, faces or projects. Every failure is silent: the check just finds nothing.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;

use super::AppService;
use super::error::AppError;

/// Where the latest release is read from.
pub const LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/Shuh3n/lumen-faces/releases/latest";

/// The only page the app ever opens in the browser. The window cannot choose another.
pub const DOWNLOAD_PAGE_URL: &str = "https://lumen.orixdevs.com/descargar/";

/// Release notes longer than this are cut: they are shown as a short note, not a document.
pub const MAX_NOTES_CHARS: usize = 6000;

/// What the person answered about the update check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum UpdateConsent {
    /// Never answered: the app asks once.
    Unanswered,
    /// Look for new versions when the app starts.
    Enabled,
    /// Never look.
    Disabled,
}

/// A newer version than the one running.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateNotice {
    /// Version number without the leading `v`, e.g. `0.2.0`.
    pub version: String,
    /// The release notes as plain text (never HTML).
    pub notes: String,
}

/// Reads the latest release of the project: the raw JSON GitHub answers with.
pub trait ReleaseSource: Send + Sync {
    /// `None` on any failure (offline, timeout, rate limit, bad answer).
    fn latest_release(&self) -> Option<String>;
}

/// Opens a web page in the person's default browser.
pub trait UrlOpener: Send + Sync {
    fn open(&self, url: &str) -> Result<(), AppError>;
}

/// Never finds a release (tests that do not care).
pub struct NoReleases;

impl ReleaseSource for NoReleases {
    fn latest_release(&self) -> Option<String> {
        None
    }
}

/// Opens nothing (tests that do not care).
pub struct NoBrowser;

impl UrlOpener for NoBrowser {
    fn open(&self, _url: &str) -> Result<(), AppError> {
        Ok(())
    }
}

/// What the service needs for the update check.
pub struct UpdateDeps {
    pub source: Arc<dyn ReleaseSource>,
    pub browser: Arc<dyn UrlOpener>,
    /// The JSON file with the person's answer (app level, not per project).
    pub consent_file: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct ConsentRecord {
    enabled: bool,
}

/// The saved answer: a tiny JSON file in the app config folder.
#[derive(Clone, Debug)]
pub struct ConsentFile {
    file: PathBuf,
}

impl ConsentFile {
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Self { file: file.into() }
    }

    /// The saved answer. A missing or damaged file is "not answered yet".
    pub fn get(&self) -> UpdateConsent {
        let record = fs::read_to_string(&self.file)
            .ok()
            .and_then(|text| serde_json::from_str::<ConsentRecord>(&text).ok());
        match record {
            None => UpdateConsent::Unanswered,
            Some(ConsentRecord { enabled: true }) => UpdateConsent::Enabled,
            Some(ConsentRecord { enabled: false }) => UpdateConsent::Disabled,
        }
    }

    /// Saves the answer.
    pub fn set(&self, enabled: bool) -> Result<(), AppError> {
        let text =
            serde_json::to_string(&ConsentRecord { enabled }).map_err(|_| AppError::files())?;
        if let Some(parent) = self.file.parent() {
            fs::create_dir_all(parent).map_err(|_| AppError::files())?;
        }
        // Atomic replace: never leave a half-written answer behind.
        let tmp = self.file.with_extension("json.tmp");
        let saved = fs::write(&tmp, text).and_then(|()| fs::rename(&tmp, &self.file));
        saved.map_err(|e| {
            let _ = fs::remove_file(&tmp);
            eprintln!("lumen: could not save the update-check answer: {e}");
            AppError::files()
        })
    }
}

/// The notice for a GitHub "latest release" answer, when it is newer than `running`.
///
/// `None` for anything else: drafts, prereleases, the same or an older version, a tag that is not
/// a version, or an answer that is not what was expected.
pub fn notice_from_release(json: &str, running: &str) -> Option<UpdateNotice> {
    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
        #[serde(default)]
        body: Option<String>,
        #[serde(default)]
        draft: bool,
        #[serde(default)]
        prerelease: bool,
    }

    let release: Release = serde_json::from_str(json).ok()?;
    if release.draft || release.prerelease {
        return None;
    }
    let tag = release.tag_name.trim();
    let latest = semver::Version::parse(tag.strip_prefix(['v', 'V']).unwrap_or(tag)).ok()?;
    let running = semver::Version::parse(running).ok()?;
    if !latest.pre.is_empty() || latest <= running {
        return None;
    }
    Some(UpdateNotice {
        version: latest.to_string(),
        notes: release
            .body
            .unwrap_or_default()
            .chars()
            .take(MAX_NOTES_CHARS)
            .collect(),
    })
}

impl AppService {
    /// The saved answer about the update check.
    pub fn update_consent(&self) -> UpdateConsent {
        ConsentFile::new(self.inner.deps.updates.consent_file.clone()).get()
    }

    /// Saves the person's answer: `true` looks for new versions at startup, `false` never does.
    pub fn set_update_consent(&self, enabled: bool) -> Result<(), AppError> {
        ConsentFile::new(self.inner.deps.updates.consent_file.clone()).set(enabled)
    }

    /// Looks for a newer version. Does nothing (and never connects) unless the person said yes.
    pub fn check_for_update(&self) -> Option<UpdateNotice> {
        if self.update_consent() != UpdateConsent::Enabled {
            return None;
        }
        let json = self.inner.deps.updates.source.latest_release()?;
        notice_from_release(&json, &self.inner.deps.app.version)
    }

    /// Opens the download page in the browser. The address is fixed here, never taken from the window.
    pub fn open_download_page(&self) -> Result<(), AppError> {
        self.inner.deps.updates.browser.open(DOWNLOAD_PAGE_URL)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, body: &str) -> String {
        serde_json::json!({"tag_name": tag, "body": body, "draft": false, "prerelease": false})
            .to_string()
    }

    #[test]
    fn a_newer_release_gives_a_notice_with_its_notes() {
        let notice =
            notice_from_release(&release("v0.2.0", "Faster scans."), "0.1.0").expect("notice");
        assert_eq!(notice.version, "0.2.0");
        assert_eq!(notice.notes, "Faster scans.");
    }

    #[test]
    fn the_same_or_an_older_release_gives_nothing() {
        assert_eq!(notice_from_release(&release("v0.1.0", ""), "0.1.0"), None);
        assert_eq!(notice_from_release(&release("v0.0.9", ""), "0.1.0"), None);
    }

    #[test]
    fn versions_compare_as_numbers_not_as_text() {
        assert!(notice_from_release(&release("v0.10.0", ""), "0.9.0").is_some());
        assert!(notice_from_release(&release("v1.0.0", ""), "0.99.99").is_some());
        assert_eq!(notice_from_release(&release("v0.9.0", ""), "0.10.0"), None);
    }

    #[test]
    fn the_leading_v_is_optional() {
        assert!(notice_from_release(&release("0.2.0", ""), "0.1.0").is_some());
        assert!(notice_from_release(&release("V0.2.0", ""), "0.1.0").is_some());
    }

    #[test]
    fn drafts_and_prereleases_are_ignored() {
        let draft =
            serde_json::json!({"tag_name": "v9.0.0", "body": "", "draft": true}).to_string();
        let pre =
            serde_json::json!({"tag_name": "v9.0.0", "body": "", "prerelease": true}).to_string();
        assert_eq!(notice_from_release(&draft, "0.1.0"), None);
        assert_eq!(notice_from_release(&pre, "0.1.0"), None);
    }

    #[test]
    fn a_tag_with_a_prerelease_suffix_is_ignored() {
        assert_eq!(
            notice_from_release(&release("v0.2.0-rc.1", ""), "0.1.0"),
            None
        );
    }

    #[test]
    fn anything_unexpected_gives_nothing() {
        assert_eq!(notice_from_release("not json", "0.1.0"), None);
        assert_eq!(notice_from_release("{}", "0.1.0"), None);
        assert_eq!(notice_from_release(&release("nightly", ""), "0.1.0"), None);
        assert_eq!(
            notice_from_release(&release("v0.2.0", ""), "not a version"),
            None
        );
        assert_eq!(
            notice_from_release(r#"{"message":"API rate limit exceeded"}"#, "0.1.0"),
            None
        );
    }

    #[test]
    fn missing_notes_are_an_empty_text() {
        let json = serde_json::json!({"tag_name": "v0.2.0", "body": null}).to_string();
        assert_eq!(
            notice_from_release(&json, "0.1.0").expect("notice").notes,
            ""
        );
    }

    #[test]
    fn long_notes_are_cut_on_a_character_boundary() {
        let notes = "ñ".repeat(MAX_NOTES_CHARS + 50);
        let notice = notice_from_release(&release("v0.2.0", &notes), "0.1.0").expect("notice");
        assert_eq!(notice.notes.chars().count(), MAX_NOTES_CHARS);
    }

    fn consent() -> (tempfile::TempDir, ConsentFile) {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = ConsentFile::new(dir.path().join("config").join("update-check.json"));
        (dir, file)
    }

    #[test]
    fn nothing_saved_means_not_answered() {
        let (_dir, file) = consent();
        assert_eq!(file.get(), UpdateConsent::Unanswered);
    }

    #[test]
    fn the_answer_is_saved_and_can_change() {
        let (_dir, file) = consent();
        file.set(true).expect("save");
        assert_eq!(file.get(), UpdateConsent::Enabled);
        file.set(false).expect("save");
        assert_eq!(file.get(), UpdateConsent::Disabled);
    }

    #[test]
    fn the_answer_survives_a_restart() {
        let (dir, file) = consent();
        file.set(false).expect("save");
        let again = ConsentFile::new(dir.path().join("config").join("update-check.json"));
        assert_eq!(again.get(), UpdateConsent::Disabled);
    }

    #[test]
    fn a_damaged_file_means_not_answered() {
        let (_dir, file) = consent();
        file.set(true).expect("save");
        fs::write(&file.file, "{ nope").expect("damage");
        assert_eq!(file.get(), UpdateConsent::Unanswered);
    }
}
