//! Capture time of a JPEG from EXIF (`DateTimeOriginal`, then
//! `DateTimeDigitized`, then `DateTime`), as seconds since 1970 in *camera
//! local* time (EXIF has no time zone). Only used to order photos.

const TAG_EXIF_IFD: u16 = 0x8769;
const TAG_DATE_TIME_ORIGINAL: u16 = 0x9003;
const TAG_DATE_TIME_DIGITIZED: u16 = 0x9004;
const TAG_DATE_TIME: u16 = 0x0132;
const TYPE_ASCII: u16 = 2;

/// Days from 1970-01-01 to a proleptic Gregorian date.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `"YYYY:MM:DD HH:MM:SS"` to seconds since 1970; `None` for anything else
/// (including the all-zero placeholder cameras write when the clock is unset).
pub fn parse_exif_datetime(text: &[u8]) -> Option<i64> {
    let text = std::str::from_utf8(text)
        .ok()?
        .trim_end_matches('\0')
        .trim();
    let (date, time) = text.split_once(' ')?;
    let mut d = date.split(':');
    let mut t = time.split(':');
    let num = |s: Option<&str>| s?.parse::<i64>().ok();
    let (y, mo, da) = (num(d.next())?, num(d.next())?, num(d.next())?);
    let (h, mi, s) = (num(t.next())?, num(t.next())?, num(t.next())?);
    if d.next().is_some()
        || t.next().is_some()
        || !(1..=12).contains(&mo)
        || !(1..=31).contains(&da)
        || !(0..24).contains(&h)
        || !(0..60).contains(&mi)
        || !(0..61).contains(&s)
        || y < 1
    {
        return None;
    }
    Some(days_from_civil(y, mo, da) * 86_400 + h * 3600 + mi * 60 + s)
}

struct Tiff<'a> {
    data: &'a [u8],
    big: bool,
}

impl Tiff<'_> {
    fn u16(&self, at: usize) -> Option<u16> {
        let b: [u8; 2] = self.data.get(at..at + 2)?.try_into().ok()?;
        Some(if self.big {
            u16::from_be_bytes(b)
        } else {
            u16::from_le_bytes(b)
        })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let b: [u8; 4] = self.data.get(at..at + 4)?.try_into().ok()?;
        Some(if self.big {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        })
    }

    /// Entries of the IFD at `offset` as `(tag, type, count, value_field_offset)`.
    fn entries(&self, offset: usize) -> Option<Vec<(u16, u16, u32, usize)>> {
        let n = usize::from(self.u16(offset)?);
        (0..n.min(512))
            .map(|i| {
                let e = offset + 2 + i * 12;
                Some((self.u16(e)?, self.u16(e + 2)?, self.u32(e + 4)?, e + 8))
            })
            .collect()
    }

    fn ascii(&self, entry: (u16, u16, u32, usize)) -> Option<&[u8]> {
        let (_, kind, count, field) = entry;
        if kind != TYPE_ASCII {
            return None;
        }
        let count = count as usize;
        let start = if count <= 4 {
            field
        } else {
            self.u32(field)? as usize
        };
        self.data.get(start..start.checked_add(count)?)
    }
}

/// The first Exif APP1 TIFF block before the scan data.
fn exif_block(jpeg: &[u8]) -> Option<&[u8]> {
    if jpeg.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut pos = 2;
    loop {
        while *jpeg.get(pos)? == 0xFF && *jpeg.get(pos + 1)? == 0xFF {
            pos += 1;
        }
        if *jpeg.get(pos)? != 0xFF {
            return None;
        }
        let marker = *jpeg.get(pos + 1)?;
        pos += 2;
        match marker {
            0xDA | 0xD9 => return None,
            0x01 | 0xD0..=0xD8 => continue,
            _ => {}
        }
        let len = usize::from(u16::from_be_bytes([*jpeg.get(pos)?, *jpeg.get(pos + 1)?]));
        if len < 2 {
            return None;
        }
        let body = jpeg.get(pos + 2..pos + len)?;
        if marker == 0xE1 && body.starts_with(b"Exif\0\0") {
            return Some(&body[6..]);
        }
        pos += len;
    }
}

