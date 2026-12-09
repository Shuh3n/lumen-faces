//! Strongly typed identifiers. All are plain `i64` row ids.

use std::fmt;

macro_rules! id_type {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub i64);

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }
    };
}

id_type!(
    /// Identifies a person (a known individual in the gallery).
    PersonId
);
id_type!(
    /// Identifies a photo in the project.
    PhotoId
);
id_type!(
    /// Identifies a detected face.
    FaceId
);
id_type!(
    /// Identifies a library root (a folder the photos live under).
    RootId
);
