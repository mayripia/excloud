use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{bail, Context};
use reqwest::Url;
use tokio::io::AsyncWriteExt;

use super::hls;
use crate::net::Network;

const ATTEMPTS: u32 = 3;
const MAX_CACHE_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// One unit of a progressive download: a standalone fMP4 chunk (init segment
/// plus a group of media fragments) that can be decoded on its own.
pub enum Batch {
    Data(Vec<u8>),
    End,
    Failed(String),
}

pub fn cache_key(track_id: u64, preset: &str) -> String {
    format!("{track_id}-{}", sanitize(preset))
}

fn unique() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
        ^ (std::process::id() as u64) << 32
        ^ fastrand::u64(..)
}

pub fn cached_file(cache_dir: &Path, key: &str) -> Option<PathBuf> {
    let dir = cache_dir.join("audio");
    let path = dir.join(format!("{key}.mp4"));
    let marker = dir.join(format!("{key}.ok"));
    let have_data = std::fs::metadata(&path).map(|m| m.len() > 0).unwrap_or(false);
    (marker.exists() && have_data).then_some(path)
}

fn sanitize(input: &str) -> String {
    input
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub async fn ensure_file(
    net: &Network,
    cache_dir: &Path,
    key: &str,
    m3u8_url: &str,
) -> anyhow::Result<PathBuf> {
    let dir = cache_dir.join("audio");
    tokio::fs::create_dir_all(&dir).await.ok();
    let path = dir.join(format!("{key}.mp4"));
    let marker = dir.join(format!("{key}.ok"));

    let have_marker = tokio::fs::metadata(&marker).await.is_ok();
    let have_data = tokio::fs::metadata(&path)
        .await
        .map(|m| m.len() > 0)
        .unwrap_or(false);
    if have_marker && have_data {
        return Ok(path);
    }

    let media = fetch_media(net, m3u8_url).await?;
    if media.encrypted {
        bail!(crate::i18n::t("the stream is encrypted (AES-128), not supported yet", "поток зашифрован (AES-128), пока не поддерживается"));
    }
    if media.segments.is_empty() {
        bail!(crate::i18n::t("the HLS playlist has no segments", "в HLS-плейлисте нет сегментов"));
    }

    let tmp = dir.join(format!("{key}.{}.tmp", unique()));
    let result = write_stream(net, &media, &tmp).await;
    if let Err(err) = result {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(err);
    }

    if tokio::fs::metadata(&path).await.is_ok() {
        let _ = tokio::fs::remove_file(&tmp).await;
    } else {
        tokio::fs::rename(&tmp, &path)
            .await
            .with_context(|| crate::i18n::choose(format!("failed to save {}", path.display()), format!("не удалось сохранить {}", path.display())))?;
    }
    tokio::fs::write(&marker, b"1").await.ok();
    tracing::info!(key, bytes = file_len(&path), "audio cached");
    Ok(path)
}

fn file_len(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

async fn write_stream(
    net: &Network,
    media: &hls::HlsMedia,
    tmp: &Path,
) -> anyhow::Result<()> {
    let mut file = tokio::fs::File::create(tmp)
        .await
        .with_context(|| crate::i18n::choose(format!("failed to create {}", tmp.display()), format!("не удалось создать {}", tmp.display())))?;
    if let Some(init) = &media.init {
        let bytes = fetch_bytes(net, init).await.context(crate::i18n::t("init segment", "init-сегмент"))?;
        file.write_all(&bytes).await?;
    }
    for (index, segment) in media.segments.iter().enumerate() {
        let bytes = fetch_bytes(net, &segment.url)
            .await
            .with_context(|| crate::trf!("segment {index}", "сегмент {index}"))?;
        file.write_all(&bytes).await?;
    }
    file.flush().await?;
    Ok(())
}

/// Progressive variant of [`ensure_file`]: starts forwarding decodable batches
/// as soon as `first_segments` segments are downloaded, keeps writing the rest
/// to the cache, and only writes the `.ok` marker once the track is complete.
pub async fn stream_track(
    net: &Network,
    cache_dir: &Path,
    key: &str,
    m3u8_url: &str,
    first_segments: usize,
    tx: tokio::sync::mpsc::Sender<Batch>,
    cancelled: impl Fn() -> bool,
) -> anyhow::Result<()> {
    let dir = cache_dir.join("audio");
    tokio::fs::create_dir_all(&dir).await.ok();
    let path = dir.join(format!("{key}.mp4"));
    let marker = dir.join(format!("{key}.ok"));
    let part = dir.join(format!("{key}.{}.part", unique()));

    match stream_to(net, &path, &marker, &part, m3u8_url, first_segments, &tx, &cancelled).await {
        Ok(true) => {
            let _ = tx.send(Batch::End).await;
            Ok(())
        }
        Ok(false) => {
            let _ = tokio::fs::remove_file(&part).await;
            Ok(())
        }
        Err(err) => {
            let _ = tokio::fs::remove_file(&part).await;
            let _ = tx.send(Batch::Failed(format!("{err:#}"))).await;
            Err(err)
        }
    }
}

/// Returns `Ok(true)` when the whole track was downloaded, `Ok(false)` when the
/// download was abandoned (cancelled or the decoder hung up).
async fn stream_to(
    net: &Network,
    path: &Path,
    marker: &Path,
    part: &Path,
    m3u8_url: &str,
    first_segments: usize,
    tx: &tokio::sync::mpsc::Sender<Batch>,
    cancelled: &impl Fn() -> bool,
) -> anyhow::Result<bool> {
    let media = fetch_media(net, m3u8_url).await?;
    if media.encrypted {
        bail!(crate::i18n::t("the stream is encrypted (AES-128), not supported yet", "поток зашифрован (AES-128), пока не поддерживается"));
    }
    if media.segments.is_empty() {
        bail!(crate::i18n::t("the HLS playlist has no segments", "в HLS-плейлисте нет сегментов"));
    }

    let mut file = tokio::fs::File::create(part)
        .await
        .with_context(|| crate::i18n::choose(format!("failed to create {}", part.display()), format!("не удалось создать {}", part.display())))?;
    let init = match &media.init {
        Some(init) => {
            let bytes = fetch_bytes(net, init).await.context(crate::i18n::t("init segment", "init-сегмент"))?;
            file.write_all(&bytes).await?;
            Some(bytes)
        }
        None => None,
    };

    let first = first_segments.max(1);
    let mut batch: Vec<u8> = init.clone().unwrap_or_default();
    for (index, segment) in media.segments.iter().enumerate() {
        if cancelled() {
            return Ok(false);
        }
        let bytes = fetch_bytes(net, &segment.url)
            .await
            .with_context(|| crate::trf!("segment {index}", "сегмент {index}"))?;
        file.write_all(&bytes).await?;
        batch.extend_from_slice(&bytes);
        if index + 1 >= first {
            if tx.send(Batch::Data(std::mem::take(&mut batch))).await.is_err() {
                return Ok(false);
            }
            if let Some(init) = &init {
                batch.extend_from_slice(init);
            }
        }
    }
    file.flush().await?;
    drop(file);

    if tokio::fs::metadata(path).await.is_ok() {
        let _ = tokio::fs::remove_file(part).await;
    } else {
        tokio::fs::rename(part, path)
            .await
            .with_context(|| crate::i18n::choose(format!("failed to save {}", path.display()), format!("не удалось сохранить {}", path.display())))?;
    }
    tokio::fs::write(marker, b"1").await.ok();
    tracing::info!(bytes = file_len(path), "audio cached (streamed)");
    Ok(true)
}

async fn fetch_media(net: &Network, m3u8_url: &str) -> anyhow::Result<hls::HlsMedia> {
    let url = Url::parse(m3u8_url)?;
    let body = fetch_text(net, &url).await?;
    let mut media = hls::parse(&body, &url)?;
    if media.is_master() {
        let best = media
            .best_variant()
            .cloned()
            .context(crate::i18n::t("master playlist has no variants", "master-плейлист без вариантов"))?;
        let body = fetch_text(net, &best.url).await?;
        media = hls::parse(&body, &best.url)?;
    }
    Ok(media)
}

async fn fetch_text(net: &Network, url: &Url) -> anyhow::Result<String> {
    let bytes = fetch_bytes(net, url).await?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

async fn fetch_bytes(net: &Network, url: &Url) -> anyhow::Result<Vec<u8>> {
    let mut last_error: Option<anyhow::Error> = None;
    for attempt in 0..ATTEMPTS {
        let client = net.client_for(url);
        match client.get(url.clone()).send().await {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() {
                    match resp.bytes().await {
                        Ok(bytes) => return Ok(bytes.to_vec()),
                        Err(err) => last_error = Some(anyhow::Error::new(err)),
                    }
                } else {
                    let err = anyhow::anyhow!(crate::trf!("HTTP {status} for {url}", "HTTP {status} для {url}"));
                    if status == reqwest::StatusCode::FORBIDDEN
                        || status == reqwest::StatusCode::NOT_FOUND
                    {
                        return Err(err);
                    }
                    last_error = Some(err);
                }
            }
            Err(err) => last_error = Some(anyhow::Error::new(err)),
        }
        tokio::time::sleep(Duration::from_millis(400 * u64::from(attempt + 1))).await;
    }
    Err(last_error.unwrap_or_else(|| anyhow::anyhow!(crate::trf!("failed to download {url}", "не удалось скачать {url}"))))
}

pub fn prune_cache(dir: &Path, max_bytes: u64) {
    let dir = dir.join("audio");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    let mut total = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        let is_data = path.extension().is_some_and(|e| e == "mp4");
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        total += meta.len();
        if is_data {
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            files.push((modified, meta.len(), path));
        }
    }
    if total <= max_bytes {
        return;
    }
    files.sort_by_key(|(modified, _, _)| *modified);
    let mut freed = 0u64;
    for (_, size, path) in files {
        if total.saturating_sub(freed) <= max_bytes {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            let marker = path.with_extension("ok");
            let _ = std::fs::remove_file(marker);
            freed += size;
        }
    }
    tracing::info!(freed, "audio cache pruned");
}

pub fn cache_limit() -> u64 {
    MAX_CACHE_BYTES
}
