use std::time::{SystemTime, UNIX_EPOCH};

pub fn new_id() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| "无法生成随机标识。".to_owned())?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;

    let hex = format!("{:032x}", u128::from_be_bytes(bytes));
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

pub fn valid_id(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            14 => byte == b'4',
            19 => matches!(byte, b'8' | b'9' | b'a' | b'b'),
            _ => matches!(byte, b'0'..=b'9' | b'a'..=b'f'),
        })
}

pub fn now_ms() -> i64 {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
}

/// Display text only. The native folder picker supplies the project path.
pub fn title(s: &str) -> Result<String, String> {
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 100 || s.chars().any(char::is_control) {
        return Err("项目名称须为 1 至 100 个字符，且不能包含控制字符。".into());
    }
    Ok(trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_canonical_lowercase_v4() {
        assert!(valid_id(&new_id().unwrap()));
        let id = "12345678-1234-4abc-a000-0123456789ab";
        assert!(valid_id(id));
        assert!(!valid_id(&id.to_uppercase()));
        assert!(!valid_id(&id.replace("4abc", "7abc")));
        assert!(!valid_id(&id.replace("a000", "c000")));
        assert!(!valid_id(&id.replace('-', "_")));
        assert!(!valid_id(&id[1..]));
    }

    #[test]
    fn title_counts_scalars_after_trimming_and_rejects_controls() {
        let name = "🎬".repeat(100);
        assert_eq!(title(&format!("　{name} ")).unwrap(), name);
        assert!(title(&format!("{name}甲")).is_err());
        assert!(title("　 ").is_err());
        assert!(title("甲\0乙").is_err());
        assert!(title("甲\n").is_err());
        assert_eq!(title(" A/B: 试写 ").unwrap(), "A/B: 试写");
    }
}
