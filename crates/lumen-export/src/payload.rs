//! The text stored in `export_items.payload`: which photos an item writes.
//!
//! One line per photo, `root_id <TAB> rel_path <TAB> output_name`, every field
//! percent-escaped. A collage sheet adds a first line `sheet <TAB> n <TAB> total`.
//! Sources are stored as (root, relative path), not absolute paths, so a root
//! remapped to another drive letter between a crash and the resume still works.

use lumen_core::ids::RootId;

use crate::error::ExportError;
use crate::options::{escape, unescape};

/// One photo of an item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayloadPhoto {
    /// Library root of the source.
    pub root: RootId,
    /// Path of the source relative to the root.
    pub rel_path: String,
    /// File name in the folder / zip.
    pub name: String,
}

/// Decoded payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Payload {
    /// Collage sheets: `(sheet number from 1, total sheets)`.
    pub sheet: Option<(u32, u32)>,
    /// Photos, in output order.
    pub photos: Vec<PayloadPhoto>,
}

impl Payload {
    /// Serializes.
    pub fn encode(&self) -> String {
        let mut lines = Vec::with_capacity(self.photos.len() + 1);
        if let Some((n, total)) = self.sheet {
            lines.push(format!("sheet\t{n}\t{total}"));
        }
        for p in &self.photos {
            lines.push(format!(
                "{}\t{}\t{}",
                p.root.0,
                escape(&p.rel_path),
                escape(&p.name)
            ));
        }
        lines.join("\n")
    }

    /// Parses what [`Payload::encode`] wrote.
    pub fn decode(text: &str) -> Result<Self, ExportError> {
        let bad = |why: &str| ExportError::Invalid(format!("corrupt export payload: {why}"));
        let mut sheet = None;
        let mut photos = Vec::new();
        for (i, line) in text.lines().enumerate() {
            let fields: Vec<&str> = line.split('\t').collect();
            if i == 0 && fields.first() == Some(&"sheet") {
                let [_, n, total] = fields[..] else {
                    return Err(bad("sheet header"));
                };
                sheet = Some((
                    n.parse().map_err(|_| bad("sheet number"))?,
                    total.parse().map_err(|_| bad("sheet total"))?,
                ));
                continue;
            }
            let [root, rel, name] = fields[..] else {
                return Err(bad("photo line"));
            };
            photos.push(PayloadPhoto {
                root: RootId(root.parse().map_err(|_| bad("root id"))?),
                rel_path: unescape(rel)?,
                name: unescape(name)?,
            });
        }
        Ok(Self { sheet, photos })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photo(root: i64, rel: &str, name: &str) -> PayloadPhoto {
        PayloadPhoto {
            root: RootId(root),
            rel_path: rel.into(),
            name: name.into(),
        }
    }

    #[test]
    fn payloads_round_trip_including_awkward_names() {
        let payloads = [
            Payload {
                sheet: None,
                photos: vec![photo(1, "day 2/img (1).jpg", "img (1).jpg")],
            },
            Payload {
                sheet: Some((2, 5)),
                photos: vec![
                    photo(1, "a\tb\nc%d;e=f.jpg", "x.jpg"),
                    photo(3, "ñandú/é.jpg", "é.jpg"),
                ],
            },
            Payload {
                sheet: None,
                photos: vec![],
            },
        ];
        for p in payloads {
            assert_eq!(Payload::decode(&p.encode()), Ok(p));
        }
    }

    #[test]
    fn corrupt_payloads_are_rejected() {
        for bad in [
            "1\tonly two",
            "x\ta\tb",
            "sheet\t1",
            "sheet\tx\t2",
            "1\ta\tb\tc",
        ] {
            assert!(Payload::decode(bad).is_err(), "{bad:?}");
        }
    }
}
