//! Unnamed people: groups of unknown faces, giving them a name, and exporting them. Faces are
//! written straight into the project with chosen embeddings, so groups are exact.

use lumen_core::content_key::ContentKey;
use lumen_core::face::AnalyzedFace;
use lumen_core::matching::MatchPolicy;
use lumen_core::ports::ProjectStore;
use lumen_core::review::ReviewStore;
use lumen_core::testing::face;

use super::*;
use crate::service::types::{ExportOptionsDto, UnnamedPeopleDto};

// ------------------------------------------------------------------ helpers

/// A face of identity `who` (a direction in 8-d space), slightly different each time.
fn of(who: usize, i: usize) -> AnalyzedFace {
    let mut v = vec![0.0f32; 8];
    v[who] = 1.0;
    v[(who + 1) % 8] = 0.05 * (i % 4) as f32;
    face(&v, 90.0)
}

fn key(n: u32) -> ContentKey {
    let mut bytes = [0u8; 32];
    bytes[..4].copy_from_slice(&n.to_le_bytes());
    bytes[31] = 0x55;
    ContentKey::from_bytes(bytes)
}

impl Harness {
    /// A project whose photos hold the given faces (one list per photo, who-ids), already
    /// sorted: nobody is enrolled, so every face is unknown. The photos are real files, so
    /// they can be exported.
    fn with_faces(&self, photos: &[Vec<usize>]) -> Vec<lumen_core::ids::PhotoId> {
        self.service
            .create_project(&self.project_dir("camp"))
            .expect("create");
        fs::create_dir_all(self.library()).expect("library");
        for i in 0..photos.len() {
            fs::write(
                self.library().join(format!("img_{i:03}.jpg")),
                jpeg(i as u64),
            )
            .expect("photo");
        }
        let root = self.service.add_root(&self.library()).expect("root");
        let ids = self.store_do(|s| {
            s.set_active_model("m1").expect("model");
            let ids: Vec<_> = (0..photos.len())
                .map(|i| {
                    let rel = format!("img_{i:03}.jpg");
                    s.upsert_scanned_photo(lumen_core::ids::RootId(root.id), &rel, key(i as u32))
                        .expect("upsert");
                    s.photo_by_rel_path(lumen_core::ids::RootId(root.id), &rel)
                        .expect("lookup")
                        .expect("photo")
                        .id
                })
                .collect();
            s.claim_next(None, photos.len()).expect("claim");
            for (i, who) in photos.iter().enumerate() {
                let faces = who.iter().map(|w| of(*w, i)).collect();
                s.complete(ids[i], faces, "m1").expect("complete");
            }
            ids
        });
        self.service.run_match().expect("match");
        ids
    }

    fn unnamed(&self) -> UnnamedPeopleDto {
        self.service.unnamed_people().expect("unnamed")
    }
}

/// Identity 0 in 5 photos, identity 1 in 3 photos, identity 2 once in a sixth photo, and a face
/// of identity 3 and one of 4 in a seventh.
fn crowd() -> Vec<Vec<usize>> {
    vec![
        vec![0],
        vec![0, 1],
        vec![0, 1],
        vec![0, 1],
        vec![0],
        vec![2],
        vec![3, 4],
    ]
}

// ------------------------------------------------------------------- groups

#[test]
fn unknown_faces_become_lettered_people_biggest_first() {
    let h = plain();
    h.with_faces(&crowd());
    let found = h.unnamed();
    assert_eq!(found.people.len(), 2);
    assert_eq!(found.people[0].letter, "A");
    assert_eq!(found.people[0].photo_count, 5);
    assert_eq!(found.people[1].letter, "B");
    assert_eq!(found.people[1].photo_count, 3);
    // The loose faces sit in two photos.
    assert_eq!(found.unidentified_photos, 2);
    // Their picture is one of their own faces.
    assert!(
        found
            .people
            .iter()
            .all(|p| p.representative_face_id == p.key)
    );
}

#[test]
fn the_letters_never_change_for_the_same_data() {
    let h = plain();
    h.with_faces(&crowd());
    assert_eq!(h.unnamed(), h.unnamed());
}

#[test]
fn grouping_uses_the_projects_auto_assign_threshold() {
    let h = plain();
    h.with_faces(&crowd());
    // Nothing can ever be this similar, so nothing is grouped.
    h.store_do(|s| s.set_thresholds(&MatchPolicy::new(1.5, 0.3, 0.06).expect("policy")))
        .expect("thresholds");
    let found = h.unnamed();
    assert!(found.people.is_empty());
    assert_eq!(found.unidentified_photos, 7);
}

#[test]
fn a_project_without_faces_has_nobody_unnamed() {
    let h = plain();
    h.service
        .create_project(&h.project_dir("empty"))
        .expect("create");
    let found = h.unnamed();
    assert!(found.people.is_empty());
    assert_eq!(found.unidentified_photos, 0);
}

