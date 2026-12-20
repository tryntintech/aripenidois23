//! Audio for the speaker model: an encoded file (MP3, Ogg Vorbis, WAV, FLAC) decoded with
//! symphonia, mixed to mono and resampled to 16 kHz with a windowed-sinc low-pass, so nothing
//! above 8 kHz folds back into the bands the model hears (a linear resampler lets it through).

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::voice::SAMPLE_RATE;

/// The longest audio decoded from one file: 10 minutes.
pub const MAX_SECONDS: u32 = 600;
/// Zero crossings of the sinc on each side of a sample.
const ZEROS: f64 = 24.0;

/// Why a file could not be decoded.
#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("unsupported or damaged audio: {0}")]
    Format(String),
    #[error("the audio has no sample rate")]
    NoRate,
}

/// Mono 16 kHz samples of the encoded audio `bytes`; `ext` ("mp3", "ogg"…) helps the probe.
pub fn decode_16k(bytes: Vec<u8>, ext: &str) -> Result<Vec<f32>, DecodeError> {
    let (mono, rate) = decode_mono(bytes, ext)?;
    Ok(resample(&mono, rate, SAMPLE_RATE))
}

/// The audio mixed to mono at its own rate.
pub fn decode_mono(bytes: Vec<u8>, ext: &str) -> Result<(Vec<f32>, u32), DecodeError> {
    let fmt = |e: SymError| DecodeError::Format(e.to_string());
    let mss = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes)), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(ext);
    let probed = symphonia::default::get_probe().format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default()).map_err(fmt)?;
    let mut format = probed.format;
    let track = format.default_track().ok_or_else(|| DecodeError::Format("no audio track".into()))?;
    // Ogg may say its rate only in the decoded audio
    let (id, mut rate) = (track.id, track.codec_params.sample_rate.unwrap_or(0));
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(fmt)?;
    let mut mono = Vec::new();
    while rate == 0 || mono.len() < rate as usize * MAX_SECONDS as usize {
        let packet = match format.next_packet() {
            Ok(p) => p,
            // the end of the stream (an I/O error) or a chained stream: what was read is the audio
            Err(SymError::IoError(_) | SymError::ResetRequired) => break,
            Err(e) => return Err(fmt(e)),
        };
        if packet.track_id() != id {
            continue;
        }
        let buf = match decoder.decode(&packet) {
            Ok(b) => b,
            // a damaged frame is skipped, as players do
            Err(SymError::DecodeError(_)) => continue,
            Err(e) => return Err(fmt(e)),
        };
        let spec = *buf.spec();
        if rate == 0 {
            rate = spec.rate;
        }
        let channels = spec.channels.count().max(1);
        let mut samples = SampleBuffer::<f32>::new(buf.capacity() as u64, spec);
        samples.copy_interleaved_ref(buf);
        mono.extend(samples.samples().chunks_exact(channels).map(|f| f.iter().sum::<f32>() / channels as f32));
    }
    if rate == 0 {
        return Err(DecodeError::NoRate);
    }
    mono.truncate(rate as usize * MAX_SECONDS as usize);
    Ok((mono, rate))
}

