use std::fs::File;
use std::path::Path;

use anyhow::Context;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::units::Time;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Continue,
    Stop,
}

pub struct DecodedInfo {
    pub sample_rate: u32,
    pub channels: usize,
    pub frames: u64,
}

pub fn decode_file(
    path: &Path,
    start_ms: u64,
    mut on_audio: impl FnMut(&[f32], u32, usize) -> Control,
) -> anyhow::Result<DecodedInfo> {
    let file = File::open(path).with_context(|| crate::i18n::choose(format!("failed to open {}", path.display()), format!("не удалось открыть {}", path.display())))?;
    let mss = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());

    let mut hint = Hint::new();
    hint.with_extension("mp4");
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .context(crate::i18n::t("could not detect the audio format", "не удалось распознать аудиоформат"))?;

    let track = format
        .default_track(TrackType::Audio)
        .context(crate::i18n::t("the file has no audio track", "в файле нет аудиодорожки"))?;
    let track_id = track.id;
    let params = track
        .codec_params
        .clone()
        .context(crate::i18n::t("no codec parameters", "нет параметров кодека"))?;
    let audio_params = params.audio().context(crate::i18n::t("the track is not audio", "дорожка не аудио"))?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(audio_params, &AudioDecoderOptions::default())
        .context(crate::i18n::t("no decoder for this codec", "нет декодера для кодека"))?;

    if start_ms > 0 {
        let time = Time::try_from_secs_f64(start_ms as f64 / 1000.0).context(crate::i18n::t("invalid position", "некорректная позиция"))?;
        format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time,
                    track_id: Some(track_id),
                },
            )
            .context(crate::i18n::t("seeking is not supported", "перемотка не поддерживается"))?;
        decoder.reset();
    }

    let mut samples: Vec<f32> = Vec::new();
    let mut info = DecodedInfo {
        sample_rate: 44_100,
        channels: 2,
        frames: 0,
    };

    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            Err(symphonia::core::errors::Error::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(err) => return Err(anyhow::Error::new(err)).context(crate::i18n::t("demuxer error", "ошибка демуксера")),
        };
        if packet.track_id != track_id {
            continue;
        }

        let buffer = match decoder.decode(&packet) {
            Ok(buffer) => buffer,
            Err(symphonia::core::errors::Error::DecodeError(message)) => {
                tracing::warn!("skipping undecodable packet: {message}");
                continue;
            }
            Err(symphonia::core::errors::Error::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(err) => return Err(anyhow::Error::new(err)).context(crate::i18n::t("decoding error", "ошибка декодирования")),
        };

        let spec = buffer.spec();
        let rate = spec.rate();
        let channels = spec.channels().count().max(1);
        let frames = buffer.frames();
        buffer.copy_to_vec_interleaved(&mut samples);
        if frames == 0 {
            continue;
        }

        info.sample_rate = rate;
        info.channels = channels;
        info.frames += frames as u64;

        if on_audio(&samples, rate, channels) == Control::Stop {
            break;
        }
    }

    Ok(info)
}
