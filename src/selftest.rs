use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use anyhow::Context;

use crate::api::{Api, ClientIdManager, Session};
use crate::audio::{decode, download};
use crate::config::{Paths, Settings};
use crate::net::Network;

const HOSTS: [&str; 5] = [
    "soundcloud.com",
    "api-v2.soundcloud.com",
    "secure.soundcloud.com",
    "i1.sndcdn.com",
    "playback.media-streaming.soundcloud.cloud",
];

const REFERENCE_PERMALINKS: [&str; 2] = [
    "https://soundcloud.com/forss/flickermood",
    "https://soundcloud.com/monstercat/pegboard-nerds-swag",
];

pub fn run() -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    rt.block_on(run_async())
}

async fn run_async() -> anyhow::Result<()> {
    let paths = Paths::discover();
    let settings = Settings::load(&paths);
    println!("== SoundCloud Lite selftest ==");
    println!("config: {}", paths.config_file.display());

    let net = Network::build(&settings.network)?;
    println!("network: DNS mode = {:?}, proxy = {}", settings.network.dns_mode, settings.network.proxy_enabled);

    println!("\n-- DNS diagnostics --");
    if let Some(doh) = &net.doh {
        for host in HOSTS {
            let started = Instant::now();
            match doh.resolve_host(host).await {
                Ok(ips) => {
                    let list = ips
                        .iter()
                        .map(|ip| ip.to_string())
                        .collect::<Vec<_>>()
                        .join(", ");
                    println!(
                        "  [OK]   {host} -> {list} ({} ms, DoH)",
                        started.elapsed().as_millis()
                    );
                }
                Err(err) => println!("  [FAIL] {host}: {err:#}"),
            }
        }
    } else {
        println!("  DoH disabled (system DNS)");
    }

    let versions = url::Url::parse("https://soundcloud.com/versions.json")?;
    let started = Instant::now();
    match net.direct.get(versions).send().await {
        Ok(resp) => {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            let app = serde_json::from_str::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| v.get("app").cloned())
                .map(|v| v.to_string())
                .unwrap_or_else(|| "?".into());
            println!(
                "  [{}]  soundcloud.com/versions.json status {} in {} ms (app {})",
                if status.is_success() { "OK" } else { "FAIL" },
                status,
                started.elapsed().as_millis(),
                app
            );
        }
        Err(err) => println!("  [FAIL] soundcloud.com/versions.json: {err:#}"),
    }

    println!("\n-- client_id --");
    let client_id = Arc::new(ClientIdManager::new(settings.client_id_cache.clone()));
    let (cid, ver) = client_id.get(&net).await;
    println!("  client_id = {cid} (app_version = {ver:?})");

    let session = Session::new(Arc::clone(&net), Arc::clone(&client_id));
    let api = Api::new(Arc::clone(&net), Arc::clone(&client_id), session);

    println!("\n-- reference track --");
    let track_id = find_reference_track(&api).await?;
    println!("  track id = {track_id}");

    let playlist_url = api
        .stream_playlist_url(track_id)
        .await
        .context("не удалось получить URL HLS-плейлиста")?;
    println!("  hls playlist = {playlist_url}");

    println!("\n-- download --");
    let key = format!("selftest-{track_id}");
    let started = Instant::now();
    let file = download::ensure_file(&net, &paths.cache_dir, &key, &playlist_url)
        .await
        .context("скачивание аудио")?;
    let size = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
    println!(
        "  [OK] {} ({} KiB, {} ms)",
        file.display(),
        size / 1024,
        started.elapsed().as_millis()
    );

    println!("\n-- decode 10 s -> WAV --");
    let wav_path = paths.data_dir.join("selftest.wav");
    let stats = decode_to_wav(&file, &wav_path, 10_000)?;
    println!(
        "  [OK] sample_rate = {} Hz, channels = {}, decoded {} ms, wav = {} ({} KiB)",
        stats.sample_rate,
        stats.channels,
        stats.millis,
        wav_path.display(),
        std::fs::metadata(&wav_path).map(|m| m.len() / 1024).unwrap_or(0)
    );

    println!("\nselftest complete");
    Ok(())
}

async fn find_reference_track(api: &Arc<Api>) -> anyhow::Result<u64> {
    for permalink in REFERENCE_PERMALINKS {
        match api.resolve(permalink).await {
            Ok(value) => {
                if let Some(id) = value.get("id").and_then(serde_json::Value::as_u64) {
                    let title = value
                        .get("title")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("?");
                    println!("  resolved {permalink} -> {id} ({title})");
                    return Ok(id);
                }
            }
            Err(err) => println!("  resolve {permalink} failed: {err}"),
        }
    }

    let (tracks, _) = api
        .search_tracks_page("lofi hip hop", None)
        .await
        .context("поиск эталонного трека")?;
    let track = tracks
        .iter()
        .find(|t| t.playable)
        .or_else(|| tracks.first())
        .context("поиск не вернул треков")?;
    println!("  search fallback -> {} ({})", track.id, track.title);
    Ok(track.id)
}

struct DecodeStats {
    sample_rate: u32,
    channels: usize,
    millis: u64,
}

fn decode_to_wav(path: &std::path::Path, wav: &PathBuf, limit_ms: u64) -> anyhow::Result<DecodeStats> {
    let mut samples: Vec<f32> = Vec::new();
    let mut rate = 44_100u32;
    let mut channels = 2usize;
    let mut frames_total = 0u64;

    let info = decode::decode_file(path, 0, |chunk, chunk_rate, chunk_channels| {
        rate = chunk_rate;
        channels = chunk_channels.max(1);
        let frames = chunk.len() / channels;
        frames_total += frames as u64;
        samples.extend_from_slice(chunk);
        let millis = frames_total * 1000 / rate.max(1) as u64;
        if millis >= limit_ms {
            decode::Control::Stop
        } else {
            decode::Control::Continue
        }
    })?;
    if info.frames > 0 {
        rate = info.sample_rate;
        channels = info.channels.max(1);
    }

    write_wav(wav, &samples, rate, channels)?;
    Ok(DecodeStats {
        sample_rate: rate,
        channels,
        millis: frames_total * 1000 / rate.max(1) as u64,
    })
}

fn write_wav(path: &PathBuf, samples: &[f32], rate: u32, channels: usize) -> anyhow::Result<()> {
    let channels = channels.max(1) as u16;
    let bits = 16u16;
    let block_align = channels * bits / 8;
    let byte_rate = rate * block_align as u32;
    let data_len = (samples.len() * 2) as u32;

    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for &sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * 32767.0) as i16;
        out.extend_from_slice(&value.to_le_bytes());
    }
    std::fs::write(path, out).with_context(|| format!("запись {}", path.display()))?;
    Ok(())
}