// ------------------------------------------------------------------- naming

#[test]
fn giving_a_name_enrolls_the_group_and_sorts_the_rest_again() {
    let h = plain();
    let mut photos = crowd();
    photos.push(vec![0]); // another photo of identity 0 that joined no group yet
    h.with_faces(&photos);
    let first = h.unnamed();
    let a = first.people[0].clone();

    let named = h
        .service
        .name_unnamed_person(a.key, "  Ana Perez  ")
        .expect("name");

    let people = h.service.people_list().expect("people");
    assert_eq!(people.len(), 1);
    assert_eq!(people[0].id, named.person_id);
    assert_eq!(people[0].name, "Ana Perez");
    assert_eq!(people[0].photo_count, 6, "the group and the extra photo");
    // B keeps its letter; the faces of the new person are no longer unknown.
    let after = h.unnamed();
    assert_eq!(after.people.len(), 1);
    assert_eq!(after.people[0].letter, "B");
    assert_eq!(after.people[0].photo_count, 3);
    assert!(after.unidentified_photos <= first.unidentified_photos);
}

#[test]
fn a_new_group_after_naming_gets_a_fresh_letter_and_the_old_ones_stay() {
    let h = plain();
    h.with_faces(&crowd());
    let first = h.unnamed();
    assert_eq!(first.people.len(), 2);
    h.service
        .name_unnamed_person(first.people[0].key, "Ana")
        .expect("name");
    // More photos of a new identity (5): it must not take the freed "A".
    h.store_do(|s| {
        let root = s.roots().expect("roots")[0].id;
        for i in 0..4 {
            let rel = format!("late_{i}.jpg");
            s.upsert_scanned_photo(root, &rel, key(100 + i))
                .expect("upsert");
            let id = s
                .photo_by_rel_path(root, &rel)
                .expect("lookup")
                .expect("photo")
                .id;
            s.claim_next(None, 1).expect("claim");
            s.complete(id, vec![of(5, i as usize), of(1, i as usize)], "m1")
                .expect("complete");
        }
    });
    h.service.run_match().expect("match");
    let after = h.unnamed();
    let letters: Vec<(&str, usize)> = after
        .people
        .iter()
        .map(|p| (p.letter.as_str(), p.photo_count))
        .collect();
    assert!(
        letters.iter().any(|(l, n)| *l == "B" && *n == 7),
        "B keeps its letter and grows: {letters:?}"
    );
    assert!(
        letters.iter().any(|(l, n)| *l == "C" && *n == 4),
        "the newcomer gets the next letter: {letters:?}"
    );
    assert!(letters.iter().all(|(l, _)| *l != "A"), "A is not reused");
}

#[test]
fn naming_blank_or_a_group_that_is_gone_is_refused() {
    let h = plain();
    h.with_faces(&crowd());
    let a = h.unnamed().people[0].key;
    assert_eq!(
        h.service.name_unnamed_person(a, "   ").unwrap_err().code,
        "name_required"
    );
    assert_eq!(
        h.service.name_unnamed_person(-5, "Ana").unwrap_err().code,
        "unnamed_not_found"
    );
    assert_eq!(h.service.people_list().expect("people").len(), 0);
}

#[test]
fn a_name_that_already_exists_gets_the_new_faces_instead_of_a_twin() {
    let h = plain();
    h.with_faces(&crowd());
    let found = h.unnamed();
    let first = h
        .service
        .name_unnamed_person(found.people[0].key, "Ana")
        .expect("first");
    let second = h
        .service
        .name_unnamed_person(h.unnamed().people[0].key, " ana ")
        .expect("second");
    assert_eq!(first.person_id, second.person_id);
    assert_eq!(h.service.people_list().expect("people").len(), 1);
}

// ------------------------------------------------------------------- export

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("read out")
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn spanish() -> ExportOptionsDto {
    ExportOptionsDto {
        folders: true,
        language: "es".to_owned(),
        ..ExportOptionsDto::default()
    }
}

/// The same choices with the folder of the unidentified switched on.
fn spanish_with_unidentified() -> ExportOptionsDto {
    ExportOptionsDto {
        include_unidentified: true,
        ..spanish()
    }
}

#[test]
fn the_unidentified_folder_is_off_unless_asked_for() {
    assert!(!ExportOptionsDto::default().include_unidentified);
    let h = plain();
    h.with_faces(&crowd());
    let out = h.out();
    let finished = h.export_and_wait(
        &out,
        ExportOptionsDto {
            collages: true,
            zips: true,
            ..spanish()
        },
    );
    assert_eq!(finished.counts.failed, 0, "{:?}", finished.failures);
    assert_eq!(
        names_in(&out),
        vec!["Collages", "Persona A", "Persona B", "Zips"]
    );
    // Photos that also hold an unnamed person still go to that person's folder.
    assert_eq!(names_in(&out.join("Persona A")).len(), 5);
    assert_eq!(names_in(&out.join("Persona B")).len(), 3);
    assert!(!out.join("Zips").join("Sin identificar.zip").exists());
    assert!(!out.join("Collages").join("Sin identificar_01.jpg").exists());
    assert_eq!(
        names_in(&out.join("Zips")),
        vec!["Persona A.zip", "Persona B.zip"]
    );
}

