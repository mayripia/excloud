use serde::{Deserialize, Serialize};

const SERVICE: &str = "SoundCloudLite";
const USER: &str = "oauth";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StoredTokens {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: u64,
    pub client_id: Option<String>,
}

fn entry() -> anyhow::Result<keyring::Entry> {
    Ok(keyring::Entry::new(SERVICE, USER)?)
}

pub fn load() -> Option<StoredTokens> {
    let entry = entry().ok()?;
    match entry.get_password() {
        Ok(text) => serde_json::from_str(&text).ok(),
        Err(keyring::Error::NoEntry) => None,
        Err(err) => {
            tracing::warn!("keyring read failed: {err}");
            None
        }
    }
}

pub fn save(tokens: &StoredTokens) -> anyhow::Result<()> {
    let text = serde_json::to_string(tokens)?;
    entry()?.set_password(&text)?;
    Ok(())
}

pub fn clear() {
    if let Ok(entry) = entry()
        && let Err(err) = entry.delete_credential()
        && !matches!(err, keyring::Error::NoEntry)
    {
        tracing::warn!("keyring delete failed: {err}");
    }
}
