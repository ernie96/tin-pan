//! A song file in memory, decoded for rodio. Suno's songs are Opus inside M4A (inside WebM while a song is
//! being made), which rodio's own decoder can't play (Symphonia has no Opus decoder), so the file is read with
//! Symphonia and the audio decoded with libopus; AAC and MP3 files decode with Symphonia's own codecs.

use std::io::Cursor;
use std::num::NonZero;
use std::sync::Arc;
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, SampleRate, Source};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, CodecRegistry, Decoder, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

pub struct SongSource {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track_id: u32,
    samples: Vec<f32>,
    next: usize,
    channels: ChannelCount,
    rate: SampleRate,
    total: Option<Duration>,
    decode_error: Option<String>,
    /// A WebM's bytes, to open it again for each seek. A song still being made comes without an index, and in
    /// such a file Symphonia only goes forward: asked to go back, it runs to the end and the song is over.
    webm: Option<Arc<[u8]>>,
}

/// Finds out what kind of file it is and reads its header.
fn open(data: impl MediaSource + 'static) -> Result<Box<dyn FormatReader>, String> {
    let stream = MediaSourceStream::new(Box::new(data), Default::default());
    // Symphonia goes by the bytes alone; it doesn't use the hint.
    symphonia::default::get_probe()
        .format(&Hint::new(), stream, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default())
        .map(|found| found.format)
        .map_err(|e| format!("not a song file Tin Pan can read: {e}"))
}

/// How long a track is by its packets, for a file that doesn't say.
fn measure(mut format: Box<dyn FormatReader>, track_id: u32) -> Option<Duration> {
    let base = format.tracks().iter().find(|t| t.id == track_id)?.codec_params.time_base?;
    let mut end = 0;
    while let Ok(packet) = format.next_packet() {
        if packet.track_id() == track_id {
            end = end.max(packet.ts() + packet.dur());
        }
    }
    Some(as_duration(base.calc_time(end)))
}

fn as_duration(time: Time) -> Duration {
    Duration::from_secs_f64(time.seconds as f64 + time.frac)
}

impl SongSource {
    pub fn new(data: Vec<u8>) -> Result<Self, String> {
        if tinpan_core::drm::detect_container(&data) != "webm" {
            return Self::read(open(Cursor::new(data))?, None);
        }
        let data: Arc<[u8]> = data.into();
        Self::read(open(Cursor::new(data.clone()))?, Some(data))
    }

    fn read(format: Box<dyn FormatReader>, webm: Option<Arc<[u8]>>) -> Result<Self, String> {
        let track = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).ok_or("the file has no audio")?;
        let (mut params, track_id) = (track.codec_params.clone(), track.id);
        fill_opus_layout(&mut params);

        let mut codecs = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut codecs);
        codecs.register_all::<symphonia_adapter_libopus::OpusDecoder>();
        let decoder = codecs.make(&params, &DecoderOptions::default()).map_err(|e| format!("no decoder for this audio: {e}"))?;

        let total = params
            .time_base
            .zip(params.n_frames)
            .map(|(base, frames)| as_duration(base.calc_time(frames)))
            .or_else(|| measure(open(Cursor::new(webm.clone()?)).ok()?, track_id));
        let mut source = Self {
            format,
            decoder,
            track_id,
            samples: Vec::new(),
            next: 0,
            channels: NonZero::new(params.channels.map_or(2, |c| c.count() as u16).max(1)).unwrap_or(NonZero::<u16>::MIN),
            rate: NonZero::new(params.sample_rate.unwrap_or(48_000)).unwrap_or(NonZero::<u32>::MIN),
            total,
            decode_error: None,
            webm,
        };
        // The first audio says the real channels and rate (Opus always decodes at 48 kHz).
        if !source.refill() {
            return Err("the file has no audio Tin Pan can decode".into());
        }
        Ok(source)
    }

    /// Whether these seconds of sound, all that came out, are the whole song: a damaged bit is skipped, as when it plays,
    /// but a song that broke off is not the whole song.
    pub fn check_whole(&self, seconds: f64) -> Result<(), String> {
        let expected = self.total.map_or(0.0, |total| total.as_secs_f64());
        match &self.decode_error {
            Some(error) if seconds + 1.0 < expected => Err(format!("the song breaks off: {error}")),
            _ => Ok(()),
        }
    }

    /// Decodes the next packet of the song's track; false at the end or on an error it can't get past.
    fn refill(&mut self) -> bool {
        loop {
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(SymphoniaError::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => return false,
                Err(e) => { self.decode_error = Some(e.to_string()); return false; }
            };
            if packet.track_id() != self.track_id {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(decoded) => {
                    let spec = *decoded.spec();
                    if decoded.frames() == 0 {
                        continue;
                    }
                    let mut buffer = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
                    buffer.copy_interleaved_ref(decoded);
                    self.samples.clear();
                    self.samples.extend_from_slice(buffer.samples());
                    self.next = 0;
                    if let Some(c) = NonZero::new(spec.channels.count() as u16) {
                        self.channels = c;
                    }
                    if let Some(r) = NonZero::new(spec.rate) {
                        self.rate = r;
                    }
                    return true;
                }
                // A damaged packet: skip it, as players do.
                Err(SymphoniaError::DecodeError(e)) => { self.decode_error = Some(e.to_string()); log::warn!("Skipped a damaged bit of the song: {e}"); }
                Err(e) => {
                    self.decode_error = Some(e.to_string());
                    log::warn!("The song stopped decoding: {e}");
                    return false;
                }
            }
        }
    }
}

