use std::sync::Arc;

use reqwest::{Client, Proxy, Url};

use super::doh::DohResolver;
use crate::config::{DnsMode, NetworkSettings};

pub fn is_soundcloud_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    host == "soundcloud.com"
        || host.ends_with(".soundcloud.com")
        || host.ends_with(".sndcdn.com")
        || host.ends_with(".soundcloud.cloud")
        || host.ends_with(".scloudcdn.com")
}

pub struct Network {
    pub direct: Client,
    pub proxied: Option<Client>,
    pub doh: Option<Arc<DohResolver>>,
    pub proxy_enabled: bool,
}

impl Network {
    pub fn build(settings: &NetworkSettings) -> anyhow::Result<Arc<Self>> {
        let doh = if settings.dns_mode == DnsMode::Doh {
            Some(DohResolver::new(&settings.doh_url, settings.prefer_ipv4)?)
        } else {
            None
        };

        let mut builder = Client::builder()
            .use_native_tls()
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(30))
            .pool_idle_timeout(std::time::Duration::from_secs(90))
            .user_agent(browser_user_agent());
        if let Some(doh) = &doh {
            builder = builder.dns_resolver(Arc::clone(doh));
        }
        let direct = builder.build()?;

        let proxied = if settings.proxy_enabled && !settings.proxy_url.trim().is_empty() {
            match Proxy::all(settings.proxy_url.trim()) {
                Ok(proxy) => {
                    let mut b = Client::builder()
                        .use_native_tls()
                        .proxy(proxy)
                        .connect_timeout(std::time::Duration::from_secs(15))
                        .timeout(std::time::Duration::from_secs(45))
                        .user_agent(browser_user_agent());
                    if let Some(doh) = &doh {
                        b = b.dns_resolver(Arc::clone(doh));
                    }
                    match b.build() {
                        Ok(client) => Some(client),
                        Err(err) => {
                            tracing::warn!("proxy client build failed: {err}");
                            None
                        }
                    }
                }
                Err(err) => {
                    tracing::warn!("invalid proxy url: {err}");
                    None
                }
            }
        } else {
            None
        };

        Ok(Arc::new(Self {
            direct,
            proxied,
            doh,
            proxy_enabled: settings.proxy_enabled,
        }))
    }

    pub fn client_for(&self, url: &Url) -> &Client {
        let host = url.host_str().unwrap_or_default();
        if is_soundcloud_host(host)
            && let Some(proxied) = &self.proxied
        {
            return proxied;
        }
        &self.direct
    }

    pub fn api_client(&self) -> &Client {
        &self.direct
    }
}

pub fn browser_user_agent() -> String {
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0".into()
}
