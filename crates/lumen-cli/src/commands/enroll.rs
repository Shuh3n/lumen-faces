//! `lumen enroll`: bulk import of `<id>_<Name_Surname>/*.jpg` folders (PLAN section 10).

use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use lumen_core::enrollment::{FolderImage, ImageFeedback, ImageOutcome, enroll_folder_person};
use lumen_core::ports::FaceEngine;
use lumen_engine::FastPhotoDecoder;
use lumen_ingest::enrollment_folder::{list_images, list_person_folders};
use lumen_ingest::scan::hash_file;

use super::open_project;
use crate::cli::EnrollArgs;
use crate::engine::{CliEngine, build_engine};

fn outcome_text(o: ImageOutcome) -> String {
    match o {
        ImageOutcome::Analyzed(ImageFeedback::Accepted) => "Accepted".to_owned(),
        ImageOutcome::Analyzed(ImageFeedback::NoFace) => "NoFace".to_owned(),
        ImageOutcome::Analyzed(ImageFeedback::MultipleFaces { count }) => {
            format!("MultipleFaces ({count})")
        }
        ImageOutcome::Analyzed(ImageFeedback::TooSmall) => "TooSmall".to_owned(),
        ImageOutcome::AlreadyEnrolled => "already enrolled".to_owned(),
    }
}

pub fn run(args: &EnrollArgs) -> Result<ExitCode> {
    let layout = list_person_folders(&args.enrollment_dir)?;
    for name in &layout.skipped {
        eprintln!("warning: skipping folder {name:?}: expected <id>_<Name_Surname>");
    }
    if layout.people.is_empty() {
        bail!(
            "no person folders like 001_Ana_Perez found in {}",
            args.enrollment_dir.display()
        );
    }
    let project = open_project(&args.project)?;
    let store = project.store();

    let mut engine: CliEngine = build_engine(&args.engine)?;
    let active = store.active_model()?;
    match active.as_deref() {
        Some(model) if model != engine.model_id() => bail!(
            "this project uses model {model}, but enrollment would use {};              samples of different models cannot be compared",
            engine.model_id()
        ),
        Some(_) => {}
        None => store.set_active_model(engine.model_id())?,
    }

    let decoder = FastPhotoDecoder::new(|_| None);
    let (mut created, mut updated, mut without_samples) = (0usize, 0usize, 0usize);
    for (person, dir) in &layout.people {
        let mut images = Vec::new();
        let mut lines = Vec::new();
        for path in list_images(dir)? {
            let file = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let prepared = hash_file(&path).map_err(|e| e.to_string()).and_then(|key| {
                decoder
                    .decode_path(&path)
                    .map(|image| (key, image))
                    .map_err(|e| e.to_string())
            });
            match prepared {
                Ok((content_key, image)) => images.push(FolderImage {
                    source: format!("{}/{file}", person.id),
                    content_key,
                    image,
                }),
                Err(e) => lines.push(format!("  {file}: unreadable ({e})")),
            }
        }
        let report =
            enroll_folder_person(store, &mut engine, &person.id, &person.name, None, &images)
                .with_context(|| format!("enrolling {}", person.name))?;
        for (image, outcome) in images.iter().zip(&report.outcomes) {
            let file = image.source.rsplit('/').next().unwrap_or(&image.source);
            lines.push(format!("  {file}: {}", outcome_text(*outcome)));
        }
        lines.sort();
        match (report.person, report.created) {
            (Some(id), true) => {
                created += 1;
                println!(
                    "{} (person {id}): {} of {} photos accepted",
                    person.name,
                    report.accepted(),
                    images.len()
                );
            }
            (Some(id), false) if report.accepted() == 0 => println!(
                "{} (person {id}): up to date, {} photos already enrolled",
                person.name,
                report.already_enrolled()
            ),
            (Some(id), false) => {
                updated += 1;
                println!(
                    "{} (person {id}): {} new photos added, {} already enrolled",
                    person.name,
                    report.accepted(),
                    report.already_enrolled()
                );
            }
            (None, _) => {
                without_samples += 1;
                println!("{}: NOT enrolled, no usable photo", person.name);
            }
        }
        for line in lines {
            println!("{line}");
        }
    }
    println!(
        "Enrolled {created} new people, added photos to {updated} existing,          {without_samples} without usable photos."
    );
    Ok(ExitCode::SUCCESS)
}