/// Capture time of a JPEG's bytes (the head of the file is enough).
pub fn capture_time(jpeg: &[u8]) -> Option<i64> {
    let block = exif_block(jpeg)?;
    let big = match block.get(..2)? {
        b"MM" => true,
        b"II" => false,
        _ => return None,
    };
    let tiff = Tiff { data: block, big };
    if tiff.u16(2)? != 42 {
        return None;
    }
    let ifd0 = tiff.entries(tiff.u32(4)? as usize)?;
    let mut candidates: Vec<&[u8]> = Vec::new();
    if let Some(ptr) = ifd0.iter().find(|e| e.0 == TAG_EXIF_IFD)
        && let Some(sub) = tiff.entries(tiff.u32(ptr.3)? as usize)
    {
        for tag in [TAG_DATE_TIME_ORIGINAL, TAG_DATE_TIME_DIGITIZED] {
            if let Some(text) = sub.iter().find(|e| e.0 == tag).and_then(|e| tiff.ascii(*e)) {
                candidates.push(text);
            }
        }
    }
    if let Some(text) = ifd0
        .iter()
        .find(|e| e.0 == TAG_DATE_TIME)
        .and_then(|e| tiff.ascii(*e))
    {
        candidates.push(text);
    }
    candidates.into_iter().find_map(parse_exif_datetime)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A JPEG head with an Exif block holding the given IFD0 `DateTime` and/or
    /// Exif-IFD `DateTimeOriginal`/`DateTimeDigitized`.
    pub(crate) fn jpeg_with_dates(
        big: bool,
        ifd0_date: Option<&str>,
        original: Option<&str>,
        digitized: Option<&str>,
    ) -> Vec<u8> {
        let w16 = |v: u16| {
            if big {
                v.to_be_bytes()
            } else {
                v.to_le_bytes()
            }
        };
        let w32 = |v: u32| {
            if big {
                v.to_be_bytes()
            } else {
                v.to_le_bytes()
            }
        };
        let ascii = |s: &str| {
            let mut v = s.as_bytes().to_vec();
            v.push(0);
            v
        };
        // Layout: header(8) | IFD0 | Exif IFD | string pool.
        let ifd0_entries = usize::from(ifd0_date.is_some()) + 1;
        let sub_dates: Vec<(u16, &str)> = [
            (TAG_DATE_TIME_ORIGINAL, original),
            (TAG_DATE_TIME_DIGITIZED, digitized),
        ]
        .into_iter()
        .filter_map(|(t, d)| d.map(|d| (t, d)))
        .collect();
        let ifd0_size = 2 + ifd0_entries * 12 + 4;
        let sub_size = 2 + sub_dates.len() * 12 + 4;
        let ifd0_off = 8usize;
        let sub_off = ifd0_off + ifd0_size;
        let pool_off = sub_off + sub_size;
        let mut pool: Vec<u8> = Vec::new();
        let mut place = |s: &str| {
            let at = pool_off + pool.len();
            pool.extend(ascii(s));
            at as u32
        };
        let mut tiff = Vec::new();
        tiff.extend(if big { b"MM" } else { b"II" });
        tiff.extend(w16(42));
        tiff.extend(w32(ifd0_off as u32));
        tiff.extend(w16(ifd0_entries as u16));
        if let Some(d) = ifd0_date {
            tiff.extend(w16(TAG_DATE_TIME));
            tiff.extend(w16(TYPE_ASCII));
            tiff.extend(w32(20));
            tiff.extend(w32(place(d)));
        }
        tiff.extend(w16(TAG_EXIF_IFD));
        tiff.extend(w16(4));
        tiff.extend(w32(1));
        tiff.extend(w32(sub_off as u32));
        tiff.extend(w32(0));
        tiff.extend(w16(sub_dates.len() as u16));
        for (tag, d) in &sub_dates {
            tiff.extend(w16(*tag));
            tiff.extend(w16(TYPE_ASCII));
            tiff.extend(w32(20));
            tiff.extend(w32(place(d)));
        }
        tiff.extend(w32(0));
        tiff.extend(&pool);

        let mut body = b"Exif\0\0".to_vec();
        body.extend(&tiff);
        let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
        out.extend(((body.len() + 2) as u16).to_be_bytes());
        out.extend(&body);
        out.extend([0xFF, 0xDA, 0x00, 0x02, 0xFF, 0xD9]);
        out
    }

    #[test]
    fn parses_exif_datetimes() {
        assert_eq!(parse_exif_datetime(b"1970:01:01 00:00:00"), Some(0));
        assert_eq!(parse_exif_datetime(b"1970:01:02 00:00:01\0"), Some(86_401));
        assert_eq!(
            parse_exif_datetime(b"2000:03:01 12:00:00"),
            Some(951_912_000)
        );
        // Leap day exists in 2024 and orders between Feb 28 and Mar 1.
        let feb28 = parse_exif_datetime(b"2024:02:28 00:00:00").unwrap();
        let feb29 = parse_exif_datetime(b"2024:02:29 00:00:00").unwrap();
        let mar1 = parse_exif_datetime(b"2024:03:01 00:00:00").unwrap();
        assert_eq!((feb29 - feb28, mar1 - feb29), (86_400, 86_400));
    }

    #[test]
    fn rejects_placeholders_and_garbage() {
        for bad in [
            &b"0000:00:00 00:00:00"[..],
            b"",
            b"yesterday",
            b"2024-02-28 10:00:00",
            b"2024:13:01 10:00:00",
            b"2024:02:28 25:00:00",
            b"2024:02:28 10:00",
        ] {
            assert_eq!(parse_exif_datetime(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn reads_the_original_date_in_both_byte_orders() {
        for big in [false, true] {
            let jpeg = jpeg_with_dates(big, None, Some("2024:07:01 09:30:00"), None);
            assert_eq!(
                capture_time(&jpeg),
                parse_exif_datetime(b"2024:07:01 09:30:00"),
                "big-endian: {big}"
            );
        }
    }

    #[test]
    fn prefers_original_then_digitized_then_plain_datetime() {
        let t = |s: &str| parse_exif_datetime(s.as_bytes());
        let all = jpeg_with_dates(
            false,
            Some("2024:01:03 00:00:00"),
            Some("2024:01:01 00:00:00"),
            Some("2024:01:02 00:00:00"),
        );
        assert_eq!(capture_time(&all), t("2024:01:01 00:00:00"));
        let no_original = jpeg_with_dates(
            false,
            Some("2024:01:03 00:00:00"),
            None,
            Some("2024:01:02 00:00:00"),
        );
        assert_eq!(capture_time(&no_original), t("2024:01:02 00:00:00"));
        let only_plain = jpeg_with_dates(false, Some("2024:01:03 00:00:00"), None, None);
        assert_eq!(capture_time(&only_plain), t("2024:01:03 00:00:00"));
        let unset = jpeg_with_dates(false, None, Some("0000:00:00 00:00:00"), None);
        assert_eq!(capture_time(&unset), None);
    }

    #[test]
    fn photos_without_exif_or_with_damaged_exif_have_no_time() {
        assert_eq!(capture_time(&[]), None);
        assert_eq!(capture_time(&[0xFF, 0xD8, 0xFF, 0xD9]), None);
        assert_eq!(capture_time(b"not a jpeg at all"), None);
        let mut cut = jpeg_with_dates(false, None, Some("2024:07:01 09:30:00"), None);
        cut.truncate(40);
        assert_eq!(capture_time(&cut), None);
    }
}
