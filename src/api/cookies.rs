use std::sync::LazyLock;

use regex::Regex;

static COOKIE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(oauth_refresh_token|oauth_token)\s*=\s*([^;\s\r\n]+)").expect("cookie regex")
});

#[derive(Clone, Debug, Default)]
pub struct ImportedCookies {
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
}

impl ImportedCookies {
    pub fn parse(text: &str) -> Self {
        let mut out = Self::default();
        for caps in COOKIE_RE.captures_iter(text) {
            let name = caps[1].to_ascii_lowercase();
            let value = clean_value(&caps[2]);
            if name == "oauth_token" {
                out.access_token = Some(value);
            } else {
                out.refresh_token = Some(value);
            }
        }
        if out.access_token.is_none()
            && let Some(token) = text.trim().strip_prefix("OAuth ")
            && token.starts_with("eyJ")
        {
            out.access_token = Some(token.trim().to_string());
        }
        out
    }

    pub fn is_complete(&self) -> bool {
        self.access_token.is_some() && self.refresh_token.is_some()
    }
}

fn clean_value(value: &str) -> String {
    let value = value.trim().trim_matches('"').trim();
    value
        .strip_prefix("OAuth%20")
        .or_else(|| value.strip_prefix("OAuth+"))
        .or_else(|| value.strip_prefix("OAuth "))
        .unwrap_or(value)
        .to_string()
}
