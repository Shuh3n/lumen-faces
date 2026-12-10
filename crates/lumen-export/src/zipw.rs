//! A minimal, deterministic "stored" (no compression) zip writer, plus the
//! size math used to split archives.
//!
//! JPEGs do not compress, so entries are stored as is. Timestamps are fixed
//! (1980-01-01) so the same photos always give byte-identical archives, which
//! is what lets an interrupted export be compared with an uninterrupted one.
//! No zip64: archives and entry counts beyond the classic limits are refused.

use std::io::{self, Write};
use std::ops::Range;

const LOCAL_SIG: u32 = 0x0403_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const END_SIG: u32 = 0x0605_4b50;
/// Fixed part of a local header, a central entry and the end record.
const LOCAL_FIXED: u64 = 30;
const CENTRAL_FIXED: u64 = 46;
const END_FIXED: u64 = 22;
const FLAG_UTF8: u16 = 0x0800;
const DOS_DATE_1980_01_01: u16 = 0x0021;
/// Entries per archive without zip64.
pub const MAX_ENTRIES: usize = 60_000;

/// Bytes an entry adds to the archive: local header + data + central entry.
pub fn entry_cost(name: &str, data_len: u64) -> u64 {
    LOCAL_FIXED + CENTRAL_FIXED + 2 * name.len() as u64 + data_len
}

/// Exact size of an archive holding these `(name, data length)` entries.
pub fn archive_size<'a>(entries: impl IntoIterator<Item = (&'a str, u64)>) -> u64 {
    END_FIXED
        + entries
            .into_iter()
            .map(|(name, len)| entry_cost(name, len))
            .sum::<u64>()
}

/// Splits consecutive entries into archives of at most `max_bytes` (and at
/// most [`MAX_ENTRIES`] entries). An entry that alone exceeds the limit gets an
/// archive of its own. Never returns an empty part; no entries give no parts.
pub fn split_parts(entries: &[(String, u64)], max_bytes: Option<u64>) -> Vec<Range<usize>> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut size = END_FIXED;
    for (i, (name, len)) in entries.iter().enumerate() {
        let cost = entry_cost(name, *len);
        let count = i - start;
        let over_size = max_bytes.is_some_and(|max| size + cost > max);
        if count > 0 && (over_size || count >= MAX_ENTRIES) {
            parts.push(start..i);
            start = i;
            size = END_FIXED;
        }
        size += cost;
    }
    if start < entries.len() {
        parts.push(start..entries.len());
    }
    parts
}

struct CentralEntry {
    name: String,
    crc: u32,
    size: u32,
    offset: u32,
}

/// Writes a stored zip to `out`.
pub struct ZipWriter<W: Write> {
    out: W,
    offset: u64,
    entries: Vec<CentralEntry>,
}

fn too_big(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{what} exceeds the 4 GB zip limit; split the archive with a smaller size limit"),
    )
}

impl<W: Write> ZipWriter<W> {
    /// Starts an archive.
    pub fn new(out: W) -> Self {
        Self {
            out,
            offset: 0,
            entries: Vec::new(),
        }
    }

    fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.out.write_all(bytes)?;
        self.offset += bytes.len() as u64;
        Ok(())
    }

    /// Adds one stored file.
    pub fn add(&mut self, name: &str, data: &[u8]) -> io::Result<()> {
        let size = u32::try_from(data.len()).map_err(|_| too_big("a file"))?;
        let offset = u32::try_from(self.offset).map_err(|_| too_big("the archive"))?;
        if self.entries.len() >= MAX_ENTRIES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "too many files for one zip",
            ));
        }
        let name_len = u16::try_from(name.len())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "file name too long"))?;
        let crc = crc32fast::hash(data);

        let mut header = Vec::with_capacity(30 + name.len());
        header.extend(LOCAL_SIG.to_le_bytes());
        header.extend(20u16.to_le_bytes()); // version needed
        header.extend(FLAG_UTF8.to_le_bytes());
        header.extend(0u16.to_le_bytes()); // stored
        header.extend(0u16.to_le_bytes()); // time
        header.extend(DOS_DATE_1980_01_01.to_le_bytes());
        header.extend(crc.to_le_bytes());
        header.extend(size.to_le_bytes()); // compressed
        header.extend(size.to_le_bytes()); // uncompressed
        header.extend(name_len.to_le_bytes());
        header.extend(0u16.to_le_bytes()); // extra
        header.extend(name.as_bytes());
        self.put(&header)?;
        self.put(data)?;
        self.entries.push(CentralEntry {
            name: name.to_owned(),
            crc,
            size,
            offset,
        });
        Ok(())
    }

    /// Writes the central directory and returns the underlying writer.
    pub fn finish(mut self) -> io::Result<W> {
        let central_start = u32::try_from(self.offset).map_err(|_| too_big("the archive"))?;
        let mut central = Vec::new();
        for e in &self.entries {
            central.extend(CENTRAL_SIG.to_le_bytes());
            central.extend(20u16.to_le_bytes()); // made by
            central.extend(20u16.to_le_bytes()); // needed
            central.extend(FLAG_UTF8.to_le_bytes());
            central.extend(0u16.to_le_bytes()); // stored
            central.extend(0u16.to_le_bytes()); // time
            central.extend(DOS_DATE_1980_01_01.to_le_bytes());
            central.extend(e.crc.to_le_bytes());
            central.extend(e.size.to_le_bytes());
            central.extend(e.size.to_le_bytes());
            central.extend((e.name.len() as u16).to_le_bytes());
            central.extend(0u16.to_le_bytes()); // extra
            central.extend(0u16.to_le_bytes()); // comment
            central.extend(0u16.to_le_bytes()); // disk
            central.extend(0u16.to_le_bytes()); // internal attrs
            central.extend(0u32.to_le_bytes()); // external attrs
            central.extend(e.offset.to_le_bytes());
            central.extend(e.name.as_bytes());
        }
        let central_len = u32::try_from(central.len()).map_err(|_| too_big("the directory"))?;
        self.put(&central)?;
        let count = self.entries.len() as u16;
        let mut end = Vec::with_capacity(22);
        end.extend(END_SIG.to_le_bytes());
        end.extend(0u16.to_le_bytes());
        end.extend(0u16.to_le_bytes());
        end.extend(count.to_le_bytes());
        end.extend(count.to_le_bytes());
        end.extend(central_len.to_le_bytes());
        end.extend(central_start.to_le_bytes());
        end.extend(0u16.to_le_bytes());
        self.put(&end)?;
        self.out.flush()?;
        Ok(self.out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = ZipWriter::new(Vec::new());
        for (name, data) in files {
            w.add(name, data).expect("add");
        }
        w.finish().expect("finish")
    }

    #[test]
    fn size_math_matches_the_bytes_written() {
        let files: [(&str, &[u8]); 3] = [
            ("a.jpg", b"hello"),
            ("Ñandú (2).jpg", b""),
            ("c", &[7; 1000]),
        ];
        let zip = build(&files);
        let predicted = archive_size(files.iter().map(|(n, d)| (*n, d.len() as u64)));
        assert_eq!(zip.len() as u64, predicted);
        assert_eq!(archive_size([]), 22);
        assert_eq!(
            build(&[]).len(),
            22,
            "an empty archive is just the end record"
        );
    }

    #[test]
    fn archives_are_byte_identical_for_the_same_input() {
        let files: [(&str, &[u8]); 2] = [("a.jpg", b"x"), ("b.jpg", b"yy")];
        assert_eq!(build(&files), build(&files));
    }

    fn entries(sizes: &[u64]) -> Vec<(String, u64)> {
        sizes
            .iter()
            .enumerate()
            .map(|(i, s)| (format!("{i:03}.jpg"), *s))
            .collect()
    }

    #[test]
    fn without_a_limit_everything_goes_in_one_part() {
        assert_eq!(split_parts(&entries(&[10, 20, 30]), None), vec![0..3]);
        assert!(split_parts(&[], None).is_empty());
        assert!(split_parts(&[], Some(100)).is_empty());
    }

    #[test]
    fn parts_respect_the_limit_and_keep_the_order() {
        let e = entries(&[1000, 1000, 1000, 1000, 1000]);
        let one = entry_cost("000.jpg", 1000);
        // Room for exactly two entries per archive.
        let max = END_FIXED + 2 * one;
        let parts = split_parts(&e, Some(max));
        assert_eq!(parts, vec![0..2, 2..4, 4..5]);
        for p in &parts {
            let size = archive_size(e[p.clone()].iter().map(|(n, l)| (n.as_str(), *l)));
            assert!(size <= max, "{p:?} is {size} > {max}");
        }
        // One byte less: one entry per archive.
        assert_eq!(split_parts(&e, Some(max - 1)).len(), 5);
    }

    #[test]
    fn an_oversized_entry_gets_its_own_archive() {
        let e = entries(&[100, 5_000_000, 100, 100]);
        assert_eq!(split_parts(&e, Some(10_000)), vec![0..1, 1..2, 2..4]);
    }

    #[test]
    fn parts_cover_every_entry_exactly_once() {
        let e = entries(&(0..57).map(|i| 500 + i * 37).collect::<Vec<_>>());
        for max in [Some(2_000), Some(9_999), Some(1), None] {
            let parts = split_parts(&e, max);
            let mut next = 0;
            for p in &parts {
                assert_eq!(p.start, next);
                assert!(p.end > p.start);
                next = p.end;
            }
            assert_eq!(next, e.len());
        }
    }

    #[test]
    fn archives_are_valid_zips_readable_by_a_real_reader() {
        use std::io::Read;
        let big = vec![0xABu8; 5000];
        let zip = build(&[
            ("a.jpg", b"hello"),
            ("dir name/ñ.jpg", &big),
            ("empty", b""),
        ]);
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).expect("valid zip");
        assert_eq!(archive.len(), 3);
        let mut buf = Vec::new();
        archive
            .by_name("a.jpg")
            .unwrap()
            .read_to_end(&mut buf)
            .unwrap();
        assert_eq!(buf, b"hello");
        buf.clear();
        let mut f = archive.by_name("dir name/ñ.jpg").unwrap();
        assert_eq!(f.compression(), zip::CompressionMethod::Stored);
        f.read_to_end(&mut buf).unwrap();
        assert_eq!(buf, big);
    }
}
