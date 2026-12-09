//! Thumbnails for the review screens, served to the window through the `lumen-thumb` custom
//! protocol. No Tauri types here: the protocol handler only turns a path into a response.
//!
//! A face is looked up through the photo it was listed with (`remember_faces`), because the
//! store finds faces by photo. A face nobody listed yet is simply "not found".
//! Image bytes are never logged.

use std::sync::{Condvar, Mutex, PoisonError};

use lumen_core::ids::{FaceId, PhotoId};
use lumen_engine::FastPhotoDecoder;
use lumen_engine::thumbs::{PHOTO_THUMB_LONG_SIDE, ThumbCache, face_thumbnail, photo_thumbnail};

use super::AppService;

/// Side of a face thumbnail. Larger than the 160 px default: the review screen shows it big.
pub const FACE_THUMB_SIZE: u32 = 256;
/// The custom protocol's name.
pub const SCHEME: &str = "lumen-thumb";
/// Thumbnails built at the same time. A grid asks for dozens at once, each one decodes a photo.
const MAX_AT_ONCE: usize = 4;

/// Which thumbnail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThumbKind {
    Face(i64),
    Photo(i64),
}

/// Why there is no thumbnail. Both look the same to the person: a neutral placeholder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThumbMiss {
    /// No such face or photo, or the file cannot be read (unplugged drive, moved, damaged).
    NotFound,
    /// The project could not be read.
    Failed,
}

/// What the protocol answers with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThumbResponse {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

impl ThumbResponse {
    /// For a request that arrives before the service exists.
    pub fn not_found() -> Self {
        Self::miss(404)
    }

    fn miss(status: u16) -> Self {
        Self {
            status,
            content_type: "text/plain",
            body: Vec::new(),
        }
    }
}

/// Reads `/face/12` or `/photo/7`. The webview may encode the slash (`/face%2F12`).
pub fn parse_thumb_path(path: &str) -> Option<ThumbKind> {
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let path = path.replace("%2F", "/").replace("%2f", "/");
    let mut parts = path.trim_start_matches('/').split('/');
    let (kind, id) = (parts.next()?, parts.next()?);
    if parts.next().is_some() || id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let id: i64 = id.parse().ok()?;
    match kind {
        "face" => Some(ThumbKind::Face(id)),
        "photo" => Some(ThumbKind::Photo(id)),
        _ => None,
    }
}

/// Limits how many thumbnails are built at once.
pub(crate) struct Gate {
    free: Mutex<usize>,
    wake: Condvar,
}

impl Gate {
    pub(crate) fn new() -> Self {
        Self {
            free: Mutex::new(MAX_AT_ONCE),
            wake: Condvar::new(),
        }
    }

    fn enter(&self) -> GateGuard<'_> {
        let mut free = self.free.lock().unwrap_or_else(PoisonError::into_inner);
        while *free == 0 {
            free = self.wake.wait(free).unwrap_or_else(PoisonError::into_inner);
        }
        *free -= 1;
        GateGuard(self)
    }
}

struct GateGuard<'a>(&'a Gate);

impl Drop for GateGuard<'_> {
    fn drop(&mut self) {
        *self.0.free.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        self.0.wake.notify_one();
    }
}

impl AppService {
    /// Remembers which photo each listed face belongs to, so its thumbnail can be made.
    pub(crate) fn remember_faces(&self, faces: Vec<(i64, i64)>) {
        self.inner.faces().extend(faces);
    }

    /// The thumbnail, from the project's cache or made (and cached) now.
    pub fn thumbnail(&self, kind: ThumbKind) -> Result<Vec<u8>, ThumbMiss> {
        let project = self.project().map_err(|_| ThumbMiss::NotFound)?;
        let _turn = self.inner.thumb_gate.enter();
        let store = project.store();
        let cache = ThumbCache::new(project.dir().join("cache").join("thumbs"));
        let failed = |_| ThumbMiss::Failed;

        let photo_id = match kind {
            ThumbKind::Photo(id) => PhotoId(id),
            ThumbKind::Face(id) => {
                let known = self.inner.faces().get(&id).copied();
                PhotoId(known.ok_or(ThumbMiss::NotFound)?)
            }
        };
        let photo = store
            .photo(photo_id)
            .map_err(failed)?
            .ok_or(ThumbMiss::NotFound)?;
        let rel = &photo.rel_path;
        let decode = || {
            let root = store
                .root_path(photo.root_id)
                .map_err(|_| lumen_engine::thumbs::ThumbError::Io("root".into()))?;
            FastPhotoDecoder::new(|_| None)
                .decode_path(&root.join(rel))
                .map_err(|e| lumen_engine::thumbs::ThumbError::Io(e.to_string()))
        };

        let made = match kind {
            ThumbKind::Photo(_) => cache.photo_or_create(&photo.content_key, || {
                photo_thumbnail(&decode()?, PHOTO_THUMB_LONG_SIDE)
            }),
            ThumbKind::Face(face) => {
                let faces = store.faces_of_photo(photo_id).map_err(failed)?;
                let index = faces
                    .iter()
                    .position(|f| f.id == FaceId(face))
                    .ok_or(ThumbMiss::NotFound)?;
                let bbox = faces[index].face.detection.bbox;
                let index = u32::try_from(index).map_err(|_| ThumbMiss::NotFound)?;
                cache.face_or_create(&photo.content_key, index, || {
                    face_thumbnail(&decode()?, &bbox, FACE_THUMB_SIZE)
                })
            }
        };
        made.map_err(|_| ThumbMiss::NotFound)
    }

    /// Answers a request of the custom protocol: `path` is the URL path, e.g. `/face/12`.
    pub fn serve_thumbnail(&self, path: &str) -> ThumbResponse {
        let Some(kind) = parse_thumb_path(path) else {
            return ThumbResponse::miss(404);
        };
        match self.thumbnail(kind) {
            Ok(body) => ThumbResponse {
                status: 200,
                content_type: "image/jpeg",
                body,
            },
            Err(ThumbMiss::NotFound) => ThumbResponse::miss(404),
            Err(ThumbMiss::Failed) => ThumbResponse::miss(500),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_parsed_strictly() {
        assert_eq!(parse_thumb_path("/face/12"), Some(ThumbKind::Face(12)));
        assert_eq!(parse_thumb_path("face/12"), Some(ThumbKind::Face(12)));
        assert_eq!(parse_thumb_path("/photo/7"), Some(ThumbKind::Photo(7)));
        assert_eq!(parse_thumb_path("/face%2F12"), Some(ThumbKind::Face(12)));
        assert_eq!(parse_thumb_path("/face%2f12"), Some(ThumbKind::Face(12)));
        assert_eq!(parse_thumb_path("/face/12?e=3"), Some(ThumbKind::Face(12)));
        for bad in [
            "",
            "/",
            "/face",
            "/face/",
            "/face/-1",
            "/face/1x",
            "/x/1",
            "/face/1/2",
        ] {
            assert_eq!(parse_thumb_path(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_gate_lets_in_at_most_the_allowed_number() {
        let gate = Gate::new();
        let guards: Vec<_> = (0..MAX_AT_ONCE).map(|_| gate.enter()).collect();
        assert_eq!(*gate.free.lock().expect("free"), 0);
        drop(guards);
        assert_eq!(*gate.free.lock().expect("free"), MAX_AT_ONCE);
    }
}
