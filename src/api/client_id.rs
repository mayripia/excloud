use std::sync::{LazyLock, RwLock};
use std::time::{Duration, Instant};

use regex::Regex;
use url::Url;

use crate::config::{ClientIdCache, unix_now};
use crate::net::Network;

const FALLBACK_CLIENT_ID: &str = "wxLlZcas4jKNLlZmdZi1Ujsn5eqAoikV";
const FALLBACK_APP_VERSION: &str = "1790934937";

static CLIENT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"client_id\s*[:=]\s*["']?([0-9a-zA-Z]{32})"#).expect("client id regex")
});
static SCRIPT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)<script[^>]+src=["']([^"']+)["']"#).expect("script regex")
});

#[derive(Clone, Debug)]
pub struct CachedClientId {
    pub value: String,
    pub app_version: Option<String>,
    pub fetched_at: u64,
}

pub struct ClientIdManager {
    cache: RwLock<Option<CachedClientId>>,
    fetched: RwLock<Option<Instant>>,
}

impl ClientIdManager {
    pub fn new(initial: Option<ClientIdCache>) -> Self {
        Self {
            cache: RwLock::new(initial.map(|c| CachedClientId {
                value: c.value,
                app_version: c.app_version,
                fetched_at: c.fetched_at,
            })),
            fetched: RwLock::new(None),
        }
    }

    pub fn snapshot(&self) -> Option<ClientIdCache> {
        self.cache.read().ok().and_then(|c| {
            c.as_ref().map(|c| ClientIdCache {
                value: c.value.clone(),
                fetched_at: c.fetched_at,
                app_version: c.app_version.clone(),
            })
        })
    }

    pub async fn get(&self, net: &Network) -> (String, Option<String>) {
        if let Ok(cache) = self.cache.read()
            && let Some(cached) = cache.as_ref()
            && unix_now().saturating_sub(cached.fetched_at) < 24 * 3600
        {
            return (cached.value.clone(), cached.app_version.clone());
        }
        if let Ok(fetched) = self.fetched.read()
            && let Some(at) = *fetched
            && at.elapsed() < Duration::from_secs(20)
        {
            if let Ok(cache) = self.cache.read()
                && let Some(cached) = cache.as_ref()
            {
                return (cached.value.clone(), cached.app_version.clone());
            }
        }
        *self.fetched.write().expect("client id lock") = Some(Instant::now());

        match scrape(net).await {
            Ok((value, app_version)) => {
                let cached = CachedClientId {
                    value: value.clone(),
                    app_version: app_version.clone(),
                    fetched_at: unix_now(),
                };
                *self.cache.write().expect("client id lock") = Some(cached);
                (value, app_version)
            }
            Err(err) => {
                tracing::warn!("client_id scrape failed: {err}");
                let existing = self
                    .cache
                    .read()
                    .ok()
                    .and_then(|c| c.as_ref().map(|c| (c.value.clone(), c.app_version.clone())));
                existing.unwrap_or_else(|| {
                    (
                        FALLBACK_CLIENT_ID.to_string(),
                        Some(FALLBACK_APP_VERSION.to_string()),
                    )
                })
            }
        }
    }

    pub fn current(&self) -> Option<(String, Option<String>)> {
        self.cache
            .read()
            .ok()
            .and_then(|c| c.as_ref().map(|c| (c.value.clone(), c.app_version.clone())))
    }
}

async fn scrape(net: &Network) -> anyhow::Result<(String, Option<String>)> {
    let versions_url = Url::parse("https://soundcloud.com/versions.json")?;
    let app_version = match net.direct.get(versions_url).send().await {
        Ok(response) => match response.json::<serde_json::Value>().await {
            Ok(value) => value.get("app").and_then(|a| {
                a.as_str()
                    .map(str::to_string)
                    .or_else(|| a.as_u64().map(|n| n.to_string()))
            }),
            Err(_) => None,
        },
        Err(_) => None,
    };

    let home = Url::parse("https://soundcloud.com/")?;
    let html = net
        .direct
        .get(home.clone())
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;

    let mut scripts = Vec::new();
    for caps in SCRIPT_RE.captures_iter(&html) {
        if let Ok(url) = home.join(&caps[1])
            && (url.host_str().unwrap_or_default().contains("sndcdn.com")
                || url.host_str().unwrap_or_default().contains("soundcloud.com"))
        {
            scripts.push(url);
        }
        if scripts.len() >= 24 {
            break;
        }
    }

    for script in scripts {
        let Ok(response) = net.direct.get(script).send().await else {
            continue;
        };
        let Ok(text) = response.text().await else {
            continue;
        };
        if let Some(caps) = CLIENT_RE.captures(&text)
            && let Some(value) = caps.get(1)
        {
            return Ok((value.as_str().to_string(), app_version));
        }
    }
    anyhow::bail!("client_id not found in JS assets")
}