#[test]
fn the_preview_leaves_the_unidentified_out_unless_asked_for() {
    let h = plain();
    h.with_faces(&crowd());
    let off = h.service.export_preview(&spanish()).expect("preview");
    let names: Vec<&str> = off.people.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, vec!["Persona A", "Persona B"]);
    assert_eq!(off.photo_count, 8);
    let on = h
        .service
        .export_preview(&spanish_with_unidentified())
        .expect("preview");
    assert_eq!(on.people.len(), 3);
    assert_eq!(on.photo_count, 10);
}

#[test]
fn the_export_gets_a_folder_per_unnamed_person_and_one_for_the_unidentified() {
    let h = plain();
    h.with_faces(&crowd());
    let out = h.out();
    let finished = h.export_and_wait(&out, spanish_with_unidentified());
    assert_eq!(finished.counts.failed, 0);
    assert_eq!(
        names_in(&out),
        vec!["Persona A", "Persona B", "Sin identificar"]
    );
    // A group photo lands in every folder that applies.
    assert_eq!(names_in(&out.join("Persona A")).len(), 5);
    assert_eq!(names_in(&out.join("Persona B")).len(), 3);
    assert_eq!(names_in(&out.join("Sin identificar")).len(), 2);
    assert!(out.join("Persona A").join("img_001.jpg").is_file());
    assert!(out.join("Persona B").join("img_001.jpg").is_file());
}

#[test]
fn the_folders_follow_the_language_of_the_screen() {
    let h = plain();
    h.with_faces(&crowd());
    let out = h.out();
    h.export_and_wait(
        &out,
        ExportOptionsDto {
            language: "en".to_owned(),
            ..spanish_with_unidentified()
        },
    );
    assert_eq!(names_in(&out), vec!["Person A", "Person B", "Unidentified"]);
}

#[test]
fn named_people_keep_their_own_folder_next_to_the_unnamed_ones() {
    let h = plain();
    h.with_faces(&crowd());
    h.service
        .name_unnamed_person(h.unnamed().people[0].key, "Ana")
        .expect("name");
    let out = h.out();
    h.export_and_wait(&out, spanish_with_unidentified());
    assert_eq!(names_in(&out), vec!["Ana", "Persona B", "Sin identificar"]);
    assert_eq!(names_in(&out.join("Ana")).len(), 5);
}

#[test]
fn the_preview_lists_unnamed_people_and_the_unidentified() {
    let h = plain();
    h.with_faces(&crowd());
    let preview = h
        .service
        .export_preview(&spanish_with_unidentified())
        .expect("preview");
    let names: Vec<(&str, usize)> = preview
        .people
        .iter()
        .map(|p| (p.name.as_str(), p.photo_count))
        .collect();
    assert_eq!(
        names,
        vec![("Persona A", 5), ("Persona B", 3), ("Sin identificar", 2)]
    );
}

#[test]
fn an_export_can_be_limited_to_one_unnamed_person() {
    let h = plain();
    h.with_faces(&crowd());
    let b = h
        .service
        .export_preview(&spanish())
        .expect("preview")
        .people
        .into_iter()
        .find(|p| p.name == "Persona B")
        .expect("B")
        .person_id;
    let out = h.out();
    h.export_and_wait(
        &out,
        ExportOptionsDto {
            person_id: Some(b),
            ..spanish()
        },
    );
    assert_eq!(names_in(&out), vec!["Persona B"]);
}

#[test]
fn collages_and_zips_include_unnamed_people_too() {
    let h = plain();
    h.with_faces(&crowd());
    let out = h.out();
    let finished = h.export_and_wait(
        &out,
        ExportOptionsDto {
            collages: true,
            zips: true,
            ..spanish_with_unidentified()
        },
    );
    assert_eq!(finished.counts.failed, 0, "{:?}", finished.failures);
    assert!(out.join("Zips").join("Persona A.zip").is_file());
    assert!(out.join("Zips").join("Sin identificar.zip").is_file());
    assert!(out.join("Collages").join("Persona B_01.jpg").is_file());
}

#[test]
fn the_export_folder_keeps_the_letter_after_someone_else_is_named() {
    let h = plain();
    h.with_faces(&crowd());
    let first = h.unnamed();
    h.service
        .name_unnamed_person(first.people[0].key, "Ana")
        .expect("name");
    let out = h.out();
    h.export_and_wait(&out, spanish());
    let names = names_in(&out);
    assert!(names.iter().any(|n| n == "Persona B"), "{names:?}");
    assert!(!names.iter().any(|n| n == "Persona A"), "{names:?}");
}