/// Symphonia's M4A reader leaves an Opus track's channels and rate out, which the decoder needs. They're in
/// the Opus identification header it keeps as extra data: "OpusHead", the version, then the channel count.
/// Opus always decodes at 48 kHz.
fn fill_opus_layout(params: &mut symphonia::core::codecs::CodecParameters) {
    use symphonia::core::audio::Channels;
    use symphonia::core::codecs::CODEC_TYPE_OPUS;
    if params.codec != CODEC_TYPE_OPUS {
        return;
    }
    if params.channels.is_none() && params.channel_layout.is_none() {
        let count = params.extra_data.as_deref().filter(|e| e.starts_with(b"OpusHead")).and_then(|e| e.get(9)).copied().unwrap_or(2);
        params.channels = Some(if count == 1 { Channels::FRONT_LEFT } else { Channels::FRONT_LEFT | Channels::FRONT_RIGHT });
    }
    if params.sample_rate.is_none() {
        params.sample_rate = Some(48_000);
    }
}

impl Iterator for SongSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.next >= self.samples.len() && !self.refill() {
            return None;
        }
        let sample = self.samples[self.next];
        self.next += 1;
        Some(sample)
    }
}

impl Source for SongSource {
    fn current_span_len(&self) -> Option<usize> {
        // The rest of this packet: channels and rate may only change at its end.
        Some(self.samples.len().saturating_sub(self.next)).filter(|n| *n > 0)
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        self.total
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        let time = Time::new(position.as_secs(), f64::from(position.subsec_nanos()) / 1e9);
        if let Some(data) = &self.webm {
            self.format = open(Cursor::new(data.clone())).map_err(|e| SeekError::Other(Arc::new(std::io::Error::other(e))))?;
        }
        self.format
            .seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(self.track_id) })
            .map_err(|e| SeekError::Other(Arc::new(std::io::Error::other(e.to_string()))))?;
        self.decoder.reset();
        self.samples.clear();
        self.next = 0;
        Ok(())
    }
}

/// How long the song in a file is: None when it can't be read, Some(None) when it doesn't say.
pub fn length_of(path: &std::path::Path) -> Option<Option<f64>> {
    let data = std::fs::read(path).ok()?;
    let source = SongSource::new(data).ok()?;
    Some(source.total_duration().map(|d| d.as_secs_f64()))
}

/// Decodes a song file to a 24-bit WAV, for sunscreen, which reads only MP3 and WAV.
pub fn decode_to_wav(input: &std::path::Path, output: &std::path::Path) -> Result<(), String> {
    save_as_wav(std::fs::read(input).map_err(|e| e.to_string())?, 24, output)
}

/// Decodes a song to a WAV file of `bits` a sample, without holding all of its sound in memory.
pub fn save_as_wav(data: Vec<u8>, bits: u16, output: &std::path::Path) -> Result<(), String> {
    let source = SongSource::new(data)?;
    let file = std::fs::File::create(output).map_err(|e| e.to_string())?;
    write_wav(source, bits, std::io::BufWriter::new(file))
}

/// A song as a 16-bit WAV in memory, for a player that doesn't take Suno's files.
pub fn as_wav(data: Vec<u8>) -> Result<Vec<u8>, String> {
    let mut wav = Cursor::new(Vec::new());
    write_wav(SongSource::new(data)?, 16, &mut wav)?;
    Ok(wav.into_inner())
}

