//! The recent-projects list: a small JSON file in the app config folder.
//!
//! Never fails the caller: a missing or damaged file is an empty list, and a failed
//! write only means the list is not updated.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::types::RecentProject;

/// Entries kept, most recent first.
pub const MAX_RECENT: usize = 10;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    dir: String,
    name: String,
    last_opened: i64,
}

/// The recent-projects file.
#[derive(Clone, Debug)]
pub struct RecentProjects {
    file: PathBuf,
}

fn same_dir(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        let t = s.trim_end_matches(['/', '\\']).replace('\\', "/");
        if cfg!(windows) { t.to_lowercase() } else { t }
    };
    norm(a) == norm(b)
}

impl RecentProjects {
    /// The list stored in `file` (created on the first write).
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Self { file: file.into() }
    }

    fn load(&self) -> Vec<Entry> {
        fs::read_to_string(&self.file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn save(&self, entries: &[Entry]) {
        let Ok(text) = serde_json::to_string_pretty(entries) else {
            return;
        };
        if let Some(parent) = self.file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        // Atomic replace: never leave a half-written list behind.
        let tmp = self.file.with_extension("json.tmp");
        if fs::write(&tmp, text).is_ok() && fs::rename(&tmp, &self.file).is_err() {
            let _ = fs::remove_file(&tmp);
        }
    }

    /// Records that `dir` was just opened: it moves to the front, the list is capped.
    pub fn touch(&self, dir: &Path, name: &str, now: i64) {
        let dir = dir.display().to_string();
        let mut entries = self.load();
        entries.retain(|e| !same_dir(&e.dir, &dir));
        entries.insert(
            0,
            Entry {
                dir,
                name: name.to_owned(),
                last_opened: now,
            },
        );
        entries.truncate(MAX_RECENT);
        self.save(&entries);
    }

    /// The list, most recent first. Folders that no longer exist are flagged.
    pub fn list(&self) -> Vec<RecentProject> {
        self.load()
            .into_iter()
            .take(MAX_RECENT)
            .map(|e| RecentProject {
                exists: Path::new(&e.dir).is_dir(),
                dir: e.dir,
                name: e.name,
                last_opened: e.last_opened,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, RecentProjects) {
        let dir = tempfile::tempdir().expect("tempdir");
        let recent = RecentProjects::new(dir.path().join("config").join("recent.json"));
        (dir, recent)
    }

    fn make_dir(root: &Path, name: &str) -> PathBuf {
        let p = root.join(name);
        fs::create_dir_all(&p).expect("mkdir");
        p
    }

    #[test]
    fn starts_empty_when_there_is_no_file() {
        let (_dir, recent) = store();
        assert!(recent.list().is_empty());
    }

    #[test]
    fn most_recent_first_and_reopening_moves_to_front_without_duplicates() {
        let (dir, recent) = store();
        let (a, b) = (make_dir(dir.path(), "a"), make_dir(dir.path(), "b"));
        recent.touch(&a, "A", 1);
        recent.touch(&b, "B", 2);
        recent.touch(&a, "A", 3);
        let names: Vec<_> = recent.list().into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["A", "B"]);
        assert_eq!(recent.list()[0].last_opened, 3);
    }

    #[test]
    fn keeps_at_most_ten() {
        let (dir, recent) = store();
        for i in 0..14 {
            recent.touch(&make_dir(dir.path(), &format!("p{i}")), &format!("P{i}"), i);
        }
        let list = recent.list();
        assert_eq!(list.len(), MAX_RECENT);
        assert_eq!(list[0].name, "P13");
        assert_eq!(list[9].name, "P4");
    }

    #[test]
    fn folders_that_disappeared_are_flagged_not_dropped() {
        let (dir, recent) = store();
        let gone = make_dir(dir.path(), "gone");
        let here = make_dir(dir.path(), "here");
        recent.touch(&gone, "Gone", 1);
        recent.touch(&here, "Here", 2);
        fs::remove_dir_all(&gone).expect("remove");
        let list = recent.list();
        assert_eq!(list.len(), 2);
        assert!(list[0].exists && list[0].name == "Here");
        assert!(!list[1].exists && list[1].name == "Gone");
    }

    #[test]
    fn a_damaged_file_is_an_empty_list_and_is_replaced_on_the_next_touch() {
        let (dir, recent) = store();
        fs::create_dir_all(recent.file.parent().expect("parent")).expect("mkdir");
        fs::write(&recent.file, "{ not json").expect("write");
        assert!(recent.list().is_empty());
        recent.touch(&make_dir(dir.path(), "a"), "A", 1);
        assert_eq!(recent.list().len(), 1);
    }

    #[test]
    fn the_same_folder_spelled_with_a_trailing_slash_is_one_entry() {
        let (dir, recent) = store();
        let a = make_dir(dir.path(), "a");
        recent.touch(&a, "A", 1);
        recent.touch(&PathBuf::from(format!("{}/", a.display())), "A", 2);
        assert_eq!(recent.list().len(), 1);
    }
}
