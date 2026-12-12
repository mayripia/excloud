use std::net::IpAddr;
use std::time::{Duration, Instant};

use serde::Serialize;
use url::Url;

use super::Network;
use super::routing::is_soundcloud_host;

#[derive(Clone, Debug, Serialize)]
pub struct HostReport {
    pub host: String,
    pub system_ips: Vec<IpAddr>,
    pub doh_ips: Vec<IpAddr>,
    pub status: Option<u16>,
    pub proxy: bool,
    pub ms: u128,
    pub error: Option<String>,
}

pub const HOSTS: [(&str, &str); 5] = [
    ("soundcloud.com", "https://soundcloud.com/versions.json"),
    ("api-v2.soundcloud.com", "https://api-v2.soundcloud.com/me"),
    ("secure.soundcloud.com", "https://secure.soundcloud.com/"),
    ("i1.sndcdn.com", "https://i1.sndcdn.com/"),
    (
        "playback.media-streaming.soundcloud.cloud",
        "https://playback.media-streaming.soundcloud.cloud/",
    ),
];

pub async fn diagnose(net: &Network) -> Vec<HostReport> {
    let mut reports = Vec::new();
    for (host, url) in HOSTS {
        reports.push(check_host(net, host, url).await);
    }
    reports
}

async fn check_host(net: &Network, host: &str, url: &str) -> HostReport {
    let system_ips = tokio::net::lookup_host((host, 443))
        .await
        .map(|iter| {
            let mut v: Vec<IpAddr> = iter.map(|s| s.ip()).collect();
            v.dedup();
            v
        })
        .unwrap_or_default();

    let doh_ips = match &net.doh {
        Some(resolver) => resolver.resolve_host(host).await.unwrap_or_default(),
        None => Vec::new(),
    };

    let started = Instant::now();
    let mut status = None;
    let mut error = None;
    if let Ok(parsed) = Url::parse(url) {
        let client = net.client_for(&parsed);
        match client
            .get(parsed.clone())
            .timeout(Duration::from_secs(10))
            .send()
            .await
        {
            Ok(response) => status = Some(response.status().as_u16()),
            Err(err) => error = Some(format!("{err}")),
        }
    }
    HostReport {
        host: host.into(),
        system_ips,
        doh_ips,
        status,
        proxy: net.proxy_enabled && is_soundcloud_host(host) && net.proxied.is_some(),
        ms: started.elapsed().as_millis(),
        error,
    }
}