/// `x` at `from` Hz resampled to `to` Hz: a Hann-windowed sinc whose cut-off is 95% of the lower
/// Nyquist frequency.
pub fn resample(x: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || from == 0 || to == 0 || x.is_empty() {
        return x.to_vec();
    }
    let (from64, to64) = (u64::from(from), u64::from(to));
    let cutoff = 0.95 * (f64::from(to) / f64::from(from)).min(1.0);
    // the kernel's half width in source samples
    let half = ZEROS / cutoff;
    // Output k sits at source position k·from/to: whole part k·from div to, and one of to/g
    // fractions. Rates like 48 000 → 16 000 have one fraction and 44 100 → 16 000 have 160, so
    // each fraction's taps are worked out once.
    let g = gcd(from64, to64);
    let phases = to64 / g;
    let kernels: Option<Vec<Kernel>> = (phases <= MAX_PHASES).then(|| (0..phases).map(|p| Kernel::new((p * g) as f64 / to64 as f64, half, cutoff)).collect());
    let n = (x.len() as u64 * to64 / from64) as usize;
    let last = x.len() as i64 - 1;
    (0..n as u64)
        .map(|k| {
            let whole = (k * from64 / to64) as i64;
            let rem = k * from64 % to64;
            let fresh;
            let kern = match &kernels {
                Some(ks) => &ks[(rem / g) as usize],
                None => {
                    fresh = Kernel::new(rem as f64 / to64 as f64, half, cutoff);
                    &fresh
                }
            };
            let (mut acc, mut norm) = (0.0f64, 0.0f64);
            for (j, h) in kern.taps.iter().enumerate() {
                let i = whole + kern.first + j as i64;
                if (0..=last).contains(&i) {
                    acc += h * f64::from(x[i as usize]);
                    norm += h;
                }
            }
            // the sum of the taps that fall inside the signal: unity gain at the edges too
            if norm.abs() > 1e-12 { (acc / norm) as f32 } else { 0.0 }
        })
        .collect()
}

/// Above this many fractions the taps are worked out per output sample instead of kept.
const MAX_PHASES: u64 = 4096;

/// The taps for one fractional offset: source sample `whole + first + j` gets `taps[j]`.
struct Kernel {
    first: i64,
    taps: Vec<f64>,
}

impl Kernel {
    fn new(frac: f64, half: f64, cutoff: f64) -> Self {
        let first = (frac - half).ceil() as i64;
        let end = (frac + half).floor() as i64;
        let taps = (first..=end)
            .map(|j| {
                let d = j as f64 - frac;
                let w = 0.5 + 0.5 * (std::f64::consts::PI * d / half).cos();
                let a = std::f64::consts::PI * cutoff * d;
                let sinc = if a.abs() < 1e-9 { 1.0 } else { a.sin() / a };
                cutoff * sinc * w
            })
            .collect();
        Kernel { first, taps }
    }
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f64, rate: u32, secs: f64) -> Vec<f32> {
        (0..(f64::from(rate) * secs) as usize).map(|i| (2.0 * std::f64::consts::PI * hz * i as f64 / f64::from(rate)).sin() as f32 * 0.5).collect()
    }

    fn rms(x: &[f32]) -> f32 {
        let core = &x[x.len() / 4..x.len() * 3 / 4];
        (core.iter().map(|v| v * v).sum::<f32>() / core.len() as f32).sqrt()
    }

    #[test]
    fn a_tone_below_8khz_passes_and_one_above_is_removed() {
        let pass = resample(&tone(1000.0, 44_100, 0.5), 44_100, 16_000);
        assert_eq!(pass.len(), 8000);
        assert!((rms(&pass) - 0.3536).abs() < 0.01, "1 kHz keeps its level: {}", rms(&pass));
        // 12 kHz would fold to 4 kHz with a linear resampler
        let stop = resample(&tone(12_000.0, 44_100, 0.5), 44_100, 16_000);
        assert!(rms(&stop) < 0.01, "12 kHz is filtered out: {}", rms(&stop));
    }

    #[test]
    fn a_wav_decodes_to_mono_16k() {
        let rate = 48_000u32;
        let samples: Vec<i16> = tone(440.0, rate, 1.0).iter().flat_map(|v| [(*v * 30000.0) as i16; 2]).collect();
        let mut wav = Vec::new();
        let data_len = (samples.len() * 2) as u32;
        wav.extend(b"RIFF");
        wav.extend((36 + data_len).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(2u16.to_le_bytes());
        wav.extend(rate.to_le_bytes());
        wav.extend((rate * 4).to_le_bytes());
        wav.extend(4u16.to_le_bytes());
        wav.extend(16u16.to_le_bytes());
        wav.extend(b"data");
        wav.extend(data_len.to_le_bytes());
        samples.iter().for_each(|s| wav.extend(s.to_le_bytes()));
        let out = decode_16k(wav, "wav").unwrap();
        assert_eq!(out.len(), 16_000);
        assert!((rms(&out) - 0.32).abs() < 0.02, "{}", rms(&out));
    }
}
