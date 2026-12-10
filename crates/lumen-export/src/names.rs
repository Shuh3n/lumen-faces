//! Windows-safe names: sanitizing person folders and file names, and
//! deterministic collision resolution (`name (2).jpg`).

use std::collections::HashSet;

/// Longest person folder name, in characters.
pub const MAX_DIR_CHARS: usize = 80;
/// Longest file stem, in characters (NTFS allows 255 UTF-16 units per name).
pub const MAX_STEM_CHARS: usize = 150;
const MAX_EXT_CHARS: usize = 16;

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

fn is_illegal(c: char) -> bool {
    c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
}

/// Replaces illegal characters, collapses whitespace runs, and trims spaces
/// and dots from both ends (Windows silently drops trailing ones, which would
/// make two distinct names collide on disk).
fn clean(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut previous_space = false;
    for c in raw.chars() {
        if c.is_whitespace() {
            if !previous_space {
                out.push(' ');
            }
            previous_space = true;
        } else {
            out.push(if is_illegal(c) { '_' } else { c });
            previous_space = false;
        }
    }
    out.trim_matches(|c| c == ' ' || c == '.').to_owned()
}

fn truncate_chars(text: &str, max: usize) -> String {
    let cut: String = text.chars().take(max).collect();
    cut.trim_end_matches([' ', '.']).to_owned()
}

fn is_reserved(stem: &str) -> bool {
    // Reserved with or without an extension: "con", "CON.txt".
    let base = stem.split('.').next().unwrap_or(stem).trim_end();
    RESERVED.iter().any(|r| r.eq_ignore_ascii_case(base))
}

fn defuse_reserved(stem: String) -> String {
    if is_reserved(&stem) {
        format!("_{stem}")
    } else {
        stem
    }
}

/// A folder name for a person: legal on Windows, at most [`MAX_DIR_CHARS`]
/// characters, never reserved. Empty input (or input that is only illegal
/// characters and dots) yields `fallback`.
pub fn sanitize_dir_name(raw: &str, fallback: &str) -> String {
    let cleaned = truncate_chars(&clean(raw), MAX_DIR_CHARS);
    if cleaned.is_empty() || cleaned.chars().all(|c| c == '_') {
        return defuse_reserved(fallback.to_owned());
    }
    defuse_reserved(cleaned)
}

/// A file name that keeps its extension: legal on Windows, stem at most
/// [`MAX_STEM_CHARS`] characters, never reserved. `fallback` replaces an
/// empty stem.
pub fn sanitize_file_name(raw: &str, fallback: &str) -> String {
    let cleaned = clean(raw);
    let (stem, ext) = match cleaned.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem.to_owned(), Some(ext.to_owned())),
        _ => (cleaned, None),
    };
    let mut stem = truncate_chars(&stem, MAX_STEM_CHARS);
    if stem.is_empty() {
        stem = fallback.to_owned();
    }
    let stem = defuse_reserved(stem);
    match ext {
        Some(ext) if !ext.is_empty() => {
            let ext: String = ext.chars().take(MAX_EXT_CHARS).collect();
            format!("{stem}.{ext}")
        }
        _ => stem,
    }
}

/// Names already taken in one folder. Windows is case-insensitive, so
/// `A.jpg` and `a.JPG` collide.
#[derive(Debug, Default)]
pub struct NameSet {
    taken: HashSet<String>,
}

