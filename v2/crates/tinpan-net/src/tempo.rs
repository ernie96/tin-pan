//! Find the tempo and key. Suno only knows a song's tempo, so the key is worked out here, from the song's sound, with
//! stratum-dsp. That gives a tempo too, but Suno's is right more often (on slow songs the other can be twice as fast),
//! so it's used only when Suno has none: for a file that's no longer on Suno, or signed out.

use std::path::PathBuf;

use rodio::Source;
use stratum_dsp::{AnalysisConfig, Key, analyze_bpm, analyze_key};
use tinpan_core::api::SunoApi;
use tinpan_core::clip::SunoClip;
use tinpan_core::downloaded::only_a_file;
use tinpan_core::error::Result;
use tinpan_core::i18n::{t, tf};

use crate::Response;
use crate::song_source::SongSource;

/// How much of a song is listened to, from its start. More takes longer and changed nothing in the songs tried.
const LISTEN_SECONDS: usize = 180;
/// How even a song's beats have to be for the tempo found here to be said, from 0 to 1. Suno's songs are above 0.95;
/// a song played freely, where the number found means little, was at 0.5.
const EVEN_ENOUGH: f32 = 0.9;

/// What was found; nothing for what wasn't.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct TempoAndKey {
    pub bpm: Option<u32>,
    /// The key's name in the user's language.
    pub key: Option<String>,
}

impl TempoAndKey {
    /// What's said about the song.
    pub fn line(&self, title: &str) -> String {
        match (self.bpm, &self.key) {
            (Some(bpm), Some(key)) => tf("{0} is about {1} beats per minute, probably in {2}.", &[&title, &bpm, key]),
            (Some(bpm), None) => tf("{0} is about {1} beats per minute.", &[&title, &bpm]),
            (None, Some(key)) => tf("{0} is probably in {1}. It has no steady tempo.", &[&title, key]),
            (None, None) => tf("Couldn't find a tempo or a key in {0}.", &[&title]),
        }
    }
}

/// Listens to the song, from its downloaded `file` or as it's fetched for playing, while Suno is asked for its tempo.
pub(super) fn find(api: &SunoApi, clip: &SunoClip, file: Option<PathBuf>) -> Vec<Response> {
    let (heard, sunos) = std::thread::scope(|scope| {
        let sunos = (!only_a_file(clip)).then(|| scope.spawn(|| api.downbeats_bpm(&clip.id)));
        let heard = crate::song_bytes(api, clip, file.as_deref()).map(listen);
        (heard, sunos.and_then(|asked| asked.join().ok()))
    });
    vec![match put_together(heard, sunos) {
        Ok(found) => Response::TempoAndKey { title: clip.display_title(), found },
        Err(e) => Response::Failed(e),
    }]
}

/// Suno's tempo before the one heard here. It fails only when neither way worked.
fn put_together(heard: Result<TempoAndKey>, sunos: Option<Result<Option<u32>>>) -> Result<TempoAndKey> {
    let sunos = match (sunos, &heard) {
        (Some(Err(e)), Ok(_)) => {
            log::warn!("Suno's tempo: {e}");
            None
        }
        (Some(Err(e)), Err(_)) => return Err(e),
        (Some(Ok(bpm)), _) => bpm,
        (None, _) => None,
    };
    match heard {
        Ok(heard) => Ok(TempoAndKey { bpm: sunos.or(heard.bpm), key: heard.key }),
        Err(e) if sunos.is_some() => {
            log::warn!("Listening for the key: {e}");
            Ok(TempoAndKey { bpm: sunos, key: None })
        }
        Err(e) => Err(e),
    }
}

/// The tempo and key heard in a song's file; what can't be worked out is left out, and the log says why.
fn listen(data: Vec<u8>) -> TempoAndKey {
    let source = match SongSource::new(data) {
        Ok(source) => source,
        Err(e) => {
            log::warn!("Tempo and key: {e}");
            return TempoAndKey::default();
        }
    };
    let (rate, channels) = (source.sample_rate().get(), usize::from(source.channels().get()));
    let samples: Vec<f32> = source.take(rate as usize * channels * LISTEN_SECONDS).collect();
    let mono: Vec<f32> = samples.chunks_exact(channels).map(|frame| frame.iter().sum::<f32>() / channels as f32).collect();
    let config = AnalysisConfig::default();
    let bpm = analyze_bpm(&mono, rate, &config).map_err(|e| log::warn!("Tempo: {e}")).ok();
    let key = analyze_key(&mono, rate, &config).map_err(|e| log::warn!("Key: {e}")).ok();
    TempoAndKey {
        bpm: bpm.filter(|found| found.bpm > 0.0 && found.grid_stability >= EVEN_ENOUGH).map(|found| found.bpm.round() as u32),
        key: key.and_then(|found| found.key).map(name),
    }
}

