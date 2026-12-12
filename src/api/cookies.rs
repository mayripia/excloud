use std::sync::LazyLock;

use regex::Regex;

// DevTools/extension JSON export: {"name":"oauth_token", ..., "value":"..."}
static JSON_PAIR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?is)"name"\s*:\s*"(oauth_token|oauth_refresh_token)"\s*,[\s\S]{0,300}?"value"\s*:\s*"([^"]*)""#,
    )
    .expect("json pair regex")
});

// Plain JSON object: {"oauth_token":"..."}
static JSON_MAP_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)"(oauth_token|oauth_refresh_token)"\s*:\s*"([^"]*)""#)
        .expect("json map regex")
});

// document.cookie / HTTP header: oauth_token=...; oauth_refresh_token=...
static COOKIE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(oauth_refresh_token|oauth_token)\s*=\s*([^;\s\r\n]+)").expect("cookie regex")
});

// Loose dump: oauth_token: ...
static COLON_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)(oauth_refresh_token|oauth_token)\s*:\s*"?([^\s,;}\]"]+)"#)
        .expect("colon regex")
});

#[derive(Clone, Debug, Default)]
pub struct ImportedCookies {
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
}

impl ImportedCookies {
    /// Understands everything a user may paste: a JSON cookie export, a plain
    /// JSON object, a `document.cookie` string, `name: value` dumps or a bare
    /// token. Values are percent-decoded and unquoted on the way out.
    pub fn parse(text: &str) -> Self {
        let mut out = Self::default();
        for re in [&*JSON_PAIR_RE, &*JSON_MAP_RE, &*COOKIE_RE, &*COLON_RE] {
            for caps in re.captures_iter(text) {
                let name = caps[1].to_ascii_lowercase();
                let value = clean_value(&caps[2]);
                if value.is_empty() {
                    continue;
                }
                if name == "oauth_token" {
                    if out.access_token.is_none() {
                        out.access_token = Some(value);
                    }
                } else if out.refresh_token.is_none() {
                    out.refresh_token = Some(value);
                }
            }
            if out.access_token.is_some() && out.refresh_token.is_some() {
                break;
            }
        }
        if out.access_token.is_none() {
            let bare = clean_value(text.trim());
            if !bare.is_empty()
                && !bare.chars().any(char::is_whitespace)
                && (bare.starts_with("2-") || bare.starts_with("eyJ"))
            {
                out.access_token = Some(bare);
            }
        }
        out
    }

    pub fn is_complete(&self) -> bool {
        self.access_token.is_some() && self.refresh_token.is_some()
    }
}

/// A loose sanity check used for the green check in the connect form: long
/// enough, no spaces, only token-safe characters.
pub fn plausible(token: &str) -> bool {
    let t = token.trim();
    t.len() >= 20
        && !t.chars().any(char::is_whitespace)
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~' | '+' | '/' | '='))
}

fn clean_value(value: &str) -> String {
    let mut value = value.trim().trim_matches('"').trim();
    for prefix in ["OAuth%20", "OAuth+", "OAuth "] {
        if let Some(rest) = value.strip_prefix(prefix) {
            value = rest.trim();
            break;
        }
    }
    let decoded = percent_decode(value);
    decoded.trim().trim_matches('"').trim().to_string()
}

fn percent_decode(value: &str) -> String {
    if !value.contains('%') {
        return value.to_string();
    }
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| (b as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((hi * 16 + lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cookie_header() {
        let c = ImportedCookies::parse("oauth_token=2-123-456-abc; oauth_refresh_token=2-123-456-def;");
        assert_eq!(c.access_token.as_deref(), Some("2-123-456-abc"));
        assert_eq!(c.refresh_token.as_deref(), Some("2-123-456-def"));
    }

    #[test]
    fn parses_devtools_json_export() {
        let text = r#"[
            {"domain": ".soundcloud.com", "name": "oauth_token", "path": "/", "value": "2-111-222-aaa"},
            {"domain": ".soundcloud.com", "name": "oauth_refresh_token", "path": "/", "value": "2-333-444-bbb"}
        ]"#;
        let c = ImportedCookies::parse(text);
        assert_eq!(c.access_token.as_deref(), Some("2-111-222-aaa"));
        assert_eq!(c.refresh_token.as_deref(), Some("2-333-444-bbb"));
    }

    #[test]
    fn parses_json_map_and_quoted_values() {
        let c = ImportedCookies::parse(r#"{"oauth_refresh_token":"2-333-444-bbb","oauth_token":"2-111-222-aaa"}"#);
        assert_eq!(c.access_token.as_deref(), Some("2-111-222-aaa"));
        assert_eq!(c.refresh_token.as_deref(), Some("2-333-444-bbb"));
        let c = ImportedCookies::parse(r#"oauth_token="2-111-222-aaa";"#);
        assert_eq!(c.access_token.as_deref(), Some("2-111-222-aaa"));
    }

    #[test]
    fn decodes_percent_escapes() {
        let c = ImportedCookies::parse("oauth_token=2%2D111%2D222%2Daaa");
        assert_eq!(c.access_token.as_deref(), Some("2-111-222-aaa"));
    }

    #[test]
    fn keeps_bare_token() {
        let c = ImportedCookies::parse("  2-111-222-aaa  ");
        assert_eq!(c.access_token.as_deref(), Some("2-111-222-aaa"));
    }
}