/// Writes the whole song as a WAV of `bits` a sample; an error when the song broke off or was damaged.
fn write_wav(mut source: SongSource, bits: u16, to: impl std::io::Write + std::io::Seek) -> Result<(), String> {
    let spec = hound::WavSpec { channels: source.channels().get(), sample_rate: source.sample_rate().get(), bits_per_sample: bits, sample_format: hound::SampleFormat::Int };
    let mut writer = hound::WavWriter::new(to, spec).map_err(|e| e.to_string())?;
    let full = ((1i32 << (bits - 1)) - 1) as f32;
    let expected = source.total.map(|duration| duration.as_secs_f64() * f64::from(spec.sample_rate));
    let mut samples = 0u64;
    for sample in source.by_ref() {
        samples += 1;
        writer.write_sample((sample.clamp(-1.0, 1.0) * full) as i32).map_err(|e| e.to_string())?;
    }
    if let Some(error) = source.decode_error { return Err(error); }
    let frames = samples / u64::from(spec.channels);
    // Allow one codec packet of encoder delay and padding.
    if expected.is_some_and(|n| frames as f64 + 0.12 * f64::from(spec.sample_rate) < n) {
        return Err("Audio ended before its declared duration".into());
    }
    writer.finalize().map_err(|e| e.to_string())
}

fn write_wav_slice(path: &std::path::Path, spec: hound::WavSpec, samples: &[f32]) -> Result<(), String> {
    let mut writer = hound::WavWriter::create(path, spec).map_err(|e| e.to_string())?;
    const FULL: f32 = 32767.0;
    for &sample in samples {
        let clamped = sample.clamp(-1.0, 1.0);
        writer.write_sample((clamped * FULL) as i16).map_err(|e| e.to_string())?;
    }
    writer.finalize().map_err(|e| e.to_string())
}

/// A loaded and fully decoded song, cached in memory for high-performance dynamic slicing.
pub struct DecodedSong {
    pub samples: Vec<f32>,
    pub channels: usize,
    pub sample_rate: u32,
    pub total_frames: usize,
}

