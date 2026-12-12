use url::Url;

#[derive(Clone, Debug)]
pub struct Segment {
    pub url: Url,
    pub duration: f32,
}

#[derive(Clone, Debug)]
pub struct Variant {
    pub bandwidth: u64,
    pub url: Url,
}

#[derive(Clone, Debug, Default)]
pub struct HlsMedia {
    pub init: Option<Url>,
    pub segments: Vec<Segment>,
    pub variants: Vec<Variant>,
    pub encrypted: bool,
}

impl HlsMedia {
    pub fn is_master(&self) -> bool {
        self.segments.is_empty() && !self.variants.is_empty()
    }

    pub fn duration(&self) -> f32 {
        self.segments.iter().map(|s| s.duration).sum()
    }

    pub fn best_variant(&self) -> Option<&Variant> {
        self.variants.iter().max_by_key(|v| v.bandwidth)
    }
}

pub fn parse(text: &str, base: &Url) -> anyhow::Result<HlsMedia> {
    let mut media = HlsMedia::default();
    let mut pending_duration: Option<f32> = None;
    let mut pending_bandwidth: Option<u64> = None;

    for raw in text.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
            if let Some(uri) = attribute(rest, "URI") {
                media.init = base.join(&uri).ok();
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let duration = rest.split(',').next().unwrap_or("0").trim();
            pending_duration = duration.parse::<f32>().ok();
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            pending_bandwidth = attribute(rest, "BANDWIDTH")
                .and_then(|v| v.parse::<u64>().ok())
                .or(Some(0));
            continue;
        }
        if line.starts_with("#EXT-X-KEY:") {
            media.encrypted = true;
            continue;
        }
        if line.starts_with('#') {
            continue;
        }

        let uri = line.replace("&amp;", "&");
        let Ok(url) = base.join(&uri) else {
            continue;
        };
        if let Some(bandwidth) = pending_bandwidth.take() {
            media.variants.push(Variant { bandwidth, url });
        } else if let Some(duration) = pending_duration.take() {
            media.segments.push(Segment { url, duration });
        }
    }
    Ok(media)
}

fn attribute(input: &str, key: &str) -> Option<String> {
    let needle = format!("{key}=");
    let start = input.find(&needle)? + needle.len();
    let rest = &input[start..];
    if let Some(stripped) = rest.strip_prefix('"') {
        let end = stripped.find('"')?;
        Some(stripped[..end].replace("&amp;", "&"))
    } else {
        let end = rest.find(',').unwrap_or(rest.len());
        Some(rest[..end].trim().to_string())
    }
}
