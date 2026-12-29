//! Turning a song file into one a site takes. Windows' own Media Foundation does it there: a source reader decodes the
//! file to PCM and a sink writer encodes that. Files Windows plays but Suno doesn't take (WMA, say) become AAC in M4A,
//! as in Tin Pan 1, and Suno's songs become MP3 for AnyAudio. Both encoders take 44.1 or 48 kHz, in mono or stereo.
//! Everywhere else LAME makes the MP3s, and there's nothing to make an M4A with.

use std::path::Path;

/// AAC in M4A, at 192 kbit/s.
#[cfg(windows)]
pub fn to_m4a(input: &Path, output: &Path) -> Result<(), String> {
    convert(input, output, Format::Aac)
}

#[cfg(not(windows))]
pub fn to_m4a(_input: &Path, _output: &Path) -> Result<(), String> {
    Err("converting to M4A needs Windows' Media Foundation".into())
}

/// MP3 from a WAV, at the highest rate Windows' encoder has (320 kbit/s in stereo). The file it makes goes by
/// `output`'s ending.
#[cfg(windows)]
pub fn to_mp3(wav: &Path, output: &Path) -> Result<(), String> {
    convert(wav, output, Format::Mp3)
}

#[cfg(not(windows))]
pub use crate::lame::to_mp3;

#[cfg(windows)]
#[derive(Clone, Copy)]
enum Format {
    Aac,
    Mp3,
}

/// What the encoder is asked for, at this rate and number of channels.
#[cfg(windows)]
fn encoded_type(format: Format, rate: u32, channels: u32) -> windows::core::Result<windows::Win32::Media::MediaFoundation::IMFMediaType> {
    use windows::Win32::Media::MediaFoundation::*;
    use windows::core::Interface;

    // SAFETY: Media Foundation calls on objects made here; `convert` has started it.
    unsafe {
        match format {
            Format::Aac => {
                let aac = MFCreateMediaType()?;
                aac.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                aac.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
                aac.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                aac.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
                aac.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels)?;
                aac.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24_000)?;
                Ok(aac)
            }
            // An MP3 type needs a header of its own, so it's one of those the encoder lists.
            Format::Mp3 => {
                let listed = MFTranscodeGetAudioOutputAvailableTypes(&MFAudioFormat_MP3, MFT_ENUM_FLAG_ALL.0 as u32, None)?;
                let mut best: Option<(u32, IMFMediaType)> = None;
                for i in 0..listed.GetElementCount()? {
                    let kind: IMFMediaType = listed.GetElement(i)?.cast()?;
                    if kind.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)? != rate || kind.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? != channels {
                        continue;
                    }
                    let speed = kind.GetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND)?;
                    if best.as_ref().is_none_or(|(fastest, _)| speed > *fastest) {
                        best = Some((speed, kind));
                    }
                }
                best.map(|(_, kind)| kind).ok_or_else(|| MF_E_INVALIDMEDIATYPE.into())
            }
        }
    }
}

#[cfg(windows)]
fn convert(input: &Path, output: &Path, format: Format) -> Result<(), String> {
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    use windows::core::HSTRING;

    // SAFETY: Media Foundation calls on this thread, which joins the multithreaded COM apartment first; every
    // interface is released when dropped, and MFShutdown balances MFStartup.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| format!("Media Foundation didn't start: {e}"))?;
        let result = (|| -> windows::core::Result<()> {
            let stream = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(input.as_os_str()), None)?;
            // What the encoder takes, whatever the file holds (WMA goes up to 96 kHz and 5.1 channels).
            let original = reader.GetNativeMediaType(stream, 0)?;
            let rate = if original.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)? == 44_100 { 44_100 } else { 48_000 };
            let channels = original.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)?.clamp(1, 2);
            let pcm = MFCreateMediaType()?;
            pcm.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            pcm.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
            pcm.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            pcm.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
            pcm.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels)?;
            pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, channels * 2)?;
            pcm.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, rate * channels * 2)?;
            reader.SetCurrentMediaType(stream, None, &pcm)?;
            let decoded = reader.GetCurrentMediaType(stream)?;

            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(output.as_os_str()), None, None)?;
            let index = writer.AddStream(&encoded_type(format, rate, channels)?)?;
            writer.SetInputMediaType(index, &decoded, None)?;
            writer.BeginWriting()?;
            loop {
                let (mut flags, mut sample) = (0u32, None);
                reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample))?;
                if let Some(sample) = sample {
                    writer.WriteSample(index, &sample)?;
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    break;
                }
            }
            writer.Finalize()
        })();
        let _ = MFShutdown();
        result.map_err(|e| e.message().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second of a tone goes through the encoder and comes out as a file that Tin Pan's own decoder reads back, about
    /// a second long. Rates and channels the encoder doesn't take are converted on the way, but LAME takes no more
    /// than stereo, which every song of Suno's is.
    fn a_tone_comes_back(ending: &str, convert: fn(&Path, &Path) -> Result<(), String>) {
        let dir = std::env::temp_dir().join(format!("tinpan-{ending}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (wav, made) = (dir.join("tone.wav"), dir.join(format!("tone.{ending}")));
        for (channels, sample_rate, bits_per_sample, rate_after) in [(2, 44_100, 16, 44_100), (1, 48_000, 16, 48_000), (2, 96_000, 24, 48_000), (2, 88_200, 16, 48_000), (1, 22_050, 16, 48_000), (6, 48_000, 16, 48_000)] {
            let what = format!("{channels} channels, {sample_rate} Hz, {bits_per_sample} bits");
            let spec = hound::WavSpec { channels, sample_rate, bits_per_sample, sample_format: hound::SampleFormat::Int };
            let mut writer = hound::WavWriter::create(&wav, spec).unwrap();
            for i in 0..sample_rate {
                let v = (i as f32 * 440.0 * 2.0 * std::f32::consts::PI / sample_rate as f32).sin() * 0.25;
                for _ in 0..channels {
                    writer.write_sample((v * (1i32 << (bits_per_sample - 1)) as f32) as i32).unwrap();
                }
            }
            writer.finalize().unwrap();
            if channels > 2 && cfg!(not(windows)) {
                assert!(convert(&wav, &made).is_err(), "{what}");
                continue;
            }
            convert(&wav, &made).unwrap_or_else(|e| panic!("{what}: {e}"));
            let data = std::fs::read(&made).unwrap();
            assert_eq!(tinpan_core::drm::detect_container(&data), ending, "{what}");
            let source = crate::song_source::SongSource::new(data).unwrap();
            let seconds = rodio::Source::total_duration(&source).map_or(0.0, |d| d.as_secs_f64());
            assert!((0.9..1.2).contains(&seconds), "{what}: {seconds} seconds");
            assert_eq!((rodio::Source::sample_rate(&source).get(), rodio::Source::channels(&source).get()), (rate_after, channels.min(2)), "{what}");
            assert!(source.skip(4_000).any(|s| s.abs() > 0.1), "{what}: silent");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn a_wav_becomes_an_m4a_tin_pan_can_play() {
        a_tone_comes_back("m4a", to_m4a);
    }

    #[test]
    fn a_wav_becomes_an_mp3_tin_pan_can_play() {
        a_tone_comes_back("mp3", to_mp3);
    }
}
