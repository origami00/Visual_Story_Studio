//! Small, deterministic ZIP32 writer for the fixed OOXML and EPUB part sets.
//! No filesystem extraction, path resolution, compression, or source filenames.
use std::collections::HashSet;

const TOO_LARGE: &str = "文档超出 ZIP32 范围，请拆成多个章节导出。";

fn u32_len(n: usize) -> Result<u32, String> {
    u32::try_from(n)
        .ok()
        .filter(|&v| v != u32::MAX)
        .ok_or_else(|| TOO_LARGE.into())
}

fn words(bytes: &mut Vec<u8>, values: &[u16]) {
    bytes.extend(values.iter().flat_map(|v| v.to_le_bytes()));
}
fn longs(bytes: &mut Vec<u8>, values: &[u32]) {
    bytes.extend(values.iter().flat_map(|v| v.to_le_bytes()));
}

pub(super) fn pack(entries: Vec<(&str, Vec<u8>)>) -> Result<Vec<u8>, String> {
    if entries.is_empty() || entries.len() >= u16::MAX as usize {
        return Err("文档部件数量不合法。".into());
    }
    let count = entries.len() as u16;
    let mut used = HashSet::new();
    let mut body = Vec::new();
    let mut central = Vec::new();
    for (name, contents) in entries {
        if !name.is_ascii()
            || name
                .bytes()
                .any(|b| b < 32 || b == 127 || b == b'\\' || b == b':')
            || name.split('/').any(|part| matches!(part, "" | "." | ".."))
            || !used.insert(name.to_ascii_lowercase())
        {
            return Err("文档内部部件名称不正确或有重复。".into());
        }
        let len = u16::try_from(name.len()).map_err(|_| TOO_LARGE)?;
        let offset = u32_len(body.len())?;
        let size = u32_len(contents.len())?;
        let crc = crc32fast::hash(&contents);
        u32_len(body.len().saturating_add(30 + name.len() + contents.len()))?;
        // Method 0, fixed DOS date 1980-01-01. EPUB requires the first mimetype
        // member to be stored without an extra field, descriptor or compression.
        longs(&mut body, &[0x04034b50]);
        words(&mut body, &[20, 0, 0, 0, 33]);
        longs(&mut body, &[crc, size, size]);
        words(&mut body, &[len, 0]);
        body.extend_from_slice(name.as_bytes());
        body.extend_from_slice(&contents);

        longs(&mut central, &[0x02014b50]);
        words(&mut central, &[20, 20, 0, 0, 0, 33]);
        longs(&mut central, &[crc, size, size]);
        words(&mut central, &[len, 0, 0, 0, 0]);
        longs(&mut central, &[0, offset]);
        central.extend_from_slice(name.as_bytes());
    }
    let offset = u32_len(body.len())?;
    let size = u32_len(central.len())?;
    u32_len(body.len().saturating_add(central.len() + 22))?;
    body.extend_from_slice(&central);
    longs(&mut body, &[0x06054b50]);
    words(&mut body, &[0, 0, count, count]);
    longs(&mut body, &[size, offset]);
    words(&mut body, &[0]);
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_offsets_and_count_are_exact() {
        let data = pack(vec![("a", b"123456789".to_vec()), ("book/b", vec![])]).unwrap();
        let word = |n: usize| u32::from_le_bytes(data[n..n + 4].try_into().unwrap());
        assert_eq!(word(14), 0xcbf43926);
        assert_eq!(word(40), 0x04034b50);
        let end = data.len() - 22;
        let directory = word(end + 16) as usize;
        assert_eq!(directory, 76);
        assert_eq!(word(directory), 0x02014b50);
        assert_eq!(word(directory + 47 + 42), 40);
        assert_eq!(word(end), 0x06054b50);
        assert_eq!(word(end + 8), 2 | 2 << 16);
        assert_eq!(directory + word(end + 12) as usize, end);
    }

    #[test]
    fn parts_are_unique_internal_paths_only() {
        for name in ["", "..", "word/../x", "/book", "a:b", "a\\b", "x//z", "a\0"] {
            assert!(pack(vec![(name, vec![])]).is_err());
        }
        assert!(pack(vec![("a", vec![]), ("A", vec![])]).is_err());
        assert!(u32_len(u32::MAX as usize).is_err());
    }
}
