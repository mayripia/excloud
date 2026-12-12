use base64::Engine;
use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
pub struct Claims {
    #[serde(default)]
    pub exp: i64,
    #[serde(default)]
    pub client_id: Option<String>,
}

pub fn decode(token: &str) -> anyhow::Result<Claims> {
    let token = normalize(token);
    let mut parts = token.split('.');
    let _header = parts.next().ok_or_else(|| anyhow::anyhow!("not a JWT"))?;
    let payload = parts.next().ok_or_else(|| anyhow::anyhow!("missing JWT payload"))?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(payload))?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub fn normalize(token: &str) -> String {
    token
        .trim()
        .trim_matches('"')
        .strip_prefix("OAuth ")
        .unwrap_or(token.trim().trim_matches('"'))
        .trim()
        .to_string()
}

pub fn expires_at(token: &str, fallback_secs: u64) -> u64 {
    match decode(token) {
        Ok(claims) if claims.exp > 0 => claims.exp as u64,
        _ => crate::config::unix_now() + fallback_secs,
    }
}