/// A key as musicians write it: B flat minor, not A sharp minor.
fn name(key: Key) -> String {
    match key {
        Key::Major(note) => match note % 12 {
            0 => t("C major"),
            1 => t("D flat major"),
            2 => t("D major"),
            3 => t("E flat major"),
            4 => t("E major"),
            5 => t("F major"),
            6 => t("F sharp major"),
            7 => t("G major"),
            8 => t("A flat major"),
            9 => t("A major"),
            10 => t("B flat major"),
            _ => t("B major"),
        },
        Key::Minor(note) => match note % 12 {
            0 => t("C minor"),
            1 => t("C sharp minor"),
            2 => t("D minor"),
            3 => t("E flat minor"),
            4 => t("E minor"),
            5 => t("F minor"),
            6 => t("F sharp minor"),
            7 => t("G minor"),
            8 => t("G sharp minor"),
            9 => t("A minor"),
            10 => t("B flat minor"),
            _ => t("B minor"),
        },
    }
}

#[cfg(test)]
mod tests {
    use tinpan_core::Error;

    use super::*;

    /// A song file: four chords, a bar each, with a drum on every beat.
    fn song(bpm: f32, chords: [[f32; 3]; 4], bars: usize) -> Vec<u8> {
        const RATE: u32 = 44_100;
        let spec = hound::WavSpec { channels: 1, sample_rate: RATE, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut wav = std::io::Cursor::new(Vec::new());
        let mut writer = hound::WavWriter::new(&mut wav, spec).unwrap();
        let beat = (RATE as f32 * 60.0 / bpm) as usize;
        for i in 0..beat * 4 * bars {
            let at = i as f32 / RATE as f32;
            let wave = |hertz: f32| (std::f32::consts::TAU * hertz * at).sin();
            let chord: f32 = chords[i / (beat * 4) % 4].iter().map(|&hertz| wave(hertz) + 0.4 * wave(hertz * 2.0)).sum();
            let since_beat = (i % beat) as f32 / RATE as f32;
            let drum = wave(60.0) * (-since_beat * 30.0).exp();
            writer.write_sample(((chord * 0.08 + drum * 0.5) * 32_000.0) as i16).unwrap();
        }
        writer.finalize().unwrap();
        wav.into_inner()
    }

    #[test]
    fn the_tempo_and_key_are_heard_in_the_song() {
        let (c, f, g) = ([261.63, 329.63, 392.0], [349.23, 440.0, 523.25], [392.0, 493.88, 587.33]);
        let heard = listen(song(120.0, [c, f, g, c], 12));
        assert_eq!(heard, TempoAndKey { bpm: Some(120), key: Some("C major".into()) });
        assert_eq!(heard.line("Rain"), "Rain is about 120 beats per minute, probably in C major.");
        assert_eq!(listen(b"not a song".to_vec()), TempoAndKey::default());
    }

    #[test]
    fn sunos_tempo_comes_first_and_either_way_will_do() {
        let heard = || Ok(TempoAndKey { bpm: Some(141), key: Some("D minor".into()) });
        let failed = || Error::api("no");
        let both = |bpm| TempoAndKey { bpm: Some(bpm), key: Some("D minor".into()) };
        assert_eq!(put_together(heard(), Some(Ok(Some(70)))).unwrap(), both(70));
        for sunos in [Some(Ok(None)), Some(Err(failed())), None] {
            assert_eq!(put_together(heard(), sunos).unwrap(), both(141));
        }
        assert_eq!(put_together(Err(failed()), Some(Ok(Some(70)))).unwrap(), TempoAndKey { bpm: Some(70), key: None });
        assert!(put_together(Err(failed()), Some(Err(failed()))).is_err());
        assert!(put_together(Err(failed()), None).is_err());
    }

    #[test]
    fn what_wasnt_found_isnt_said() {
        let line = |bpm, key: Option<&str>| TempoAndKey { bpm, key: key.map(str::to_string) }.line("Rain");
        assert_eq!(line(Some(90), None), "Rain is about 90 beats per minute.");
        assert_eq!(line(None, Some("A minor")), "Rain is probably in A minor. It has no steady tempo.");
        assert_eq!(line(None, None), "Couldn't find a tempo or a key in Rain.");
    }

    #[test]
    fn keys_have_the_names_musicians_use() {
        assert_eq!([Key::Minor(10), Key::Major(10), Key::Minor(1), Key::Major(1), Key::Major(8), Key::Minor(8)].map(name), ["B flat minor", "B flat major", "C sharp minor", "D flat major", "A flat major", "G sharp minor"]);
        let all: std::collections::HashSet<String> = (0..12).flat_map(|note| [name(Key::Major(note)), name(Key::Minor(note))]).collect();
        assert_eq!(all.len(), 24);
    }
}
