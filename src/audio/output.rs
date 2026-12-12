use std::sync::atomic::Ordering;
use std::sync::Arc;

use anyhow::{anyhow, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};

use super::Shared;

pub struct DeviceInfo {
    pub device: cpal::Device,
    pub config: StreamConfig,
    pub sample_format: SampleFormat,
}

impl DeviceInfo {
    pub fn sample_rate(&self) -> u32 {
        self.config.sample_rate
    }

    pub fn channels(&self) -> usize {
        self.config.channels as usize
    }
}

pub fn default_device() -> anyhow::Result<DeviceInfo> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| anyhow!(crate::i18n::t("no audio output device found", "не найдено устройство вывода звука")))?;
    let supported = device
        .default_output_config()
        .map_err(|err| anyhow!(crate::trf!("failed to query the output format: {err}", "не удалось получить формат вывода: {err}")))?;
    let sample_format = supported.sample_format();
    let config: StreamConfig = supported.config();
    Ok(DeviceInfo {
        device,
        config,
        sample_format,
    })
}

pub fn start(info: &DeviceInfo, shared: Arc<Shared>) -> anyhow::Result<cpal::Stream> {
    let config = info.config.clone();
    let stream = match info.sample_format {
        SampleFormat::F32 => build::<f32>(&info.device, &config, Arc::clone(&shared)),
        SampleFormat::I16 => build::<i16>(&info.device, &config, Arc::clone(&shared)),
        SampleFormat::U16 => build::<u16>(&info.device, &config, Arc::clone(&shared)),
        SampleFormat::I32 => build::<i32>(&info.device, &config, Arc::clone(&shared)),
        SampleFormat::I8 => build::<i8>(&info.device, &config, Arc::clone(&shared)),
        SampleFormat::U8 => build::<u8>(&info.device, &config, Arc::clone(&shared)),
        SampleFormat::F64 => build::<f64>(&info.device, &config, Arc::clone(&shared)),
        other => bail!(crate::trf!("unsupported sample format {other}", "неподдерживаемый формат сэмплов {other}")),
    }?;
    stream
        .play()
        .map_err(|err| anyhow!(crate::trf!("failed to start output: {err}", "не удалось запустить вывод: {err}")))?;
    tracing::info!(
        sample_rate = info.sample_rate(),
        channels = info.channels(),
        format = ?info.sample_format,
        "audio output started"
    );
    Ok(stream)
}

fn build<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    shared: Arc<Shared>,
) -> anyhow::Result<cpal::Stream>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    let stream = device
        .build_output_stream(
            config.clone(),
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                shared.write_output::<T>(data, channels);
            },
            move |err| {
                tracing::warn!("audio output error: {err}");
            },
            None,
        )
        .map_err(|err| anyhow!(crate::trf!("failed to create the audio stream: {err}", "не удалось создать аудиопоток: {err}")))?;
    Ok(stream)
}

impl Shared {
    pub fn write_output<T>(&self, out: &mut [T], channels: usize)
    where
        T: SizedSample + FromSample<f32>,
    {
        if channels == 0 {
            return;
        }
        let paused = self.paused.load(Ordering::Relaxed);
        let volume = f32::from_bits(self.volume.load(Ordering::Relaxed));
        let fade_out = self.fade_out.load(Ordering::Relaxed);
        let mut gain = f32::from_bits(self.gain.load(Ordering::Relaxed));
        let silence = T::from_sample(0.0f32);
        // ~12 ms ramp; applied per frame so short seeks, skips and pauses are click-free.
        let step = 1.0 / (self.sample_rate as f32 * 0.012).max(1.0);
        let target = if paused || fade_out { 0.0 } else { 1.0 };
        let mut consumed: u64 = 0;
        let mut underflow = false;
        // Non-blocking: never stall the audio callback for visualisation.
        let mut tap = self.spectrum.try_lock().ok();

        for frame in out.chunks_mut(channels) {
            if gain < target {
                gain = (gain + step).min(target);
            } else if gain > target {
                gain = (gain - step).max(target);
            }
            let exhausted = self.queue.len() < channels;
            if (paused && gain <= 0.0001) || exhausted {
                if exhausted {
                    underflow = true;
                }
                for sample in frame.iter_mut() {
                    *sample = silence;
                }
                if let Some(tap) = tap.as_mut() {
                    tap.push(0.0);
                }
                continue;
            }
            let mut mono = 0.0f32;
            for sample in frame.iter_mut() {
                let value = self.queue.pop().unwrap_or(0.0);
                mono += value;
                *sample = T::from_sample(value * volume * gain);
            }
            if let Some(tap) = tap.as_mut() {
                tap.push(mono / channels as f32);
            }
            consumed += 1;
        }

        self.gain.store(gain.to_bits(), Ordering::Relaxed);
        if fade_out && gain <= 0.0001 {
            self.fade_done.store(true, Ordering::SeqCst);
        }

        if consumed > 0 {
            self.frames_played.fetch_add(consumed, Ordering::Relaxed);
        }

        if !paused && underflow {
            let generation = self.generation.load(Ordering::Relaxed);
            let total = self.frames_total.load(Ordering::Relaxed);
            let played = self.frames_played.load(Ordering::Relaxed);
            if generation != 0
                && total > 0
                && played >= total
                && self.finished_gen.load(Ordering::Relaxed) == generation
            {
                self.ended_gen.store(generation, Ordering::Relaxed);
            }
        }
    }
}
