//! Bound public report text. Source SHA, event IDs and checksums have their own
//! structured channels; free-form operator input is checked more conservatively.

fn absolute_locator(text: &str) -> bool {
    if text.contains('\\')
        || [
            "/home/",
            "/users/",
            "/etc/",
            "/var/",
            "/tmp/",
            "/root/",
            "/volumes/",
        ]
        .iter()
        .any(|prefix| text.contains(prefix))
    {
        return true;
    }
    for (index, _) in text.match_indices('/') {
        let before = &text[..index];
        let Some(prev) = before.chars().next_back() else {
            return true;
        };
        if prev == ':' && (before.ends_with("https:") || before.ends_with("http:")) {
            continue;
        }
        if prev.is_whitespace() || "=:([{'\"<,;：，；（【".contains(prev) {
            return true;
        }
    }
    false
}

fn private_url(text: &str) -> bool {
    text.match_indices("://").any(|(pos, _)| {
        let rest = text[pos + 3..].split_whitespace().next().unwrap_or("");
        rest.split(['/', '?', '#'])
            .next()
            .unwrap_or("")
            .contains('@')
            || rest.contains('?')
    })
}

pub(crate) fn public_text(text: &str, max_bytes: usize) -> bool {
    if text.len()>max_bytes || text.chars().any(|c| c.is_control() ||
        matches!(c, '\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{feff}')) { return false; }
    let lower = text.to_ascii_lowercase();
    if absolute_locator(&lower) || private_url(&lower) {
        return false;
    }
    if [
        "file://",
        "ssh://",
        "-----begin ",
        "authorization:",
        "bearer ",
        "github_pat_",
        "ghp_",
        "ghs_",
        "gho_",
        "ghu_",
        "ghr_",
        "sk-proj-",
        "sk-ant-",
        "xoxb-",
        "xoxp-",
    ]
    .iter()
    .any(|m| lower.contains(m))
    {
        return false;
    }
    // Detect labelled secrets after punctuation or whitespace without treating
    // an ordinary discussion of token lifetime as a submitted secret.
    for marker in [
        "password",
        "passwd",
        "passphrase",
        "token",
        "secret",
        "credential",
        "authorization",
        "private key",
        "api key",
        "api_key",
        "api-key",
        "access key",
        "access_key",
        "密码",
        "口令",
        "密钥",
        "凭据",
    ] {
        for (i, _) in lower.match_indices(marker) {
            let suffix = lower[i + marker.len()..].trim_start();
            let rest = suffix
                .strip_prefix(['"', '\''])
                .unwrap_or(suffix)
                .trim_start();
            if rest.starts_with(['=', ':', '：'])
                || rest.starts_with("is ")
                || rest.starts_with("was ")
                || rest.starts_with('为')
                || rest.starts_with('是')
            {
                return false;
            }
        }
    }
    true
}

/// Also reject unlabelled key material in declarations. Reports can still cite
/// a source hash or a command through validated evidence instead of free text.
pub(crate) fn public_declaration(text: &str, max_bytes: usize) -> bool {
    public_text(text, max_bytes)
        && !text
            .split(|c: char| !c.is_ascii_alphanumeric() && !"-_.".contains(c))
            .any(|word| {
                let digits = word.bytes().any(|b| b.is_ascii_digit());
                let letters = word.bytes().any(|b| b.is_ascii_alphabetic());
                (word.len() == 64 && word.bytes().all(|b| b.is_ascii_hexdigit()))
                    || (word.len() >= 32 && digits && letters)
                    || (word.len() >= 20 && ["AKIA", "ASIA"].iter().any(|s| word.starts_with(s)))
            })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protects_operator_text_without_losing_structured_evidence_or_relative_paths() {
        for value in [
            "note Password = placeholder",
            r#"{"password": "placeholder"}"#,
            "'token': 'placeholder'",
            "the token is placeholder",
            "凭据：占位",
            "output=/workspace/private/result",
            "路径（/custom/private）",
            "look https://user:example@example.invalid/view",
            "read https://example.invalid/link?value=placeholder",
            &"a".repeat(64),
        ] {
            assert!(!public_declaration(value, 2000));
        }
        assert!(public_declaration(
            "修复 token 过期处理，更新 dashboard/web/src 和 A–G 报告。",
            2000
        ));
        assert!(public_text(&"a".repeat(64), 100));
    }
}
