pub mod decode;
pub mod download;
pub mod hls;
pub mod output;
pub mod queue;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_queue::ArrayQueue;
use rubato::audioadapter_buffers::owned::InterleavedOwned;
use rubato::{
    Async, FixedAsync, Indexing, Resampler, SincInterpolationParameters, WindowFunction,
};

use crate::net::Network;
use decode::Control;

pub use queue::{Queue, RepeatMode};

const RESAMPLER_CHUNK: usize = 1024;
const BUFFER_SECONDS: usize = 20;
pub const SPECTRUM_SIZE: usize = 2048;

pub struct SpectrumTap {
    data: Vec<f32>,
    pos: usize,
}

impl SpectrumTap {
    fn new() -> Self {
        Self {
            data: vec![0.0; SPECTRUM_SIZE],
            pos: 0,
        }
    }

    fn push(&mut self, value: f32) {
        self.data[self.pos] = value;
        self.pos = (self.pos + 1) % SPECTRUM_SIZE;
    }

    fn snapshot(&self) -> Vec<f32> {
        let mut out = Vec::with_capacity(SPECTRUM_SIZE);
        out.extend_from_slice(&self.data[self.pos..]);
        out.extend_from_slice(&self.data[..self.pos]);
        out
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PlayState {
    Idle,
    Buffering,
    Playing,
    Paused,
    Ended,
    Error,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub state: PlayState,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub track_id: u64,
    pub generation: u64,
    pub ended_generation: u64,
    pub error: Option<String>,
}

pub struct Shared {
    queue: ArrayQueue<f32>,
    spectrum: Mutex<SpectrumTap>,
    paused: AtomicBool,
    volume: AtomicU32,
    gain: AtomicU32,
    fade_out: AtomicBool,
    fade_done: AtomicBool,
    generation: AtomicU64,
    frames_played: AtomicU64,
    frames_total: AtomicU64,
    finished_gen: AtomicU64,
    ended_gen: AtomicU64,
    error_gen: AtomicU64,
    error: Mutex<Option<String>>,
    sample_rate: u32,
    channels: usize,
    duration_ms: AtomicU64,
    start_offset_ms: AtomicU64,
    track_id: AtomicU64,
}

impl Shared {
    fn new(sample_rate: u32, channels: usize, volume: f32) -> Self {
        let capacity = (sample_rate as usize).max(44_100) * channels.max(1) * BUFFER_SECONDS;
        Self {
            queue: ArrayQueue::new(capacity),
            spectrum: Mutex::new(SpectrumTap::new()),
            paused: AtomicBool::new(false),
            volume: AtomicU32::new(volume.clamp(0.0, 1.0).to_bits()),
            gain: AtomicU32::new(1.0f32.to_bits()),
            fade_out: AtomicBool::new(false),
            fade_done: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            frames_played: AtomicU64::new(0),
            frames_total: AtomicU64::new(0),
            finished_gen: AtomicU64::new(0),
            ended_gen: AtomicU64::new(0),
            error_gen: AtomicU64::new(0),
            error: Mutex::new(None),
            sample_rate,
            channels,
            duration_ms: AtomicU64::new(0),
            start_offset_ms: AtomicU64::new(0),
            track_id: AtomicU64::new(0),
        }
    }

    fn fail(&self, generation: u64, message: String) {
        if self.generation.load(Ordering::SeqCst) == generation {
            tracing::warn!("playback error: {message}");
            *self.error.lock().unwrap() = Some(message);
            self.error_gen.store(generation, Ordering::SeqCst);
            crate::win::native::wake_window();
        }
    }

    fn fade_out_blocking(&self) {
        self.fade_done.store(false, Ordering::SeqCst);
        self.fade_out.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_millis(90);
        while !self.fade_done.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn stop(&self) {
        self.fade_out_blocking();
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.drain();
        self.paused.store(false, Ordering::SeqCst);
        self.frames_played.store(0, Ordering::SeqCst);
        self.frames_total.store(0, Ordering::SeqCst);
        self.finished_gen.store(0, Ordering::SeqCst);
        self.ended_gen.store(0, Ordering::SeqCst);
        self.error_gen.store(0, Ordering::SeqCst);
        self.start_offset_ms.store(0, Ordering::SeqCst);
        self.duration_ms.store(0, Ordering::SeqCst);
        self.track_id.store(0, Ordering::SeqCst);
        self.gain.store(0.0f32.to_bits(), Ordering::SeqCst);
        self.fade_out.store(false, Ordering::SeqCst);
        self.fade_done.store(false, Ordering::SeqCst);
        *self.error.lock().unwrap() = None;
    }

    fn drain(&self) {
        while self.queue.pop().is_some() {}
    }

    fn push_samples(&self, samples: &[f32], generation: u64) -> bool {
        let channels = self.channels.max(1);
        let capacity = self.queue.capacity();
        let mut index = 0;
        while index < samples.len() {
            if self.generation.load(Ordering::SeqCst) != generation {
                return false;
            }
            while self.paused.load(Ordering::SeqCst) {
                if self.generation.load(Ordering::SeqCst) != generation {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            if self.queue.len() + channels <= capacity {
                for _ in 0..channels {
                    let value = samples.get(index).copied().unwrap_or(0.0);
                    if self.queue.push(value).is_err() {
                        break;
                    }
                    index += 1;
                }
            } else {
                std::thread::sleep(Duration::from_millis(3));
            }
        }
        self.frames_total
            .fetch_add((samples.len() / channels) as u64, Ordering::SeqCst);
        true
    }
}

pub struct Engine {
    shared: Arc<Shared>,
    net: Arc<Network>,
    cache_dir: PathBuf,
    cache_limit: u64,
    start_after_segments: usize,
    rt: tokio::runtime::Handle,
    _stream: cpal::Stream,
}

/// Slider position → linear gain. A plain 0..1 amplitude made even 1% audible,
/// so the curve drops much faster at the quiet end while keeping unity at
/// 100% (SoundCloud-style feel).
pub fn volume_gain(position: f32) -> f32 {
    let position = position.clamp(0.0, 1.0);
    if position <= 0.0 {
        0.0
    } else {
        position.powf(2.4)
    }
}

impl Engine {
    pub fn new(
        net: Arc<Network>,
        cache_dir: PathBuf,
        rt: tokio::runtime::Handle,
        volume: f32,
        cache_limit: u64,
        start_after_segments: usize,
    ) -> anyhow::Result<Self> {
        let device = output::default_device()?;
        let shared = Arc::new(Shared::new(device.sample_rate(), device.channels(), volume));
        let stream = output::start(&device, Arc::clone(&shared))?;
        Ok(Self {
            shared,
            net,
            cache_dir,
            cache_limit,
            start_after_segments: start_after_segments.max(1),
            rt,
            _stream: stream,
        })
    }

    pub fn play(
        &self,
        track_id: u64,
        duration_ms: u64,
        cache_key: String,
        playlist_url: String,
        start_ms: u64,
    ) {
        let shared = Arc::clone(&self.shared);
        shared.fade_out_blocking();
        let generation = shared.generation.fetch_add(1, Ordering::SeqCst) + 1;
        shared.drain();
        shared.gain.store(0.0f32.to_bits(), Ordering::SeqCst);
        shared.fade_out.store(false, Ordering::SeqCst);
        shared.fade_done.store(false, Ordering::SeqCst);
        shared.paused.store(false, Ordering::SeqCst);
        shared.frames_played.store(0, Ordering::SeqCst);
        shared.frames_total.store(0, Ordering::SeqCst);
        shared.finished_gen.store(0, Ordering::SeqCst);
        shared.ended_gen.store(0, Ordering::SeqCst);
        shared.error_gen.store(0, Ordering::SeqCst);
        shared.start_offset_ms.store(start_ms, Ordering::SeqCst);
        shared.duration_ms.store(duration_ms, Ordering::SeqCst);
        shared.track_id.store(track_id, Ordering::SeqCst);
        *shared.error.lock().unwrap() = None;

        let net = Arc::clone(&self.net);
        let cache_dir = self.cache_dir.clone();
        let cache_limit = self.cache_limit;
        let start_after = self.start_after_segments;

        self.rt.spawn(async move {
            if let Some(path) = download::cached_file(&cache_dir, &cache_key) {
                if shared.generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                let thread_shared = Arc::clone(&shared);
                let prune_dir = cache_dir.clone();
                let joined = tokio::task::spawn_blocking(move || {
                    run_decode(thread_shared, generation, path, start_ms);
                    download::prune_cache(&prune_dir, cache_limit);
                })
                .await;
                if let Err(err) = joined {
                    shared.fail(generation, crate::trf!("audio stream failed: {err}", "аудиопоток упал: {err}"));
                }
                return;
            }

            // Seeking needs the whole file on disk before playback can start.
            if start_ms > 0 {
                match download::ensure_file(&net, &cache_dir, &cache_key, &playlist_url).await {
                    Ok(path) => {
                        if shared.generation.load(Ordering::SeqCst) != generation {
                            return;
                        }
                        let thread_shared = Arc::clone(&shared);
                        let prune_dir = cache_dir.clone();
                        let joined = tokio::task::spawn_blocking(move || {
                            run_decode(thread_shared, generation, path, start_ms);
                            download::prune_cache(&prune_dir, cache_limit);
                        })
                        .await;
                        if let Err(err) = joined {
                            shared.fail(generation, crate::trf!("audio stream failed: {err}", "аудиопоток упал: {err}"));
                        }
                    }
                    Err(err) => shared.fail(generation, format!("{err:#}")),
                }
                return;
            }

            // Progressive playback: decode the first batches while the rest of
            // the track keeps downloading.
            let (tx, rx) = tokio::sync::mpsc::channel::<download::Batch>(3);
            let thread_shared = Arc::clone(&shared);
            let decoder = tokio::task::spawn_blocking(move || {
                run_stream(thread_shared, generation, rx);
            });
            let guard = Arc::clone(&shared);
            let cancelled = move || guard.generation.load(Ordering::SeqCst) != generation;
            let result = download::stream_track(
                &net,
                &cache_dir,
                &cache_key,
                &playlist_url,
                start_after,
                tx,
                cancelled,
            )
            .await;
            let _ = decoder.await;
            match result {
                Ok(()) => download::prune_cache(&cache_dir, cache_limit),
                Err(err) => shared.fail(generation, format!("{err:#}")),
            }
        });
    }

    pub fn pause(&self) {
        self.shared.paused.store(true, Ordering::SeqCst);
    }

    pub fn resume(&self) {
        self.shared.paused.store(false, Ordering::SeqCst);
    }

    pub fn toggle_pause(&self) {
        let paused = self.shared.paused.load(Ordering::SeqCst);
        self.shared.paused.store(!paused, Ordering::SeqCst);
    }

    pub fn is_paused(&self) -> bool {
        self.shared.paused.load(Ordering::SeqCst)
    }

    pub fn stop(&self) {
        self.shared.stop();
    }

    pub fn set_volume(&self, volume: f32) {
        self.shared
            .volume
            .store(volume.clamp(0.0, 1.0).to_bits(), Ordering::SeqCst);
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.shared.volume.load(Ordering::SeqCst))
    }

    pub fn snapshot(&self) -> Snapshot {
        let shared = &self.shared;
        let generation = shared.generation.load(Ordering::SeqCst);
        let track_id = shared.track_id.load(Ordering::SeqCst);
        let duration_ms = shared.duration_ms.load(Ordering::SeqCst);
        let rate = shared.sample_rate.max(1) as u64;
        let played = shared.frames_played.load(Ordering::SeqCst);
        let offset = shared.start_offset_ms.load(Ordering::SeqCst);
        let mut position_ms = offset + played * 1000 / rate;
        if duration_ms > 0 && position_ms > duration_ms {
            position_ms = duration_ms;
        }

        let ended_generation = shared.ended_gen.load(Ordering::SeqCst);
        let error_generation = shared.error_gen.load(Ordering::SeqCst);
        let finished = shared.finished_gen.load(Ordering::SeqCst) == generation;
        let paused = shared.paused.load(Ordering::SeqCst);
        let total = shared.frames_total.load(Ordering::SeqCst);

        let state = if track_id == 0 {
            PlayState::Idle
        } else if error_generation == generation {
            PlayState::Error
        } else if ended_generation == generation || (finished && total == 0) {
            PlayState::Ended
        } else if paused {
            PlayState::Paused
        } else if played == 0 {
            PlayState::Buffering
        } else {
            PlayState::Playing
        };

        let error = if error_generation == generation {
            shared.error.lock().unwrap().clone()
        } else {
            None
        };

        Snapshot {
            state,
            position_ms,
            duration_ms,
            track_id,
            generation,
            ended_generation,
            error,
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.shared.sample_rate
    }

    pub fn channels(&self) -> usize {
        self.shared.channels
    }

    /// Latest mono output samples (pre-volume), for visualisation.
    pub fn spectrum(&self) -> Vec<f32> {
        self.shared
            .spectrum
            .lock()
            .map(|tap| tap.snapshot())
            .unwrap_or_default()
    }
}

fn run_decode(shared: Arc<Shared>, generation: u64, path: PathBuf, start_ms: u64) {
    let mut pipeline = PcmPipeline::new(&shared);
    let result = decode::decode_file(&path, start_ms, |samples, rate, source_channels| {
        if shared.generation.load(Ordering::SeqCst) != generation {
            return Control::Stop;
        }
        pipeline.feed(samples, rate, source_channels, &shared, generation)
    });

    if let Some(message) = pipeline.failure.take() {
        shared.fail(generation, message);
        return;
    }

    match result {
        Ok(_) => {
            pipeline.finish(&shared, generation);
            if shared.generation.load(Ordering::SeqCst) == generation {
                shared.finished_gen.store(generation, Ordering::SeqCst);
                // Wakes the hidden or unfocused window so the queue advances
                // even when no frames are being painted.
                crate::win::native::wake_window();
            }
        }
        Err(err) => {
            shared.fail(generation, crate::trf!("decoding: {err:#}", "декодирование: {err:#}"));
        }
    }
}

fn run_stream(
    shared: Arc<Shared>,
    generation: u64,
    mut rx: tokio::sync::mpsc::Receiver<download::Batch>,
) {
    let mut pipeline = PcmPipeline::new(&shared);
    let mut decoder = decode::StreamDecoder::new();
    let mut finished = false;
    let mut failure: Option<String> = None;

    while let Some(batch) = rx.blocking_recv() {
        if shared.generation.load(Ordering::SeqCst) != generation {
            break;
        }
        match batch {
            download::Batch::Data(bytes) => {
                let result = decoder.decode_batch(bytes, |samples, rate, channels| {
                    pipeline.feed(samples, rate, channels, &shared, generation)
                });
                match result {
                    Ok(Control::Continue) => {}
                    Ok(Control::Stop) => break,
                    Err(err) => {
                        failure = Some(crate::trf!("decoding: {err:#}", "декодирование: {err:#}"));
                        break;
                    }
                }
            }
            download::Batch::End => {
                finished = true;
                break;
            }
            download::Batch::Failed(message) => {
                failure = Some(message);
                break;
            }
        }
    }

    if let Some(message) = failure.or_else(|| pipeline.failure.take()) {
        shared.fail(generation, message);
        return;
    }
    if finished {
        pipeline.finish(&shared, generation);
        if shared.generation.load(Ordering::SeqCst) == generation {
            shared.finished_gen.store(generation, Ordering::SeqCst);
            // Wakes the hidden or unfocused window so the queue advances
            // even when no frames are being painted.
            crate::win::native::wake_window();
        }
    }
}

struct PcmPipeline {
    out_rate: u32,
    out_channels: usize,
    resampler: Option<Async<f32>>,
    input: Vec<f32>,
    mapped: Vec<f32>,
    failure: Option<String>,
}

impl PcmPipeline {
    fn new(shared: &Shared) -> Self {
        Self {
            out_rate: shared.sample_rate,
            out_channels: shared.channels.max(1),
            resampler: None,
            input: Vec::new(),
            mapped: Vec::new(),
            failure: None,
        }
    }

    fn feed(
        &mut self,
        samples: &[f32],
        rate: u32,
        source_channels: usize,
        shared: &Shared,
        generation: u64,
    ) -> Control {
        map_channels(samples, source_channels, self.out_channels, &mut self.mapped);

        if rate == self.out_rate {
            return if shared.push_samples(&self.mapped, generation) {
                Control::Continue
            } else {
                Control::Stop
            };
        }

        if self.resampler.is_none() {
            match make_resampler(rate, self.out_rate, self.out_channels) {
                Ok(created) => self.resampler = Some(created),
                Err(err) => {
                    self.failure = Some(crate::trf!("resampler: {err}", "ресемплер: {err}"));
                    return Control::Stop;
                }
            }
        }

        self.input.extend_from_slice(&self.mapped);
        let chunk = RESAMPLER_CHUNK * self.out_channels;
        while self.input.len() >= chunk {
            let data: Vec<f32> = self.input.drain(..chunk).collect();
            if !process_chunk(
                self.resampler.as_mut().unwrap(),
                data,
                self.out_channels,
                shared,
                generation,
                None,
            ) {
                return Control::Stop;
            }
        }
        Control::Continue
    }

    fn finish(&mut self, shared: &Shared, generation: u64) {
        if let Some(rs) = self.resampler.as_mut() {
            let frames = self.input.len() / self.out_channels;
            if frames > 0 {
                self.input.resize(RESAMPLER_CHUNK * self.out_channels, 0.0);
                let data = std::mem::take(&mut self.input);
                process_chunk(
                    rs,
                    data,
                    self.out_channels,
                    shared,
                    generation,
                    Some(frames.min(RESAMPLER_CHUNK)),
                );
            }
        }
    }
}

fn make_resampler(from: u32, to: u32, channels: usize) -> anyhow::Result<Async<f32>> {
    let params = SincInterpolationParameters::new(256, WindowFunction::BlackmanHarris2);
    let ratio = to as f64 / from.max(1) as f64;
    Async::<f32>::new_sinc(
        ratio,
        1.1,
        &params,
        RESAMPLER_CHUNK,
        channels,
        FixedAsync::Input,
    )
    .map_err(|err| anyhow::Error::new(err).context(crate::i18n::t("failed to create the resampler", "не удалось создать ресемплер")))
}

fn process_chunk(
    resampler: &mut Async<f32>,
    data: Vec<f32>,
    channels: usize,
    shared: &Shared,
    generation: u64,
    partial: Option<usize>,
) -> bool {
    let buffer = match InterleavedOwned::<f32>::new_from(data, channels, RESAMPLER_CHUNK) {
        Ok(buffer) => buffer,
        Err(err) => {
            tracing::warn!("resampler input buffer: {err}");
            return false;
        }
    };
    let indexing = partial.map(|frames| Indexing {
        partial_len: Some(frames),
        ..Default::default()
    });
    match resampler.process(&buffer, indexing.as_ref()) {
        Ok(output) => {
            let samples = output.take_data();
            shared.push_samples(&samples, generation)
        }
        Err(err) => {
            tracing::warn!("resampler error: {err}");
            false
        }
    }
}

fn map_channels(source: &[f32], source_channels: usize, target_channels: usize, out: &mut Vec<f32>) {
    out.clear();
    let source_channels = source_channels.max(1);
    if source_channels == target_channels {
        out.extend_from_slice(source);
        return;
    }
    if source_channels == 1 {
        for &sample in source {
            for _ in 0..target_channels {
                out.push(sample);
            }
        }
        return;
    }
    if target_channels == 1 {
        for frame in source.chunks(source_channels) {
            out.push(frame.iter().sum::<f32>() / source_channels as f32);
        }
        return;
    }
    let frames = source.len() / source_channels;
    out.reserve(frames * target_channels);
    for frame in 0..frames {
        let base = frame * source_channels;
        for channel in 0..target_channels {
            let value = if channel < source_channels {
                source[base + channel]
            } else {
                0.0
            };
            out.push(value);
        }
    }
}