impl NameSet {
    /// An empty folder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Claims `name`, or the first free `stem (2).ext`, `stem (3).ext`, ...
    /// The result depends only on the order of calls, never on the disk.
    pub fn claim(&mut self, name: &str) -> String {
        if self.taken.insert(name.to_lowercase()) {
            return name.to_owned();
        }
        let (stem, ext) = match name.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() => (stem, Some(ext)),
            _ => (name, None),
        };
        for n in 2u32.. {
            let candidate = match ext {
                Some(ext) => format!("{stem} ({n}).{ext}"),
                None => format!("{stem} ({n})"),
            };
            if self.taken.insert(candidate.to_lowercase()) {
                return candidate;
            }
        }
        unreachable!("u32 range exhausted")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dir_names_are_sanitized() {
        let cases = [
            ("Ana Perez", "Ana Perez"),
            ("  Ana   Perez  ", "Ana Perez"),
            ("Ana/Perez", "Ana_Perez"),
            (r#"a<b>c:d"e/f\g|h?i*j"#, "a_b_c_d_e_f_g_h_i_j"),
            ("Ana.", "Ana"),
            ("Ana. . ", "Ana"),
            ("...", "Person"),
            ("", "Person"),
            ("???", "Person"),
            ("tab\there", "tab here"),
            ("nul\u{0}byte", "nul_byte"),
            ("José Ñandú", "José Ñandú"),
            ("CON", "_CON"),
            ("con", "_con"),
            ("Nul.txt", "_Nul.txt"),
            ("COM1", "_COM1"),
            ("lpt9", "_lpt9"),
            ("COM0", "COM0"),
            ("CONSOLE", "CONSOLE"),
            ("Ana CON", "Ana CON"),
        ];
        for (raw, expected) in cases {
            assert_eq!(sanitize_dir_name(raw, "Person"), expected, "input {raw:?}");
        }
    }

    #[test]
    fn a_reserved_fallback_is_defused_too() {
        assert_eq!(sanitize_dir_name("", "CON"), "_CON");
    }

    #[test]
    fn dir_names_are_truncated_without_leaving_trailing_dots_or_spaces() {
        let long = "x".repeat(200);
        assert_eq!(
            sanitize_dir_name(&long, "Person").chars().count(),
            MAX_DIR_CHARS
        );
        let awkward = format!("{}. . .tail", "y".repeat(MAX_DIR_CHARS - 1));
        let out = sanitize_dir_name(&awkward, "Person");
        assert_eq!(out, "y".repeat(MAX_DIR_CHARS - 1));
        let multibyte = "ñ".repeat(200);
        assert_eq!(
            sanitize_dir_name(&multibyte, "Person").chars().count(),
            MAX_DIR_CHARS
        );
    }

    #[test]
    fn file_names_keep_their_extension() {
        let cases = [
            ("IMG_0001.JPG", "IMG_0001.JPG"),
            ("a:b.jpg", "a_b.jpg"),
            ("photo.", "photo"),
            (".jpg", "jpg"),
            (".hidden.jpg", "hidden.jpg"),
            ("con.jpg", "_con.jpg"),
            ("archive.tar.gz", "archive.tar.gz"),
            ("noext", "noext"),
            ("", "photo"),
            ("  .  ", "photo"),
            ("aux", "_aux"),
        ];
        for (raw, expected) in cases {
            assert_eq!(sanitize_file_name(raw, "photo"), expected, "input {raw:?}");
        }
    }

    #[test]
    fn long_file_stems_are_cut_but_the_extension_survives() {
        let name = format!("{}.jpg", "z".repeat(400));
        let out = sanitize_file_name(&name, "photo");
        assert!(out.ends_with(".jpg"));
        assert_eq!(out.chars().count(), MAX_STEM_CHARS + 4);
    }

    #[test]
    fn collisions_get_numbered_in_call_order() {
        let mut set = NameSet::new();
        assert_eq!(set.claim("a.jpg"), "a.jpg");
        assert_eq!(set.claim("a.jpg"), "a (2).jpg");
        assert_eq!(set.claim("a.jpg"), "a (3).jpg");
        assert_eq!(set.claim("b.jpg"), "b.jpg");
    }

    #[test]
    fn collisions_ignore_case() {
        let mut set = NameSet::new();
        assert_eq!(set.claim("IMG.JPG"), "IMG.JPG");
        assert_eq!(set.claim("img.jpg"), "img (2).jpg");
    }

    #[test]
    fn a_numbered_name_that_is_already_taken_is_skipped() {
        let mut set = NameSet::new();
        assert_eq!(set.claim("a (2).jpg"), "a (2).jpg");
        assert_eq!(set.claim("a.jpg"), "a.jpg");
        assert_eq!(set.claim("a.jpg"), "a (3).jpg");
        assert_eq!(set.claim("a (2).jpg"), "a (2) (2).jpg");
    }

    #[test]
    fn names_without_extension_are_numbered_too() {
        let mut set = NameSet::new();
        assert_eq!(set.claim("Ana"), "Ana");
        assert_eq!(set.claim("ana"), "ana (2)");
    }
}
