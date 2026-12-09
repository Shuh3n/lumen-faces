//! `lumen enroll`: bulk import of `<id>_<Name_Surname>/*.jpg` folders (PLAN section 10).

use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use lumen_core::enrollment::{EnrollmentImage, ImageFeedback, enroll_person};
use lumen_core::ports::FaceEngine;
use lumen_engine::FastPhotoDecoder;
use lumen_ingest::enrollment_folder::{list_images, list_person_folders};

use super::open_project;
use crate::cli::EnrollArgs;
use crate::engine::{CliEngine, build_engine};

fn feedback_text(f: ImageFeedback) -> String {
    match f {
        ImageFeedback::Accepted => "Accepted".to_owned(),
        ImageFeedback::NoFace => "NoFace".to_owned(),
        ImageFeedback::MultipleFaces { count } => format!("MultipleFaces ({count})"),
        ImageFeedback::TooSmall => "TooSmall".to_owned(),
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
    let existing: Vec<String> = store
        .people()?
        .into_iter()
        .map(|p| p.name.to_lowercase())
        .collect();

    let todo: Vec<_> = layout
        .people
        .iter()
        .filter(|(person, _)| {
            let known = existing.contains(&person.name.to_lowercase());
            if known && !args.force {
                println!(
                    "{}: already enrolled, skipping (use --force to enroll again)",
                    person.name
                );
            }
            args.force || !known
        })
        .collect();
    if todo.is_empty() {
        println!("Nothing to enroll.");
        return Ok(ExitCode::SUCCESS);
    }

    let mut engine: CliEngine = build_engine(&args.engine)?;
    let active = store.active_model()?;
    match active.as_deref() {
        Some(model) if model != engine.model_id() => bail!(
            "this project uses model {model}, but enrollment would use {}; \
             samples of different models cannot be compared",
            engine.model_id()
        ),
        Some(_) => {}
        None => store.set_active_model(engine.model_id())?,
    }

    let decoder = FastPhotoDecoder::new(|_| None);
    let mut enrolled = 0usize;
    let mut without_samples = 0usize;
    for (person, dir) in todo {
        let mut images = Vec::new();
        let mut feedback_lines = Vec::new();
        for path in list_images(dir)? {
            let file = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            match decoder.decode_path(&path) {
                Ok(image) => images.push(EnrollmentImage {
                    source: format!("{}/{file}", person.id),
                    image,
                }),
                Err(e) => feedback_lines.push(format!("  {file}: unreadable ({e})")),
            }
        }
        let report = enroll_person(store, &mut engine, &person.name, None, &images)
            .with_context(|| format!("enrolling {}", person.name))?;
        for (image, fb) in images.iter().zip(&report.feedback) {
            let file = image.source.rsplit('/').next().unwrap_or(&image.source);
            feedback_lines.push(format!("  {file}: {}", feedback_text(*fb)));
        }
        feedback_lines.sort();
        match report.person {
            Some(id) => {
                enrolled += 1;
                println!(
                    "{} (person {id}): {} of {} photos accepted",
                    person.name,
                    report.accepted(),
                    images.len()
                );
            }
            None => {
                without_samples += 1;
                println!("{}: NOT enrolled, no usable photo", person.name);
            }
        }
        for line in feedback_lines {
            println!("{line}");
        }
    }
    println!("Enrolled {enrolled} people, {without_samples} without usable photos.");
    Ok(ExitCode::SUCCESS)
}
