//! `lumen root add | list | remap`.

use std::path::Path;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use lumen_core::ids::RootId;

use super::open_project;

fn existing_dir(path: &Path) -> Result<std::path::PathBuf> {
    if !path.is_dir() {
        bail!("{} is not a folder", path.display());
    }
    // `absolute` (unlike `canonicalize`) does not produce `\\?\` paths on Windows.
    std::path::absolute(path).with_context(|| format!("cannot resolve {}", path.display()))
}

pub fn add(project: &Path, path: &Path, label: Option<&str>) -> Result<ExitCode> {
    let path = existing_dir(path)?;
    let label = label.map(str::to_owned).unwrap_or_else(|| {
        path.file_name()
            .map_or_else(|| "photos".to_owned(), |n| n.to_string_lossy().into_owned())
    });
    let project = open_project(project)?;
    let id = project.store().add_root(&path, &label)?;
    println!("Added root {id}: {label} -> {}", path.display());
    Ok(ExitCode::SUCCESS)
}

pub fn list(project: &Path) -> Result<ExitCode> {
    let project = open_project(project)?;
    let roots = project.store().roots()?;
    if roots.is_empty() {
        println!("No roots yet. Add one with `lumen root add`.");
    }
    for root in roots {
        let state = if root.path.is_dir() {
            ""
        } else {
            "  [NOT FOUND]"
        };
        println!(
            "{:>3}  {}  {}{state}",
            root.id,
            root.label,
            root.path.display()
        );
    }
    Ok(ExitCode::SUCCESS)
}

pub fn remap(project: &Path, id: i64, new_path: &Path) -> Result<ExitCode> {
    let new_path = existing_dir(new_path)?;
    let project = open_project(project)?;
    project
        .store()
        .remap_root(RootId(id), &new_path)
        .with_context(|| format!("cannot remap root {id}"))?;
    println!("Root {id} now points to {}", new_path.display());
    println!("Run `lumen scan` so photos that moved are found again.");
    Ok(ExitCode::SUCCESS)
}
