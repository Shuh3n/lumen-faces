//! Diagnostics bundle ("copy logs" in Settings): a small zip the user can send
//! to support. Privacy by construction (PLAN section 9): it holds counts,
//! versions, the engine in use and the last error reasons, and never person
//! names, absolute paths, embeddings or images. Photos appear only as a
//! 12-hex-digit prefix of their content hash.

use std::fmt::Write as _;
use std::fs;
use std::time::SystemTime;

use lumen_core::content_key::ContentKey;
use lumen_core::ports::{ProjectStore, StoreError};

use crate::error::db;
use crate::project::Project;
use crate::{backup, queries as q, schema};

/// How many recent error reasons the bundle lists.
const MAX_ERRORS: usize = 50;
/// Longest error reason kept, in characters.
const MAX_REASON_CHARS: usize = 200;

/// What only the host knows.
#[derive(Clone, Debug, Default)]
pub struct DiagnosticsInput {
    /// Application version.
    pub app_version: String,
    /// Operating system description (for example `Windows 11 10.0.26300`).
    pub os: String,
    /// The engine target in use (`DirectML`, `CPU`, ...).
    pub engine_target: String,
    /// Why the engine fell back (device lost, ...), if it did.
    pub engine_fallback_reason: Option<String>,
    /// Model identifiers and versions in use.
    pub model_versions: Vec<String>,
}

/// Everything that must never appear in the bundle, collected from the project.
struct Secrets {
    paths: Vec<String>,
    names: Vec<String>,
}

fn collect_secrets(project: &Project) -> Result<Secrets, StoreError> {
    let mut paths = vec![project.dir().to_string_lossy().into_owned()];
    for root in project.store().roots()? {
        paths.push(root.path.to_string_lossy().into_owned());
        if !root.label.is_empty() {
            paths.push(root.label);
        }
    }
    let mut names = Vec::new();
    for person in project.store().people()? {
        names.push(person.name);
        names.extend(person.group);
    }
    // Both slash styles, longest first so a root is replaced before its parent.
    let mut with_variants = Vec::new();
    for p in paths {
        with_variants.push(p.replace('/', "\\"));
        with_variants.push(p.replace('\\', "/"));
        with_variants.push(p);
    }
    with_variants.retain(|p| p.chars().count() >= 3);
    with_variants.sort_by_key(|p| std::cmp::Reverse(p.len()));
    with_variants.dedup();
    names.retain(|n| n.trim().chars().count() >= 2);
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    Ok(Secrets {
        paths: with_variants,
        names,
    })
}

fn eq_ci(a: char, b: char) -> bool {
    a == b || a.to_lowercase().eq(b.to_lowercase())
}

/// Case-insensitive replacement; with `whole_word` a match must not touch
/// letters or digits on either side.
fn replace_ci(hay: &str, needle: &str, with: &str, whole_word: bool) -> String {
    let h: Vec<char> = hay.chars().collect();
    let n: Vec<char> = needle.chars().collect();
    if n.is_empty() {
        return hay.to_owned();
    }
    let mut out = String::with_capacity(hay.len());
    let mut i = 0;
    while i < h.len() {
        let fits = i + n.len() <= h.len() && (0..n.len()).all(|k| eq_ci(h[i + k], n[k]));
        let bounded = fits
            && (!whole_word
                || ((i == 0 || !h[i - 1].is_alphanumeric())
                    && (i + n.len() == h.len() || !h[i + n.len()].is_alphanumeric())));
        if bounded {
            out.push_str(with);
            i += n.len();
        } else {
            out.push(h[i]);
            i += 1;
        }
    }
    out
}

fn trim_token(token: &str) -> &str {
    token.trim_matches(|c: char| "\"'()[]<>,;:".contains(c))
}

fn ends_with_extension(token: &str) -> bool {
    let t = trim_token(token);
    t.rsplit_once('.').is_some_and(|(stem, ext)| {
        !stem.is_empty()
            && (1..=5).contains(&ext.len())
            && ext.chars().all(|c| c.is_ascii_alphanumeric())
    })
}

