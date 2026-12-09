//! Where the recognition models are found.

use std::path::{Path, PathBuf};

/// Picks the models folder.
///
/// Order: the `LUMEN_MODELS_DIR` override, then `models/` inside the app's resource
/// folder, then (development builds only) the repository's `models/`. `None` when
/// none of them is a folder.
pub fn resolve_models_dir(
    env_override: Option<PathBuf>,
    resource_dir: Option<&Path>,
    dev_repo_dir: Option<PathBuf>,
) -> Option<PathBuf> {
    if let Some(dir) = env_override {
        // An explicit override is honoured as given: a typo must not silently pick
        // another folder.
        return dir.is_dir().then_some(dir);
    }
    resource_dir
        .map(|r| r.join("models"))
        .filter(|d| d.is_dir())
        .or_else(|| dev_repo_dir.filter(|d| d.is_dir()))
}

/// The repository's `models/` folder, resolved at build time. Only meant for
/// development builds.
pub fn dev_repo_models_dir() -> Option<PathBuf> {
    cfg!(debug_assertions).then(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../models"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn the_environment_override_wins_when_it_is_a_folder() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let env = tmp.path().join("env");
        let res = tmp.path().join("res");
        fs::create_dir_all(&env).expect("mkdir");
        fs::create_dir_all(res.join("models")).expect("mkdir");
        assert_eq!(
            resolve_models_dir(Some(env.clone()), Some(&res), None),
            Some(env)
        );
    }

    #[test]
    fn a_wrong_override_is_not_replaced_by_another_folder() {
        let tmp = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(tmp.path().join("res/models")).expect("mkdir");
        assert_eq!(
            resolve_models_dir(
                Some(tmp.path().join("typo")),
                Some(&tmp.path().join("res")),
                None
            ),
            None
        );
    }

    #[test]
    fn the_resource_folder_comes_before_the_repo_folder() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let res = tmp.path().join("res");
        let repo = tmp.path().join("repo");
        fs::create_dir_all(res.join("models")).expect("mkdir");
        fs::create_dir_all(&repo).expect("mkdir");
        assert_eq!(
            resolve_models_dir(None, Some(&res), Some(repo.clone())),
            Some(res.join("models"))
        );
        assert_eq!(
            resolve_models_dir(None, Some(&tmp.path().join("nope")), Some(repo.clone())),
            Some(repo)
        );
    }

    #[test]
    fn nothing_found_is_none() {
        assert_eq!(resolve_models_dir(None, None, None), None);
        let tmp = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            resolve_models_dir(None, Some(tmp.path()), Some(tmp.path().join("x"))),
            None
        );
    }
}
