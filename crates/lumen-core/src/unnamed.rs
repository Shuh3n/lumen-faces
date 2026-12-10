//! Unnamed people: groups of similar faces nobody enrolled.
//!
//! Real event photos hold many people who were never enrolled. Faces whose
//! match outcome is `Unknown` (good quality, no manual decision) are grouped by
//! similarity; a group that spans enough distinct photos becomes an "unnamed
//! person", labelled by letter ("Person A", "Person B", ...). Everything else
//! stays "unidentified".
//!
//! Grouping is a greedy incremental scheme, not single linkage: faces are
//! processed in face-id order, each is compared with a bounded set of
//! representatives per group (max cosine), joins the best group above the
//! threshold that has no face of the same photo yet, or opens a new group. It is
//! deterministic, and cheap enough for tens of thousands of faces.

use std::collections::{HashMap, HashSet};

use crate::face::Embedding;
use crate::ids::{FaceId, PhotoId};
use crate::ports::StoreError;

/// A group needs faces from at least this many distinct photos to count as a
/// person.
pub const MIN_PHOTOS: usize = 3;
/// Representatives kept per group: a new member is compared with these only.
pub const MAX_REPS: usize = 8;
/// A member this similar to an existing representative adds no new view of the
/// person, so it does not become a representative itself.
const REP_REDUNDANT: f32 = 0.92;

/// A face that may be grouped.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupingFace {
    /// The face.
    pub face: FaceId,
    /// Its photo.
    pub photo: PhotoId,
    /// Its embedding.
    pub embedding: Embedding,
}

/// Source of the faces to group.
pub trait GroupingStore {
    /// Faces whose decision is `Unknown`, of good quality, in face-id order.
    /// Faces a human decided (confirmed or rejected) never appear.
    fn unknown_faces_for_grouping(&self) -> Result<Vec<GroupingFace>, StoreError>;
}

/// One unnamed person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnnamedGroup {
    /// Smallest face id of the group: a stable key and its representative face.
    pub key: FaceId,
    /// Its faces, ascending.
    pub faces: Vec<FaceId>,
    /// Distinct photos they appear in, ascending.
    pub photos: Vec<PhotoId>,
    /// 0-based letter index: 0 is "A", 1 is "B" (see [`letter_label`]). Right after
    /// [`unnamed_people`] it is the position by size; [`keep_letters`] makes it stable.
    pub letter: usize,
}

/// The outcome of grouping.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnnamedPeople {
    /// Qualifying groups. Straight from [`unnamed_people`] they are biggest first
    /// (distinct photos, descending, ties by smallest face id) and `letter` is the
    /// position; after [`keep_letters`] they are ordered by `letter`.
    pub groups: Vec<UnnamedGroup>,
    /// Faces in no qualifying group, ascending.
    pub unidentified_faces: Vec<FaceId>,
    /// Distinct photos holding at least one unidentified face, ascending.
    pub unidentified_photos: Vec<PhotoId>,
}