fn starts_absolute_path(token: &str) -> bool {
    let t = trim_token(token);
    let b = t.as_bytes();
    (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
        || t.starts_with("\\\\")
        || (t.starts_with('/') && t.len() > 1)
}

fn looks_like_path(token: &str) -> bool {
    let t = trim_token(token);
    if t.contains('\\') || starts_absolute_path(t) {
        return true;
    }
    t.contains('/') && (t.matches('/').count() >= 2 || ends_with_extension(t))
}

/// Replaces path-like tokens (including absolute paths with spaces), the
/// project's own paths and every person or group name.
fn sanitize(text: &str, secrets: &Secrets) -> String {
    let mut text = text.to_owned();
    for path in &secrets.paths {
        text = replace_ci(&text, path, "<path>", false);
    }
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut out: Vec<&str> = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        let token = tokens[i];
        if starts_absolute_path(token) && !ends_with_extension(token) {
            // A path with spaces: swallow words up to the file name.
            let end = (i + 1..tokens.len().min(i + 11)).find(|&j| ends_with_extension(tokens[j]));
            out.push("<path>");
            i = end.map_or(i + 1, |j| j + 1);
        } else if looks_like_path(token) {
            out.push("<path>");
            i += 1;
        } else {
            out.push(token);
            i += 1;
        }
    }
    let mut text = out.join(" ");
    for name in &secrets.names {
        text = replace_ci(&text, name, "<name>", true);
    }
    if text.chars().count() > MAX_REASON_CHARS {
        text = text.chars().take(MAX_REASON_CHARS).collect::<String>() + "...";
    }
    text
}

fn photo_ref(key_blob: &[u8]) -> String {
    <[u8; 32]>::try_from(key_blob).map_or_else(
        |_| "unknown".to_owned(),
        |bytes| {
            let hex = ContentKey::from_bytes(bytes).to_string();
            hex.chars().take(12).collect()
        },
    )
}

