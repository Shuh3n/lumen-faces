//! `lumen people`.

use std::path::Path;
use std::process::ExitCode;

use anyhow::Result;

use super::open_project;

pub fn run(dir: &Path) -> Result<ExitCode> {
    let project = open_project(dir)?;
    let people = project.store().person_photo_counts()?;
    if people.is_empty() {
        println!("Nobody is enrolled yet. Use `lumen enroll`.");
    } else {
        println!("{:>4}  {:<30} {:>6} {:>7}", "id", "name", "auto", "manual");
    }
    for p in people {
        println!(
            "{:>4}  {:<30} {:>6} {:>7}",
            p.person.id, p.person.name, p.auto_photos, p.manual_photos
        );
    }
    Ok(ExitCode::SUCCESS)
}
