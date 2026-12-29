//! LAME, built into Tin Pan where there's no Windows to make an MP3: macOS, Linux and the phones.

use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::num::NonZeroU32;
use std::path::Path;

use hound::{SampleFormat, WavReader, WavSpec};
use mp3lame_encoder::{Bitrate, BuildError, Builder, Encoder, FlushGap, InterleavedPcm, MonoPcm, Quality, max_required_buffer_size};

/// How much sound LAME gets at a time, in samples of each channel, so a long song is never all in memory.
const FRAMES_AT_ONCE: usize = 48_000;

/// The room LAME asks for to finish an MP3 in.
const ROOM_TO_FINISH: usize = 7_200;

/// What a C compiler's own library notes an Intel processor's abilities in. LAME asks it for AVX2, but Rust doesn't link
/// that library in for a Mac or for Android. All zeros mean nothing beyond SSE2, which every 64-bit Intel processor has
/// and LAME uses without asking; it has no AVX2 routines in this build.
#[cfg(all(target_arch = "x86_64", target_vendor = "apple"))]
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
static __cpu_model: [u32; 4] = [0; 4];

/// The same for Android's emulator. LAME is compiled for one that isn't seen outside the app's library, which a Rust
/// static can't be.
#[cfg(all(target_arch = "x86_64", target_os = "android"))]
std::arch::global_asm!(
    ".pushsection .bss.__cpu_model,\"aw\",@nobits",
    ".balign 4",
    ".globl __cpu_model",
    ".hidden __cpu_model",
    "__cpu_model:",
    ".zero 16",
    ".popsection",
);

/// An MP3 at 320 kbit/s, from a WAV of whole numbers in mono or stereo. It keeps 44.1 kHz; any other rate becomes 48.
pub fn to_mp3(wav: &Path, output: &Path) -> Result<(), String> {
    let mut reader = WavReader::open(wav).map_err(|e| e.to_string())?;
    let WavSpec { channels, sample_rate, bits_per_sample, sample_format } = reader.spec();
    if !matches!(channels, 1 | 2) || sample_format != SampleFormat::Int {
        return Err(format!("LAME can't be given {channels} channels of {sample_format:?} samples"));
    }
    let rate = if sample_rate == 44_100 { 44_100 } else { 48_000 };
    let mut lame = encoder(channels as u8, sample_rate, rate).map_err(|e| format!("LAME didn't start: {e}"))?;
    // At a low rate, each sample in is several out.
    let growth = rate.div_ceil(sample_rate) as usize;

    let mut file = BufWriter::new(File::create(output).map_err(|e| e.to_string())?);
    let at_once = FRAMES_AT_ONCE * usize::from(channels);
    let full = (1i64 << (bits_per_sample - 1)) as f32;
    let mut samples = reader.samples::<i32>().map(|sample| sample.map(|s| s as f32 / full));
    loop {
        let sound: Vec<f32> = samples.by_ref().take(at_once).collect::<Result<_, _>>().map_err(|e| e.to_string())?;
        if sound.is_empty() {
            break;
        }
        let mut mp3 = Vec::with_capacity(max_required_buffer_size(sound.len() / usize::from(channels) * growth));
        let made = if channels == 1 { lame.encode_to_vec(MonoPcm(&sound), &mut mp3) } else { lame.encode_to_vec(InterleavedPcm(&sound), &mut mp3) };
        made.map_err(|e| format!("LAME stopped: {e}"))?;
        file.write_all(&mp3).map_err(|e| e.to_string())?;
    }
    // FlushGap is LAME's ordinary ending; FlushNoGap would leave out the last moment of sound.
    let mut end = Vec::with_capacity(ROOM_TO_FINISH);
    lame.flush_to_vec::<FlushGap>(&mut end).map_err(|e| format!("LAME didn't finish: {e}"))?;
    file.write_all(&end).map_err(|e| e.to_string())?;
    // The first frame was left empty for LAME's tag, which says how long the song is.
    let mut tag = Vec::with_capacity(lame.lame_tag_size());
    if lame.lame_tag_encode_to_vec(&mut tag).is_some() {
        file.seek(SeekFrom::Start(0)).and_then(|_| file.write_all(&tag)).map_err(|e| e.to_string())?;
    }
    file.flush().map_err(|e| e.to_string())
}

fn encoder(channels: u8, rate_in: u32, rate_out: u32) -> Result<Encoder, BuildError> {
    Builder::new()
        .ok_or(BuildError::NoMem)?
        .with_num_channels(channels)?
        .with_sample_rate(rate_in)?
        .with_output_sample_rate(NonZeroU32::new(rate_out))?
        .with_brate(Bitrate::Kbps320)?
        .with_quality(Quality::NearBest)?
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::Source;

    /// The last moment of the sound is there, and the tag at the start, once, says how many frames there are.
    #[test]
    fn an_mp3_is_whole_and_says_how_long_it_is() {
        const RATE: u32 = 48_000;
        const FRAME: usize = 1_152;
        // More than LAME gets at a time, and not a whole number of its frames.
        let frames = FRAMES_AT_ONCE * 2 + 777;
        let folder = std::env::temp_dir().join(format!("tinpan-lame-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (wav, mp3) = (folder.join("tone.wav"), folder.join("tone.mp3"));
        let spec = WavSpec { channels: 2, sample_rate: RATE, bits_per_sample: 16, sample_format: SampleFormat::Int };
        let mut writer = hound::WavWriter::create(&wav, spec).unwrap();
        for i in 0..frames {
            let sample = ((i as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin() * 8_000.0) as i16;
            writer.write_sample(sample).unwrap();
            writer.write_sample(sample).unwrap();
        }
        writer.finalize().unwrap();

        to_mp3(&wav, &mp3).unwrap();
        let data = std::fs::read(&mp3).unwrap();
        std::fs::remove_dir_all(folder).unwrap();
        let tags: Vec<usize> = data.windows(4).enumerate().filter(|(_, four)| *four == b"Info" || *four == b"Xing").map(|(at, _)| at).collect();
        assert_eq!(tags, [36], "in the first frame, after its header");
        let said = u32::from_be_bytes(data[44..48].try_into().unwrap()) as usize;
        assert!(said * FRAME >= frames && said * FRAME < frames + 4 * FRAME, "{said} frames");
        let source = crate::song_source::SongSource::new(data).unwrap();
        assert_eq!((source.sample_rate().get(), source.channels().get()), (RATE, 2));
        let heard: Vec<f32> = source.step_by(2).collect();
        assert!(heard.len() >= frames, "{} of {frames} samples", heard.len());
        assert!(heard[frames - 400..frames].iter().any(|s| s.abs() > 0.2), "the end is silent");
    }
}