/// Builds the plain-text report. Exposed so hosts can show it before zipping.
pub fn diagnostics_text(project: &Project, input: &DiagnosticsInput) -> Result<String, StoreError> {
    let store = project.store();
    let secrets = collect_secrets(project)?;
    let clean = |s: &str| sanitize(s, &secrets);
    let mut out = String::new();
    let w = &mut out;
    let line = |w: &mut String, args: std::fmt::Arguments<'_>| {
        let _ = w.write_fmt(args);
        w.push('\n');
    };

    line(w, format_args!("Lumen Faces diagnostics"));
    line(w, format_args!("app_version={}", clean(&input.app_version)));
    line(w, format_args!("os={}", clean(&input.os)));
    line(w, format_args!("engine={}", clean(&input.engine_target)));
    line(
        w,
        format_args!(
            "engine_fallback_reason={}",
            input
                .engine_fallback_reason
                .as_deref()
                .map_or_else(|| "none".to_owned(), &clean)
        ),
    );
    let models: Vec<String> = input.model_versions.iter().map(|m| clean(m)).collect();
    line(w, format_args!("model_versions={}", models.join(",")));
    line(
        w,
        format_args!(
            "active_model={}",
            store
                .active_model()?
                .map_or_else(|| "none".to_owned(), |m| clean(&m))
        ),
    );

    let (schema_version, quick_check) = store.read(|conn| {
        let version = schema::user_version(conn)?;
        let verdict: String = conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .map_err(db("quick_check"))?;
        Ok((version, verdict))
    })?;
    line(w, format_args!("schema_version={schema_version}"));
    line(w, format_args!("quick_check={}", clean(&quick_check)));
    let db_bytes = fs::metadata(project.dir().join("project.db")).map_or(0, |m| m.len());
    line(w, format_args!("database_bytes={db_bytes}"));
    line(
        w,
        format_args!(
            "recovered_from_backup={}",
            if project.recovery().is_some() {
                "yes"
            } else {
                "no"
            }
        ),
    );

    let c = store.counts()?;
    line(
        w,
        format_args!(
            "photos pending={} processing={} done={} failed={} missing={} unsupported={}",
            c.pending, c.processing, c.done, c.failed, c.missing, c.unsupported
        ),
    );
    let d = store.decision_counts()?;
    line(
        w,
        format_args!(
            "decisions auto={} review={} unknown={} manual={} rejected={}",
            d.auto, d.review, d.unknown, d.manual, d.rejected
        ),
    );
    let (faces, samples) = store.read(|conn| {
        let n = |sql| {
            conn.query_row(sql, [], |r| r.get::<_, i64>(0))
                .map_err(db("count rows"))
        };
        Ok((n(q::FACES_COUNT)?, n(q::SAMPLES_COUNT)?))
    })?;
    line(
        w,
        format_args!(
            "people={} faces={faces} enrollment_samples={samples}",
            store.people()?.len()
        ),
    );
    let roots = store.roots()?;
    let reachable = roots.iter().filter(|r| r.path.is_dir()).count();
    line(
        w,
        format_args!("roots total={} reachable={reachable}", roots.len()),
    );
    let exports = store.read(|conn| {
        let mut stmt = conn
            .prepare(q::EXPORT_ITEM_STATUS_COUNTS)
            .map_err(db("count export items"))?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
            .map_err(db("count export items"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db("read export counts"))?;
        Ok(rows)
    })?;
    let exports: Vec<String> = exports.iter().map(|(s, n)| format!("{s}={n}")).collect();
    line(w, format_args!("export_items {}", exports.join(" ")));

    let backups = backup::list_rotating(&project.dir().join("backups"))?;
    let newest_age = backups
        .last()
        .and_then(|p| fs::metadata(p).ok())
        .and_then(|m| m.modified().ok())
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .map_or_else(|| "n/a".to_owned(), |d| d.as_secs().to_string());
    line(
        w,
        format_args!(
            "backups count={} newest_age_secs={newest_age}",
            backups.len()
        ),
    );

    let errors = store.read(|conn| {
        let mut stmt = conn.prepare(q::RECENT_ERRORS).map_err(db("read errors"))?;
        let rows = stmt
            .query_map([MAX_ERRORS as i64], |r| {
                Ok((
                    r.get::<_, Vec<u8>>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            })
            .map_err(db("read errors"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db("read error rows"))?;
        Ok(rows)
    })?;
    line(
        w,
        format_args!("recent_errors (newest first, max {MAX_ERRORS}):"),
    );
    for (key, status, attempts, reason, at) in errors {
        line(
            w,
            format_args!(
                "  photo={} status={status} attempts={attempts} at={at} reason={}",
                photo_ref(&key),
                clean(&reason)
            ),
        );
    }
    Ok(out)
}

fn push_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn push_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// A zip archive with the files stored uncompressed (the bundle is tiny, and
/// uncompressed bytes can be audited with any tool).
fn zip_stored(files: &[(&str, &[u8])]) -> Vec<u8> {
    const DOS_DATE_1980_01_01: u16 = 0x0021;
    const UTF8_NAMES: u16 = 0x0800;
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let offset = u32::try_from(out.len()).unwrap_or(u32::MAX);
        let crc = crc32fast::hash(data);
        let size = u32::try_from(data.len()).unwrap_or(u32::MAX);
        let name_len = u16::try_from(name.len()).unwrap_or(u16::MAX);

        push_u32(&mut out, 0x0403_4b50);
        push_u16(&mut out, 20);
        push_u16(&mut out, UTF8_NAMES);
        push_u16(&mut out, 0); // stored
        push_u16(&mut out, 0);
        push_u16(&mut out, DOS_DATE_1980_01_01);
        push_u32(&mut out, crc);
        push_u32(&mut out, size);
        push_u32(&mut out, size);
        push_u16(&mut out, name_len);
        push_u16(&mut out, 0);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        push_u32(&mut central, 0x0201_4b50);
        push_u16(&mut central, 20);
        push_u16(&mut central, 20);
        push_u16(&mut central, UTF8_NAMES);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u16(&mut central, DOS_DATE_1980_01_01);
        push_u32(&mut central, crc);
        push_u32(&mut central, size);
        push_u32(&mut central, size);
        push_u16(&mut central, name_len);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u32(&mut central, 0);
        push_u32(&mut central, offset);
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = u32::try_from(out.len()).unwrap_or(u32::MAX);
    let cd_size = u32::try_from(central.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&central);
    let entries = u16::try_from(files.len()).unwrap_or(u16::MAX);
    push_u32(&mut out, 0x0605_4b50);
    push_u16(&mut out, 0);
    push_u16(&mut out, 0);
    push_u16(&mut out, entries);
    push_u16(&mut out, entries);
    push_u32(&mut out, cd_size);
    push_u32(&mut out, cd_offset);
    push_u16(&mut out, 0);
    out
}

/// The diagnostics bundle as zip bytes (`diagnostics.txt`, stored uncompressed).
pub fn build_diagnostics(
    project: &Project,
    input: &DiagnosticsInput,
) -> Result<Vec<u8>, StoreError> {
    let text = diagnostics_text(project, input)?;
    Ok(zip_stored(&[("diagnostics.txt", text.as_bytes())]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secrets() -> Secrets {
        Secrets {
            paths: vec!["D:\\Camp 2026".into()],
            names: vec!["Ana Pérez".into(), "Bo".into()],
        }
    }

    #[test]
    fn paths_with_and_without_spaces_are_replaced() {
        let s = secrets();
        for raw in [
            "cannot read C:\\Users\\Someone\\Pictures\\a.jpg: access denied",
            "cannot read C:\\My Camp Photos\\day 1\\a.jpg: access denied",
            "open D:\\Camp 2026\\day1\\x.jpg failed",
            "failed on /home/user/x.jpg now",
            "stat \\\\nas\\share\\x.png ok",
        ] {
            let out = sanitize(raw, &s);
            for leak in ["Someone", "Camp", "day", "home", "nas", "share", "Pictures"] {
                assert!(!out.contains(leak), "{raw:?} -> {out:?} leaks {leak}");
            }
            assert!(out.contains("<path>"), "{out}");
        }
    }

    #[test]
    fn ordinary_error_text_survives() {
        let s = secrets();
        for text in [
            "corrupt file: not a valid JPEG/PNG file",
            "unsupported format: HEIC/HEIF",
            "timed out",
            "engine error: device removed",
        ] {
            assert_eq!(sanitize(text, &s), text);
        }
    }

    #[test]
    fn names_are_removed_case_insensitively_on_word_boundaries() {
        let s = secrets();
        assert_eq!(
            sanitize("no face for ana PÉREZ in frame", &s),
            "no face for <name> in frame"
        );
        assert_eq!(sanitize("Bo failed", &s), "<name> failed");
        assert_eq!(
            sanitize("lobo robot", &s),
            "lobo robot",
            "inside words stays"
        );
    }

    #[test]
    fn long_reasons_are_truncated() {
        let long = "x".repeat(1000);
        assert!(sanitize(&long, &secrets()).chars().count() <= MAX_REASON_CHARS + 3);
    }

    #[test]
    fn the_stored_zip_is_readable_and_keeps_the_bytes() {
        let zip = zip_stored(&[("a.txt", b"hello"), ("b/c.txt", b"world")]);
        let mut archive =
            zip::ZipArchive::new(std::io::Cursor::new(zip)).expect("valid zip archive");
        assert_eq!(archive.len(), 2);
        let mut text = String::new();
        std::io::Read::read_to_string(&mut archive.by_name("b/c.txt").expect("entry"), &mut text)
            .expect("read");
        assert_eq!(text, "world");
    }
}
