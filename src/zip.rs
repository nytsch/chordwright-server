//! A ZIP archive without compression ("stored"), enough to download a backup
//! in one file. Songs are small text files; packing them is not worth a
//! dependency. No ZIP64: an archive over 4 GB is refused.

fn crc32(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, slot) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
            *slot = c;
        }
        t
    });
    !data.iter().fold(!0u32, |c, &b| {
        table[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8)
    })
}

/// MS-DOS time and date from `YYYYMMDD-HHMMSS` (a backup id); 1980-01-01
/// when it does not read.
pub fn dos_stamp(id: &str) -> (u16, u16) {
    let n = |r: std::ops::Range<usize>| id.get(r).and_then(|s| s.parse::<u16>().ok());
    match (n(0..4), n(4..6), n(6..8), n(9..11), n(11..13), n(13..15)) {
        (Some(y), Some(mo), Some(d), Some(h), Some(mi), Some(s)) if y >= 1980 => (
            (h << 11) | (mi << 5) | (s / 2),
            ((y - 1980) << 9) | (mo << 5) | d,
        ),
        _ => (0, (1 << 5) | 1),
    }
}

/// `files`: path inside the archive (with `/`) and content.
pub fn stored(files: &[(String, Vec<u8>)], (time, date): (u16, u16)) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let le16 = |v: &mut Vec<u8>, x: u16| v.extend_from_slice(&x.to_le_bytes());
    let le32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
    for (name, body) in files {
        let offset = u32::try_from(out.len()).ok()?;
        let size = u32::try_from(body.len()).ok()?;
        let name_len = u16::try_from(name.len()).ok()?;
        let crc = crc32(body);
        // Local file header. Flag bit 11: the name is UTF-8.
        le32(&mut out, 0x0403_4b50);
        for v in [20, 1 << 11, 0, time, date] {
            le16(&mut out, v);
        }
        for v in [crc, size, size] {
            le32(&mut out, v);
        }
        le16(&mut out, name_len);
        le16(&mut out, 0);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(body);
        // Its entry in the central directory.
        le32(&mut central, 0x0201_4b50);
        for v in [20, 20, 1 << 11, 0, time, date] {
            le16(&mut central, v);
        }
        for v in [crc, size, size] {
            le32(&mut central, v);
        }
        for v in [name_len, 0, 0, 0, 0] {
            le16(&mut central, v);
        }
        le32(&mut central, 0);
        le32(&mut central, offset);
        central.extend_from_slice(name.as_bytes());
    }
    let count = u16::try_from(files.len()).ok()?;
    let at = u32::try_from(out.len()).ok()?;
    let len = u32::try_from(central.len()).ok()?;
    out.extend_from_slice(&central);
    le32(&mut out, 0x0605_4b50);
    for v in [0, 0, count, count] {
        le16(&mut out, v);
    }
    le32(&mut out, len);
    le32(&mut out, at);
    le16(&mut out, 0);
    u32::try_from(out.len()).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_the_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn stamps_read_from_backup_ids() {
        let (t, d) = dos_stamp("20261216-153042");
        assert_eq!(d, ((2026 - 1980) << 9) | (12 << 5) | 16);
        assert_eq!(t, (15 << 11) | (30 << 5) | 21);
        assert_eq!(dos_stamp("nope"), (0, 33));
    }

    #[test]
    fn archive_has_its_directory_at_the_end() {
        let zip = stored(&[("a/b.txt".into(), b"hi".to_vec())], (0, 33)).unwrap();
        assert_eq!(&zip[..4], b"PK\x03\x04");
        let end = &zip[zip.len() - 22..];
        assert_eq!(&end[..4], b"PK\x05\x06");
        assert_eq!(u16::from_le_bytes([end[10], end[11]]), 1);
    }
}