impl DecodedSong {
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        let data = std::fs::read(path).map_err(|e| e.to_string())?;
        let mut source = SongSource::new(data)?;
        let channels = source.channels().get() as usize;
        let sample_rate = source.sample_rate().get();
        let samples: Vec<f32> = source.by_ref().collect();
        let total_frames = samples.len() / channels;
        if total_frames == 0 {
            return Err("The audio file has no frames.".into());
        }
        source.check_whole(total_frames as f64 / f64::from(sample_rate))?;
        Ok(Self { samples, channels, sample_rate, total_frames })
    }

    /// Writes a slice from `start_frame` to `start_frame + frame_count` as a 16-bit WAV file.
    /// Returns the exact duration of the written slice in seconds.
    pub fn write_slice(&self, start_frame: usize, frame_count: usize, path: &std::path::Path) -> Result<f64, String> {
        if start_frame >= self.total_frames || frame_count == 0 {
            return Err("Invalid frame range for slice.".into());
        }
        let start_sample = start_frame * self.channels;
        let end_sample = ((start_frame + frame_count) * self.channels).min(self.samples.len());
        let slice_samples = &self.samples[start_sample..end_sample];
        let actual_frames = slice_samples.len() / self.channels;
        let duration = actual_frames as f64 / self.sample_rate as f64;
        let spec = hound::WavSpec {
            channels: self.channels as u16,
            sample_rate: self.sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        write_wav_slice(path, spec, slice_samples)?;
        Ok(duration)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A finished song: the tone below, or a real one saved from Suno when TINPAN_TEST_SONG names it.
    fn finished_song() -> Vec<u8> {
        std::env::var("TINPAN_TEST_SONG").map_or_else(|_| FINISHED.to_vec(), |path| std::fs::read(path).unwrap())
    }

    #[test]
    fn truncated_m4a_cannot_replace_the_original_after_cleanup() {
        let data = finished_song();
        let folder = std::env::temp_dir().join(format!("tinpan-truncated-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let input = folder.join("partial.m4a");
        std::fs::write(&input, &data[..data.len() / 2]).unwrap();
        assert!(decode_to_wav(&input, &folder.join("partial.wav")).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Three seconds of a 440 Hz tone (made with ffmpeg) as Suno sends songs: a finished song's M4A, a WebM, and
    /// a WebM written as a stream, without a length or an index, as a song still being made is sent.
    const FINISHED: &[u8] = include_bytes!("../testdata/tone-opus.m4a");
    const WEBM: &[u8] = include_bytes!("../testdata/tone-opus.webm");
    const STREAMED: &[u8] = include_bytes!("../testdata/tone-live.webm");

    #[test]
    fn every_kind_of_file_suno_sends_plays_and_seeks() {
        for (kind, file) in [("m4a", FINISHED), ("webm", WEBM), ("streamed webm", STREAMED)] {
            let mut source = SongSource::new(file.to_vec()).unwrap_or_else(|e| panic!("{kind}: {e}"));
            assert_eq!((source.sample_rate().get(), source.channels().get()), (48_000, 2), "{kind}");
            let length = source.total_duration().unwrap_or_default().as_secs_f64();
            assert!((length - 3.0).abs() < 0.1, "{kind} says it is {length} seconds long");
            let seconds = |samples: usize| samples as f64 / 96_000.0;
            let whole: Vec<f32> = source.by_ref().collect();
            assert!((seconds(whole.len()) - 3.0).abs() < 0.1, "{kind}: {} seconds", seconds(whole.len()));
            assert!(whole.iter().any(|s| s.abs() > 0.05), "{kind} is silent");
            // Back to the middle after the end, and to the start again.
            source.try_seek(Duration::from_millis(1500)).unwrap_or_else(|e| panic!("{kind}: {e}"));
            let rest = seconds(source.by_ref().count());
            assert!((rest - 1.5).abs() < 0.1, "{kind}: {rest} seconds left after seeking");
            source.try_seek(Duration::ZERO).unwrap_or_else(|e| panic!("{kind}: {e}"));
            assert!((seconds(source.count()) - 3.0).abs() < 0.1, "{kind} from the start");
            // As the iPhone gets it.
            let wav = as_wav(file.to_vec()).unwrap_or_else(|e| panic!("{kind}: {e}"));
            assert_eq!(tinpan_core::drm::detect_container(&wav), "wav");
            assert!((SongSource::new(wav).unwrap().total_duration().unwrap().as_secs_f64() - 3.0).abs() < 0.1, "{kind} as a WAV");
        }
    }

    #[test]
    fn half_a_song_isnt_cut_into_parts_as_if_it_were_whole() {
        let folder = std::env::temp_dir().join(format!("tinpan-half-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (whole, half) = (folder.join("whole.m4a"), folder.join("half.m4a"));
        std::fs::write(&whole, FINISHED).unwrap();
        std::fs::write(&half, &FINISHED[..FINISHED.len() / 2]).unwrap();
        assert!(DecodedSong::load(&whole).is_ok());
        assert!(DecodedSong::load(&half).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn something_that_isnt_a_song_is_refused() {
        assert!(SongSource::new(b"not a song".to_vec()).is_err());
    }

    /// A whole clean-up, on a copy in a temporary folder, with the built-in sunscreen.
    #[cfg(windows)]
    #[test]
    fn a_song_cleans_up_end_to_end() {
        let work = std::env::temp_dir().join(format!("tinpan-clean-test-{}", std::process::id()));
        std::fs::create_dir_all(&work).unwrap();
        let copy = work.join("Song (test).m4a");
        std::fs::write(&copy, finished_song()).unwrap();
        let options = tinpan_core::config::CleanupConfig::default();
        let cleaned = tinpan_core::cleanup::clean(&copy, &options, &work.join("native"), decode_to_wav).unwrap();
        assert_eq!(cleaned, work.join("Song (test) (clean).wav"));
        let reader = hound::WavReader::open(&cleaned).unwrap();
        assert_eq!(reader.spec().bits_per_sample, 24);
        assert!(reader.duration() > 48_000 * 2, "{} samples: the whole song", reader.duration());
        assert!(copy.exists(), "the download is kept, as the default says");
        let _ = std::fs::remove_dir_all(work);
    }

    #[test]
    fn decoded_song_slices_dynamically() {
        let temp_dir = std::env::temp_dir().join(format!("tinpan-decoded-test-{}", std::process::id()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let input_wav = temp_dir.join("test_input2.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 44100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        // 6 seconds of stereo audio (6 * 44100 = 264600 frames)
        {
            let mut writer = hound::WavWriter::create(&input_wav, spec).unwrap();
            for i in 0..264600 {
                let sample = ((i as f32 * 0.05).sin() * 10000.0) as i16;
                writer.write_sample(sample).unwrap();
                writer.write_sample(sample).unwrap();
            }
            writer.finalize().unwrap();
        }

        let decoded = DecodedSong::load(&input_wav).unwrap();
        assert_eq!(decoded.channels, 2);
        assert_eq!(decoded.sample_rate, 44100);
        assert_eq!(decoded.total_frames, 264600);

        let slice1_path = temp_dir.join("slice1.wav");
        let dur1 = decoded.write_slice(0, 44100 * 2, &slice1_path).unwrap(); // 2 seconds
        assert!((dur1 - 2.0).abs() < 0.01);
        assert!(slice1_path.exists());

        let slice2_path = temp_dir.join("slice2.wav");
        let dur2 = decoded.write_slice(44100 * 2, 44100, &slice2_path).unwrap(); // 1 second
        assert!((dur2 - 1.0).abs() < 0.01);

        let _ = std::fs::remove_dir_all(temp_dir);
    }
}
