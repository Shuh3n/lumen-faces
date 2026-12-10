//! What the user asked to export, plus its canonical text form (stored with
//! the run so an interrupted export resumes with the exact same options).

use crate::error::ExportError;
use crate::layout::CollageLayout;

/// Export options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportOptions {
    /// `<out>/<Person>/` with the original files (hardlink or copy).
    pub folders: bool,
    /// `<out>/Collages/<Person>_NN.jpg` contact sheets.
    pub collages: bool,
    /// `<out>/Zips/<Person>.zip` (stored; split when `zip_max_bytes` is set).
    pub zips: bool,
    /// Collage sheet format.
    pub collage_layout: CollageLayout,
    /// Split zips so that none exceeds this size (a lone photo bigger than
    /// the limit gets a zip of its own). `None`: one zip per person.
    pub zip_max_bytes: Option<u64>,
    /// Only this person (case-insensitive name). `None`: everybody.
    pub person: Option<String>,
    /// Event / project name printed in the collage header.
    pub event_name: String,
    /// Also make the folder of the faces nobody could identify. Off by default: those are people
    /// who gave no reference photo and no consent.
    pub include_unidentified: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            folders: true,
            collages: false,
            zips: false,
            collage_layout: CollageLayout::A4,
            zip_max_bytes: None,
            person: None,
            event_name: String::new(),
            include_unidentified: false,
        }
    }
}

const VERSION: &str = "v1";

pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, ';' | '=' | '%') || c.is_control() {
            let mut buf = [0u8; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub(crate) fn unescape(text: &str) -> Result<String, ExportError> {
    let bad = || ExportError::Invalid(format!("bad escape in options {text:?}"));
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = text.get(i + 1..i + 3).ok_or_else(bad)?;
            out.push(u8::from_str_radix(hex, 16).map_err(|_| bad())?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| bad())
}

impl ExportOptions {
    /// Canonical, round-trippable text. Equal options give equal text.
    pub fn to_text(&self) -> String {
        let mut text = format!(
            "{VERSION};folders={};collages={};zips={};layout={};zip_max={};person={};event={}",
            u8::from(self.folders),
            u8::from(self.collages),
            u8::from(self.zips),
            self.collage_layout.name(),
            self.zip_max_bytes.unwrap_or(0),
            escape(self.person.as_deref().unwrap_or("")),
            escape(&self.event_name),
        );
        // Only when on, so the text (the identity of a run) of every earlier export is unchanged.
        if self.include_unidentified {
            text.push_str(";unidentified=1");
        }
        text
    }

    /// Inverse of [`ExportOptions::to_text`].
    pub fn from_text(text: &str) -> Result<Self, ExportError> {
        let bad = |why: &str| ExportError::Invalid(format!("export options {text:?}: {why}"));
        let mut parts = text.split(';');
        if parts.next() != Some(VERSION) {
            return Err(bad("unknown version"));
        }
        let mut options = Self::default();
        let mut seen = 0;
        for part in parts {
            let (key, value) = part.split_once('=').ok_or_else(|| bad("missing '='"))?;
            let flag = |v: &str| match v {
                "0" => Ok(false),
                "1" => Ok(true),
                _ => Err(bad("flag must be 0 or 1")),
            };
            match key {
                "folders" => options.folders = flag(value)?,
                "collages" => options.collages = flag(value)?,
                "zips" => options.zips = flag(value)?,
                "layout" => {
                    options.collage_layout =
                        CollageLayout::parse(value).ok_or_else(|| bad("unknown layout"))?;
                }
                "zip_max" => {
                    let n: u64 = value.parse().map_err(|_| bad("zip_max is not a number"))?;
                    options.zip_max_bytes = (n > 0).then_some(n);
                }
                "person" => {
                    let v = unescape(value)?;
                    options.person = (!v.is_empty()).then_some(v);
                }
                "event" => options.event_name = unescape(value)?,
                "unidentified" => {
                    if value != "1" {
                        return Err(bad("unidentified is only written as 1"));
                    }
                    options.include_unidentified = true;
                    continue;
                }
                _ => return Err(bad("unknown key")),
            }
            seen += 1;
        }
        if seen != 7 {
            return Err(bad("expected 7 fields"));
        }
        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_round_trip_through_text() {
        let all = ExportOptions {
            folders: true,
            collages: true,
            zips: true,
            collage_layout: CollageLayout::Phone,
            zip_max_bytes: Some(25 * 1024 * 1024),
            person: Some("Ana; Pérez=%".into()),
            event_name: "Camp 2026\nweek 1".into(),
            include_unidentified: true,
        };
        for o in [ExportOptions::default(), all] {
            assert_eq!(ExportOptions::from_text(&o.to_text()), Ok(o));
        }
    }

    #[test]
    fn equal_options_have_equal_text_and_different_options_do_not() {
        let a = ExportOptions::default();
        let mut b = a.clone();
        assert_eq!(a.to_text(), b.to_text());
        b.zip_max_bytes = Some(1);
        assert_ne!(a.to_text(), b.to_text());
        b = a.clone();
        b.event_name = "x".into();
        assert_ne!(a.to_text(), b.to_text());
    }

    #[test]
    fn unidentified_is_off_by_default_and_part_of_the_identity_when_on() {
        let off = ExportOptions::default();
        assert!(!off.include_unidentified);
        // The text of an export made before the option existed is unchanged, so it still resumes.
        assert!(!off.to_text().contains("unidentified"));
        let on = ExportOptions {
            include_unidentified: true,
            ..ExportOptions::default()
        };
        assert_ne!(off.to_text(), on.to_text());
        assert_eq!(ExportOptions::from_text(&off.to_text()), Ok(off));
        assert_eq!(ExportOptions::from_text(&on.to_text()), Ok(on));
    }

    #[test]
    fn malformed_text_is_rejected() {
        for bad in [
            "",
            "v2;folders=1",
            "v1;folders=1",
            "v1;folders=2;collages=0;zips=0;layout=a4;zip_max=0;person=;event=",
            "v1;folders=1;collages=0;zips=0;layout=a5;zip_max=0;person=;event=",
            "v1;folders=1;collages=0;zips=0;layout=a4;zip_max=x;person=;event=",
            "v1;folders=1;collages=0;zips=0;layout=a4;zip_max=0;person=%zz;event=",
            "v1;folders=1;collages=0;zips=0;layout=a4;zip_max=0;person=;event=;extra=1",
        ] {
            assert!(ExportOptions::from_text(bad).is_err(), "{bad:?}");
        }
    }
}
