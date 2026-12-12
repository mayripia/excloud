use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};

const FALLBACKS: [&str; 2] = ["https://1.1.1.1/dns-query", "https://8.8.8.8/dns-query"];

#[derive(Clone, Debug)]
struct CacheEntry {
    ips: Vec<IpAddr>,
    expires: Instant,
}

pub struct DohResolver {
    inner: Arc<Inner>,
}

struct Inner {
    http: reqwest::Client,
    primary: String,
    prefer_ipv4: bool,
    cache: Mutex<HashMap<String, CacheEntry>>,
}

impl DohResolver {
    pub fn new(doh_url: &str, prefer_ipv4: bool) -> anyhow::Result<Arc<Self>> {
        let http = reqwest::Client::builder()
            .use_native_tls()
            .connect_timeout(Duration::from_secs(6))
            .timeout(Duration::from_secs(8))
            .build()?;
        Ok(Arc::new(Self {
            inner: Arc::new(Inner {
                http,
                primary: doh_url.trim().to_string(),
                prefer_ipv4,
                cache: Mutex::new(HashMap::new()),
            }),
        }))
    }

    pub async fn resolve_host(&self, host: &str) -> anyhow::Result<Vec<IpAddr>> {
        self.inner.resolve_host(host).await
    }
}

impl Inner {
    async fn resolve_host(&self, host: &str) -> anyhow::Result<Vec<IpAddr>> {
        if let Ok(cache) = self.cache.lock()
            && let Some(entry) = cache.get(host)
            && entry.expires > Instant::now()
        {
            return Ok(entry.ips.clone());
        }

        let mut last_err = None;
        let urls = std::iter::once(self.primary.as_str()).chain(FALLBACKS);
        for url in urls {
            match self.query(url, host, 1).await {
                Ok((mut ips, ttl)) if !ips.is_empty() => {
                    if self.prefer_ipv4 {
                        ips.sort_by_key(|ip| !ip.is_ipv4());
                    }
                    self.store(host, &ips, ttl);
                    return Ok(ips);
                }
                Ok(_) => {}
                Err(err) => last_err = Some(err),
            }
        }

        match self.query(&self.primary, host, 28).await {
            Ok((mut ips, ttl)) if !ips.is_empty() => {
                if self.prefer_ipv4 {
                    ips.sort_by_key(|ip| !ip.is_ipv4());
                }
                self.store(host, &ips, ttl);
                return Ok(ips);
            }
            Ok(_) => {}
            Err(err) => last_err = Some(err),
        }

        let host_owned = host.to_string();
        match tokio::net::lookup_host((host_owned.as_str(), 0)).await {
            Ok(addrs) => {
                let mut ips: Vec<IpAddr> = addrs.map(|a| a.ip()).collect();
                ips.dedup();
                if ips.is_empty() {
                    anyhow::bail!("DNS returned no addresses for {host}");
                }
                self.store(host, &ips, 60);
                Ok(ips)
            }
            Err(err) => Err(last_err.unwrap_or_else(|| anyhow::anyhow!("DNS failed: {err}"))),
        }
    }

    fn store(&self, host: &str, ips: &[IpAddr], ttl: u32) {
        if let Ok(mut cache) = self.cache.lock() {
            cache.insert(
                host.to_string(),
                CacheEntry {
                    ips: ips.to_vec(),
                    expires: Instant::now() + Duration::from_secs(ttl.clamp(30, 3600) as u64),
                },
            );
        }
    }

    async fn query(&self, url: &str, host: &str, qtype: u16) -> anyhow::Result<(Vec<IpAddr>, u32)> {
        let id = fastrand::u16(..);
        let body = build_query(id, host, qtype);
        let response = self
            .http
            .post(url)
            .header("content-type", "application/dns-message")
            .header("accept", "application/dns-message")
            .body(body)
            .send()
            .await?;
        if !response.status().is_success() {
            anyhow::bail!("DoH {url} status {}", response.status());
        }
        let bytes = response.bytes().await?;
        parse_response(&bytes, id, qtype)
    }
}

impl Resolve for DohResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_string();
        let inner = Arc::clone(&self.inner);
        Box::pin(async move {
            let ips = inner.resolve_host(&host).await?;
            let addrs: Vec<SocketAddr> = ips.into_iter().map(|ip| SocketAddr::new(ip, 0)).collect();
            let iter: Addrs = Box::new(addrs.into_iter());
            Ok(iter)
        })
    }
}

fn build_query(id: u16, host: &str, qtype: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(&id.to_be_bytes());
    out.extend_from_slice(&0x0100u16.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    for label in host.trim_end_matches('.').split('.') {
        out.push(label.len() as u8);
        out.extend_from_slice(label.as_bytes());
    }
    out.push(0);
    out.extend_from_slice(&qtype.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out
}

fn parse_response(buf: &[u8], expected_id: u16, qtype: u16) -> anyhow::Result<(Vec<IpAddr>, u32)> {
    if buf.len() < 12 {
        anyhow::bail!("short DNS response");
    }
    let id = u16::from_be_bytes([buf[0], buf[1]]);
    if id != expected_id {
        anyhow::bail!("DNS id mismatch");
    }
    let rcode = buf[3] & 0x0F;
    if rcode != 0 {
        anyhow::bail!("DNS rcode {rcode}");
    }
    let qd = u16::from_be_bytes([buf[4], buf[5]]) as usize;
    let an = u16::from_be_bytes([buf[6], buf[7]]) as usize;
    let mut pos = 12;
    for _ in 0..qd {
        skip_name(buf, &mut pos)?;
        pos += 4;
        if pos > buf.len() {
            anyhow::bail!("DNS question overflow");
        }
    }
    let mut ips = Vec::new();
    let mut ttl_min = u32::MAX;
    for _ in 0..an {
        skip_name(buf, &mut pos)?;
        if pos + 10 > buf.len() {
            break;
        }
        let rtype = u16::from_be_bytes([buf[pos], buf[pos + 1]]);
        let ttl = u32::from_be_bytes([buf[pos + 4], buf[pos + 5], buf[pos + 6], buf[pos + 7]]);
        let rdlen = u16::from_be_bytes([buf[pos + 8], buf[pos + 9]]) as usize;
        pos += 10;
        if pos + rdlen > buf.len() {
            break;
        }
        match (rtype, rdlen) {
            (1, 4) => {
                let ip = Ipv4Addr::new(buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]);
                ips.push(IpAddr::V4(ip));
                ttl_min = ttl_min.min(ttl);
            }
            (28, 16) if qtype == 28 => {
                let mut octets = [0u8; 16];
                octets.copy_from_slice(&buf[pos..pos + 16]);
                ips.push(IpAddr::V6(Ipv6Addr::from(octets)));
                ttl_min = ttl_min.min(ttl);
            }
            _ => {}
        }
        pos += rdlen;
    }
    ips.dedup();
    Ok((ips, if ttl_min == u32::MAX { 60 } else { ttl_min }))
}

fn skip_name(buf: &[u8], pos: &mut usize) -> anyhow::Result<()> {
    loop {
        if *pos >= buf.len() {
            anyhow::bail!("DNS name overflow");
        }
        let len = buf[*pos];
        if len == 0 {
            *pos += 1;
            return Ok(());
        }
        if len & 0xC0 == 0xC0 {
            *pos += 2;
            return Ok(());
        }
        *pos += 1 + len as usize;
    }
}