/// "A", "B", ... "Z", "AA", "AB", ... for a 0-based position.
pub fn letter_label(index: usize) -> String {
    let mut n = index + 1;
    let mut out = Vec::new();
    while n > 0 {
        let rem = (n - 1) % 26;
        out.push(b'A' + u8::try_from(rem).unwrap_or(0));
        n = (n - 1) / 26;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() {
        return f32::NEG_INFINITY;
    }
    let mut acc = [0.0f32; 8];
    let (ca, ra) = a.as_chunks::<8>();
    let (cb, rb) = b.as_chunks::<8>();
    for (x, y) in ca.iter().zip(cb) {
        for i in 0..8 {
            acc[i] += x[i] * y[i];
        }
    }
    let tail: f32 = ra.iter().zip(rb).map(|(x, y)| x * y).sum();
    acc.iter().sum::<f32>() + tail
}

struct Group {
    members: Vec<usize>,
    photos: HashSet<PhotoId>,
    /// Representatives' components, one after another.
    reps: Vec<f32>,
    rep_count: usize,
    dim: usize,
}

impl Group {
    fn new(dim: usize) -> Self {
        Self {
            members: Vec::new(),
            photos: HashSet::new(),
            reps: Vec::with_capacity(dim * 2),
            rep_count: 0,
            dim,
        }
    }

    /// Max cosine of `v` over the representatives.
    fn best_against(&self, v: &[f32]) -> f32 {
        if self.dim != v.len() || self.dim == 0 {
            return f32::NEG_INFINITY;
        }
        self.reps
            .chunks_exact(self.dim)
            .map(|rep| dot(rep, v))
            .fold(f32::NEG_INFINITY, f32::max)
    }

    fn add(&mut self, index: usize, photo: PhotoId, v: &[f32], best_against_reps: f32) {
        self.members.push(index);
        self.photos.insert(photo);
        if self.rep_count < MAX_REPS && best_against_reps < REP_REDUNDANT {
            self.reps.extend_from_slice(v);
            self.rep_count += 1;
        }
    }
}

/// Groups `faces` greedily. Faces are processed in face-id order whatever the
/// order of `faces`; `threshold` is the minimum cosine to a group
/// representative. Returns every group, singletons included, as lists of
/// indices into the sorted order of `faces` (see [`unnamed_people`]).
fn greedy_groups(faces: &[&GroupingFace], threshold: f32) -> Vec<Vec<usize>> {
    let mut groups: Vec<Group> = Vec::new();
    for (index, face) in faces.iter().enumerate() {
        let v = face.embedding.as_slice();
        let mut best: Option<(usize, f32)> = None;
        for (g, group) in groups.iter().enumerate() {
            if group.photos.contains(&face.photo) {
                continue;
            }
            let score = group.best_against(v);
            if score >= threshold && best.is_none_or(|(_, s)| score > s) {
                best = Some((g, score));
            }
        }
        match best {
            Some((g, score)) => groups[g].add(index, face.photo, v, score),
            None => {
                let mut group = Group::new(v.len());
                group.add(index, face.photo, v, f32::NEG_INFINITY);
                groups.push(group);
            }
        }
    }
    groups.into_iter().map(|g| g.members).collect()
}

/// Sorts the faces into unnamed people and unidentified faces.
///
/// `threshold` is the project's auto-assign threshold (calibrated or
/// provisional). The same faces always give the same groups and the same
/// letters.
pub fn unnamed_people(faces: &[GroupingFace], threshold: f32) -> UnnamedPeople {
    let mut sorted: Vec<&GroupingFace> = faces.iter().collect();
    sorted.sort_by_key(|f| f.face);
    sorted.dedup_by_key(|f| f.face);

    let mut people = UnnamedPeople::default();
    let mut groups: Vec<UnnamedGroup> = Vec::new();
    let mut loose: Vec<&GroupingFace> = Vec::new();
    for members in greedy_groups(&sorted, threshold) {
        let mut photos: Vec<PhotoId> = members.iter().map(|&i| sorted[i].photo).collect();
        photos.sort();
        photos.dedup();
        if photos.len() >= MIN_PHOTOS {
            let ids: Vec<FaceId> = members.iter().map(|&i| sorted[i].face).collect();
            groups.push(UnnamedGroup {
                key: ids[0],
                faces: ids,
                photos,
                letter: 0,
            });
        } else {
            loose.extend(members.iter().map(|&i| sorted[i]));
        }
    }
    groups.sort_by(|a, b| b.photos.len().cmp(&a.photos.len()).then(a.key.cmp(&b.key)));
    for (position, group) in groups.iter_mut().enumerate() {
        group.letter = position;
    }
    loose.sort_by_key(|f| f.face);
    let mut photos: Vec<PhotoId> = loose.iter().map(|f| f.photo).collect();
    photos.sort();
    photos.dedup();
    people.groups = groups;
    people.unidentified_faces = loose.iter().map(|f| f.face).collect();
    people.unidentified_photos = photos;
    people
}

/// Where the letters already handed out are remembered, so that a group keeps its letter
/// when the groups are worked out again (for example after somebody else was named).
pub trait LetterStore {
    /// Every remembered face with its letter index, including faces of groups that were
    /// named or vanished: their letters are never handed out again.
    fn unnamed_letters(&self) -> Result<HashMap<FaceId, usize>, StoreError>;
    /// Remembers (or changes) the letter index of each face.
    fn save_unnamed_letters(&self, letters: &[(FaceId, usize)]) -> Result<(), StoreError>;
}

/// Gives every group the letter it had before and returns what changed and must be
/// remembered.
///
/// A group takes the letter most of its remembered faces carry (ties: the lowest); if
/// another, bigger group already took it, or it has none, the group gets the next letter
/// nobody ever had. Letters of named or vanished groups stay taken. Groups end up ordered
/// by letter.
pub fn keep_letters(
    people: &mut UnnamedPeople,
    remembered: &HashMap<FaceId, usize>,
) -> Vec<(FaceId, usize)> {
    let mut next_free = remembered.values().max().map_or(0, |max| max + 1);
    let mut taken: HashSet<usize> = HashSet::new();
    // `groups` is biggest first, so a bigger group wins a contested letter.
    for group in &mut people.groups {
        let mut votes: HashMap<usize, usize> = HashMap::new();
        for face in &group.faces {
            if let Some(letter) = remembered.get(face) {
                *votes.entry(*letter).or_default() += 1;
            }
        }
        let mut candidates: Vec<(usize, usize)> = votes.into_iter().collect();
        candidates.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let letter = match candidates.iter().find(|(l, _)| !taken.contains(l)) {
            Some((letter, _)) => *letter,
            None => {
                let letter = next_free;
                next_free += 1;
                letter
            }
        };
        taken.insert(letter);
        group.letter = letter;
    }
    people.groups.sort_by_key(|g| g.letter);
    people
        .groups
        .iter()
        .flat_map(|g| g.faces.iter().map(|f| (*f, g.letter)))
        .filter(|(face, letter)| remembered.get(face) != Some(letter))
        .collect()
}

/// Loads the unknown faces of `store` and sorts them (see [`unnamed_people`]).
pub fn unnamed_people_of<S: GroupingStore + ?Sized>(
    store: &S,
    threshold: f32,
) -> Result<UnnamedPeople, StoreError> {
    Ok(unnamed_people(
        &store.unknown_faces_for_grouping()?,
        threshold,
    ))
}

/// Like [`unnamed_people_of`], but every group keeps the letter it was first given.
pub fn unnamed_people_with_letters<S: GroupingStore + LetterStore + ?Sized>(
    store: &S,
    threshold: f32,
) -> Result<UnnamedPeople, StoreError> {
    let mut people = unnamed_people_of(store, threshold)?;
    let changed = keep_letters(&mut people, &store.unnamed_letters()?);
    if !changed.is_empty() {
        store.save_unnamed_letters(&changed)?;
    }
    Ok(people)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emb(v: &[f32]) -> Embedding {
        Embedding::new(v.to_vec()).expect("valid embedding")
    }

    fn gf(face: i64, photo: i64, embedding: Embedding) -> GroupingFace {
        GroupingFace {
            face: FaceId(face),
            photo: PhotoId(photo),
            embedding,
        }
    }

    /// `n` faces of one identity (`axis` direction), each in its own photo.
    fn person(first_face: i64, first_photo: i64, n: i64, axis: usize) -> Vec<GroupingFace> {
        (0..n)
            .map(|i| {
                let mut v = vec![0.0; 8];
                v[axis] = 1.0;
                v[(axis + 1) % 8] = 0.05 * (i as f32);
                gf(first_face + i, first_photo + i, emb(&v))
            })
            .collect()
    }

    #[test]
    fn letters_run_a_to_z_then_aa() {
        let cases = [
            (0, "A"),
            (1, "B"),
            (25, "Z"),
            (26, "AA"),
            (27, "AB"),
            (51, "AZ"),
            (52, "BA"),
            (701, "ZZ"),
            (702, "AAA"),
        ];
        for (index, label) in cases {
            assert_eq!(letter_label(index), label, "index {index}");
        }
    }

    #[test]
    fn a_group_needs_three_distinct_photos() {
        let two = person(1, 100, 2, 0);
        assert!(unnamed_people(&two, 0.45).groups.is_empty());
        let three = person(1, 100, 3, 0);
        let found = unnamed_people(&three, 0.45);
        assert_eq!(found.groups.len(), 1);
        assert_eq!(found.groups[0].photos.len(), 3);
        assert!(found.unidentified_faces.is_empty());
    }

    #[test]
    fn two_faces_of_one_photo_never_share_a_group() {
        // Identical embeddings, but face 2 is in the same photo as face 1.
        let mut faces = person(1, 100, 3, 0);
        faces.push(gf(4, 100, faces[0].embedding.clone()));
        let found = unnamed_people(&faces, 0.45);
        for group in &found.groups {
            let mut seen = HashSet::new();
            for id in &group.faces {
                let photo = faces.iter().find(|f| f.face == *id).map(|f| f.photo);
                assert!(seen.insert(photo), "a photo appears twice in a group");
            }
        }
        assert_eq!(found.groups.len(), 1);
        assert_eq!(found.unidentified_faces, vec![FaceId(4)]);
        assert_eq!(found.unidentified_photos, vec![PhotoId(100)]);
    }

    #[test]
    fn a_face_below_the_threshold_opens_its_own_group() {
        let mut faces = person(1, 100, 3, 0);
        faces.push(gf(9, 200, emb(&[0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0])));
        let found = unnamed_people(&faces, 0.45);
        assert_eq!(found.groups.len(), 1);
        assert_eq!(found.groups[0].faces, vec![FaceId(1), FaceId(2), FaceId(3)]);
        assert_eq!(found.unidentified_faces, vec![FaceId(9)]);
    }

    #[test]
    fn a_face_joins_the_best_of_two_groups() {
        // Two groups 90 degrees apart; the new face leans towards the second.
        let mut faces = person(1, 100, 3, 0);
        faces.extend(person(10, 200, 3, 1));
        faces.push(gf(20, 300, emb(&[0.3, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0])));
        let found = unnamed_people(&faces, 0.2);
        let second = found
            .groups
            .iter()
            .find(|g| g.faces.contains(&FaceId(10)))
            .expect("second group");
        assert!(second.faces.contains(&FaceId(20)));
    }

    #[test]
    fn letters_go_to_the_biggest_group_first_then_the_smallest_face_id() {
        let mut faces = Vec::new();
        faces.extend(person(50, 500, 3, 0)); // 3 photos, key 50
        faces.extend(person(10, 100, 5, 2)); // 5 photos, key 10
        faces.extend(person(30, 300, 3, 4)); // 3 photos, key 30
        let found = unnamed_people(&faces, 0.45);
        let keys: Vec<i64> = found.groups.iter().map(|g| g.key.0).collect();
        assert_eq!(keys, vec![10, 30, 50]);
    }

    #[test]
    fn the_result_does_not_depend_on_the_order_of_the_input() {
        let mut faces = Vec::new();
        faces.extend(person(1, 100, 4, 0));
        faces.extend(person(20, 200, 3, 3));
        faces.extend(person(40, 300, 2, 5));
        let forward = unnamed_people(&faces, 0.45);
        faces.reverse();
        let backward = unnamed_people(&faces, 0.45);
        assert_eq!(forward, backward);
    }

    #[test]
    fn unidentified_photos_are_counted_once_each() {
        // Two loose faces in one photo, one in another.
        let faces = vec![
            gf(1, 100, emb(&[1.0, 0.0, 0.0])),
            gf(2, 100, emb(&[0.0, 1.0, 0.0])),
            gf(3, 101, emb(&[0.0, 0.0, 1.0])),
        ];
        let found = unnamed_people(&faces, 0.45);
        assert!(found.groups.is_empty());
        assert_eq!(found.unidentified_faces.len(), 3);
        assert_eq!(found.unidentified_photos, vec![PhotoId(100), PhotoId(101)]);
    }

    #[test]
    fn faces_of_another_dimension_never_join() {
        let mut faces = person(1, 100, 3, 0);
        faces.push(gf(9, 900, emb(&[1.0, 0.0, 0.0])));
        let found = unnamed_people(&faces, 0.45);
        assert_eq!(found.groups.len(), 1);
        assert_eq!(found.unidentified_faces, vec![FaceId(9)]);
    }

    // ---- stable letters

    fn letters(people: &UnnamedPeople) -> Vec<(i64, usize)> {
        people.groups.iter().map(|g| (g.key.0, g.letter)).collect()
    }

    fn remember(people: &UnnamedPeople, into: &mut HashMap<FaceId, usize>) {
        for g in &people.groups {
            for f in &g.faces {
                into.insert(*f, g.letter);
            }
        }
    }

    #[test]
    fn the_first_letters_follow_the_size() {
        let mut faces = person(10, 100, 3, 0);
        faces.extend(person(30, 300, 5, 2));
        let mut found = unnamed_people(&faces, 0.45);
        let saved = keep_letters(&mut found, &HashMap::new());
        assert_eq!(letters(&found), vec![(30, 0), (10, 1)]);
        assert_eq!(saved.len(), 8, "every face is remembered");
    }

    #[test]
    fn a_group_keeps_its_letter_when_the_one_before_it_disappears() {
        let mut faces = person(10, 100, 5, 0); // A
        faces.extend(person(30, 300, 4, 2)); // B
        faces.extend(person(50, 500, 3, 4)); // C
        let mut first = unnamed_people(&faces, 0.45);
        keep_letters(&mut first, &HashMap::new());
        let mut remembered = HashMap::new();
        remember(&first, &mut remembered);

        // A is named: its faces stop being unknown.
        faces.retain(|f| f.face.0 >= 30);
        let mut second = unnamed_people(&faces, 0.45);
        keep_letters(&mut second, &remembered);
        assert_eq!(letters(&second), vec![(30, 1), (50, 2)]);
    }

    #[test]
    fn a_new_group_gets_the_next_letter_nobody_had() {
        let mut faces = person(10, 100, 3, 0);
        faces.extend(person(30, 300, 3, 2));
        let mut first = unnamed_people(&faces, 0.45);
        keep_letters(&mut first, &HashMap::new());
        let mut remembered = HashMap::new();
        remember(&first, &mut remembered);

        // A bigger newcomer does not push the old groups around.
        faces.extend(person(70, 700, 9, 5));
        let mut second = unnamed_people(&faces, 0.45);
        keep_letters(&mut second, &remembered);
        assert_eq!(letters(&second), vec![(10, 0), (30, 1), (70, 2)]);
    }

    #[test]
    fn a_letter_of_a_named_group_is_not_given_to_somebody_else() {
        let mut faces = person(10, 100, 5, 0);
        faces.extend(person(30, 300, 3, 2));
        let mut first = unnamed_people(&faces, 0.45);
        keep_letters(&mut first, &HashMap::new());
        let mut remembered = HashMap::new();
        remember(&first, &mut remembered);
        // Both disappear (named), then a new one shows up.
        let later = person(90, 900, 3, 6);
        let mut found = unnamed_people(&later, 0.45);
        keep_letters(&mut found, &remembered);
        assert_eq!(letters(&found), vec![(90, 2)]);
    }

    #[test]
    fn a_contested_letter_goes_to_the_bigger_group() {
        // One group (letter 0) splits into two: the bigger part keeps the letter.
        let mut faces = person(10, 100, 3, 0);
        faces.extend(person(20, 200, 5, 0));
        let mut remembered = HashMap::new();
        for f in &faces {
            remembered.insert(f.face, 0);
        }
        // Make the two halves different directions so they come out as two groups.
        let mut split = person(10, 100, 3, 0);
        split.extend(person(20, 200, 5, 3));
        let mut found = unnamed_people(&split, 0.45);
        keep_letters(&mut found, &remembered);
        assert_eq!(letters(&found), vec![(20, 0), (10, 1)]);
    }

    #[test]
    fn a_group_keeps_its_letter_when_its_first_face_leaves() {
        let mut faces = person(10, 100, 4, 0);
        faces.extend(person(30, 300, 3, 2));
        let mut first = unnamed_people(&faces, 0.45);
        keep_letters(&mut first, &HashMap::new());
        let mut remembered = HashMap::new();
        remember(&first, &mut remembered);
        faces.retain(|f| f.face.0 != 10); // the smallest face id of the first group
        let mut second = unnamed_people(&faces, 0.45);
        keep_letters(&mut second, &remembered);
        assert_eq!(letters(&second), vec![(11, 0), (30, 1)]);
    }

    #[test]
    fn nothing_changes_when_nothing_changed() {
        let mut faces = person(10, 100, 4, 0);
        faces.extend(person(30, 300, 3, 2));
        let mut first = unnamed_people(&faces, 0.45);
        keep_letters(&mut first, &HashMap::new());
        let mut remembered = HashMap::new();
        remember(&first, &mut remembered);
        let mut again = unnamed_people(&faces, 0.45);
        assert!(keep_letters(&mut again, &remembered).is_empty());
        assert_eq!(first, again);
    }

    // ---- scale

    /// Deterministic pseudo-random numbers (no dependencies).
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> f32 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            // Roughly centered noise in [-1, 1).
            ((self.0 >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
        }

        fn unit(&mut self, dim: usize) -> Vec<f32> {
            let v: Vec<f32> = (0..dim).map(|_| self.next()).collect();
            let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            v.into_iter().map(|x| x / norm).collect()
        }
    }

    /// `people` identities of `per_person` faces each, in 512-d: two faces of
    /// one identity score about 0.55, faces of different identities near 0.
    fn synthetic(people: usize, per_person: usize) -> Vec<GroupingFace> {
        let mut rng = Lcg(42);
        let identities: Vec<Vec<f32>> = (0..people).map(|_| rng.unit(512)).collect();
        let mut faces = Vec::new();
        let mut id = 0;
        for round in 0..per_person {
            for (p, identity) in identities.iter().enumerate() {
                let noise = rng.unit(512);
                let v: Vec<f32> = identity
                    .iter()
                    .zip(&noise)
                    .map(|(a, b)| a + 0.9 * b)
                    .collect();
                id += 1;
                faces.push(GroupingFace {
                    face: FaceId(id),
                    photo: PhotoId((round * people + p) as i64 / 2 + 1),
                    embedding: emb(&v),
                });
            }
        }
        faces
    }

    #[test]
    fn a_small_crowd_is_split_into_its_people() {
        let faces = synthetic(20, 15);
        let found = unnamed_people(&faces, 0.45);
        assert_eq!(found.groups.len(), 20, "one group per identity");
        assert!(found.groups.iter().all(|g| g.faces.len() == 15));
        assert!(found.unidentified_faces.is_empty());
    }

    #[test]
    #[ignore = "scale check: 20k faces, slow in a debug build"]
    fn twenty_thousand_faces_group_in_reasonable_time() {
        let faces = synthetic(500, 40);
        assert_eq!(faces.len(), 20_000);
        let started = std::time::Instant::now();
        let found = unnamed_people(&faces, 0.45);
        let elapsed = started.elapsed();
        assert_eq!(found.groups.len(), 500);
        assert!(
            elapsed < std::time::Duration::from_secs(120),
            "took {elapsed:?}"
        );
    }
}
