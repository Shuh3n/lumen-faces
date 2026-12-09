//! Content-derived photo identity: `blake3(size_le ‖ first 1 MiB ‖ last 1 MiB)`.

use std::fmt;
use std::io::{self, Read, Seek, SeekFrom};
use std::str::FromStr;

const WINDOW: u64 = 1 << 20;

/// A 32-byte content key that survives renames and moves.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ContentKey([u8; 32]);

/// Error parsing a hex content key.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("invalid content key: expected 64 hex characters")]
pub struct ParseContentKeyError;

impl ContentKey {
    /// Wraps raw key bytes (e.g. read back from storage).
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Returns the raw key bytes.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for ContentKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in self.0 {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for ContentKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ContentKey({self})")
    }
}

impl FromStr for ContentKey {
    type Err = ParseContentKeyError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.len() != 64 || !s.is_ascii() {
            return Err(ParseContentKeyError);
        }
        let mut out = [0u8; 32];
        for (i, slot) in out.iter_mut().enumerate() {
            *slot =
                u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|_| ParseContentKeyError)?;
        }
        Ok(Self(out))
    }
}

fn hash_range<R: Read>(
    reader: &mut R,
    mut remaining: u64,
    hasher: &mut blake3::Hasher,
) -> io::Result<()> {
    let mut buf = [0u8; 64 * 1024];
    while remaining > 0 {
        let want = remaining.min(buf.len() as u64) as usize;
        reader.read_exact(&mut buf[..want])?;
        hasher.update(&buf[..want]);
        remaining -= want as u64;
    }
    Ok(())
}

/// Computes the content key of a file of `file_size` bytes.
///
/// Files up to 2 MiB are hashed whole; larger files hash only the first and
/// last MiB (seeking over the middle), so it stays fast on slow drives.
pub fn compute<R: Read + Seek>(reader: &mut R, file_size: u64) -> io::Result<ContentKey> {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&file_size.to_le_bytes());
    reader.seek(SeekFrom::Start(0))?;
    if file_size <= 2 * WINDOW {
        hash_range(reader, file_size, &mut hasher)?;
    } else {
        hash_range(reader, WINDOW, &mut hasher)?;
        reader.seek(SeekFrom::Start(file_size - WINDOW))?;
        hash_range(reader, WINDOW, &mut hasher)?;
    }
    Ok(ContentKey(*hasher.finalize().as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn key_of(data: &[u8]) -> ContentKey {
        compute(&mut Cursor::new(data), data.len() as u64).expect("in-memory read")
    }

    /// Reader over a virtual file that never allocates it and counts bytes read.
    struct Virtual {
        size: u64,
        pos: u64,
        read: u64,
    }

    impl Read for Virtual {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = (buf.len() as u64).min(self.size - self.pos) as usize;
            for (i, b) in buf[..n].iter_mut().enumerate() {
                *b = ((self.pos + i as u64) % 251) as u8;
            }
            self.pos += n as u64;
            self.read += n as u64;
            Ok(n)
        }
    }

    impl Seek for Virtual {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.pos = match to {
                SeekFrom::Start(p) => p,
                SeekFrom::End(d) => (self.size as i64 + d) as u64,
                SeekFrom::Current(d) => (self.pos as i64 + d) as u64,
            };
            Ok(self.pos)
        }
    }

    #[test]
    fn same_bytes_same_key() {
        assert_eq!(key_of(b"hello world"), key_of(b"hello world"));
    }

    #[test]
    fn different_size_different_key() {
        assert_ne!(key_of(b"aaaa"), key_of(b"aaaaa"));
        assert_ne!(key_of(b""), key_of(b"\0"));
    }

    #[test]
    fn small_file_hashes_whole_content() {
        let mut a = vec![7u8; 1 << 20];
        let b = a.clone();
        a[500_000] ^= 1;
        assert_ne!(key_of(&a), key_of(&b));
    }

    #[test]
    fn large_file_ignores_middle_but_sees_edges() {
        let base = vec![3u8; 5 << 20];
        let mut mid = base.clone();
        mid[2_500_000] ^= 1;
        assert_eq!(key_of(&base), key_of(&mid));

        let mut first = base.clone();
        first[10] ^= 1;
        assert_ne!(key_of(&base), key_of(&first));

        let mut last = base.clone();
        let n = last.len();
        last[n - 10] ^= 1;
        assert_ne!(key_of(&base), key_of(&last));
    }

    #[test]
    fn large_file_reads_only_first_and_last_mib() {
        let size = 10u64 << 30;
        let mut v = Virtual {
            size,
            pos: 0,
            read: 0,
        };
        compute(&mut v, size).expect("virtual read");
        assert_eq!(v.read, 2 * WINDOW);
    }

    #[test]
    fn boundary_two_mib_is_whole_file() {
        let mut v = Virtual {
            size: 2 * WINDOW,
            pos: 0,
            read: 0,
        };
        compute(&mut v, 2 * WINDOW).expect("virtual read");
        assert_eq!(v.read, 2 * WINDOW);
    }

    #[test]
    fn hex_roundtrip() {
        let k = key_of(b"abc");
        let s = k.to_string();
        assert_eq!(s.len(), 64);
        assert_eq!(s.parse::<ContentKey>(), Ok(k));
    }

    #[test]
    fn hex_rejects_bad_input() {
        assert_eq!("zz".parse::<ContentKey>(), Err(ParseContentKeyError));
        assert_eq!(
            "g".repeat(64).parse::<ContentKey>(),
            Err(ParseContentKeyError)
        );
    }
}
