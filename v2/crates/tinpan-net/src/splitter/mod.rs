//! Splits a song into stems on this computer. A neural network does it, trained by others and downloaded the first time
//! it's used (model.rs). It works on the frequencies in the song (spectrum.rs), some seconds at a time, at 44.1 kHz.

mod model;
mod resample;
mod spectrum;

use std::cell::Cell;

use model::Model;
pub use model::{KINDS, Kind};
use resample::Resampler;

/// One moment of stereo sound: left and right.
type Frame = [f32; 2];

/// What a chunk of a song was split into: each stem's sound.
type Stems = Vec<Vec<Frame>>;

/// The rate the models work at.
const RATE: u32 = 44_100;

/// Why a song wasn't split.
pub enum Failed {
    Model(String),
    /// What `save` said.
    Save(hound::Error),
}

type Result<T> = std::result::Result<T, Failed>;

/// Splits a song that comes as frames at `rate`. `save` gets each stretch of the stems as it's done, at the song's own
/// rate; together they're as long as the song. `model` is the kind's file. False when `stop` ended it.
pub fn split(kind: &'static Kind, model: Vec<u8>, song: impl Iterator<Item = Frame>, rate: u32, stop: &dyn Fn() -> bool, save: &mut dyn FnMut(&[Vec<Frame>]) -> hound::Result<()>) -> Result<bool> {
    let model = Model::load(kind, model).map_err(Failed::Model)?;
    split_with(kind, Run { at_once: model.at_once(), chunks: &|chunks| model.run(chunks) }, song, rate, stop, save)
}

/// How a model is run: how many chunks it takes at once, and what gives the stems of each.
struct Run<'a> {
    at_once: usize,
    chunks: &'a SplitChunks<'a>,
}

type SplitChunks<'a> = dyn Fn(&[Vec<Frame>]) -> std::result::Result<Vec<Stems>, String> + 'a;

/// What gets each finished stretch of the stems, and whether it's the last.
type Done<'a> = &'a mut dyn FnMut(&[Vec<Frame>], bool) -> Result<()>;

fn split_with(kind: &Kind, run: Run, song: impl Iterator<Item = Frame>, rate: u32, stop: &dyn Fn() -> bool, save: &mut dyn FnMut(&[Vec<Frame>]) -> hound::Result<()>) -> Result<bool> {
    let mut back: Vec<Resampler> = kind.stems.iter().map(|_| Resampler::new(RATE, rate)).collect();
    let heard = Cell::new(0_usize);
    let song = song.inspect(|_| heard.set(heard.get() + 1));
    let mut saved = 0;
    in_chunks(kind, run, resample::all(song, rate, RATE), stop, &mut |stems, last| {
        let mut stems: Stems = stems.iter().zip(&mut back).map(|(stem, back)| back.push(stem)).collect();
        if last {
            stems.iter_mut().zip(&mut back).for_each(|(stem, back)| stem.extend(back.end()));
        }
        // Changing the rate leaves some silence after the end.
        let left = heard.get() - saved;
        stems.iter_mut().for_each(|stem| stem.truncate(left));
        saved += stems[0].len();
        save(&stems).map_err(Failed::Save)
    })
}

/// Runs a model over a song at 44.1 kHz. The chunks overlap and fade into each other, so no seam is heard.
fn in_chunks(kind: &Kind, run: Run, mut song: impl Iterator<Item = Frame>, stop: &dyn Fn() -> bool, done: Done) -> Result<bool> {
    let fade = fade(kind);
    // The song starts and ends where a chunk counts fully, not in its fade.
    let mut skip = kind.fade;
    let mut ahead: Vec<Frame> = vec![[0.0; 2]; skip];
    let mut stems = vec![vec![[0.0_f32; 2]; kind.chunk]; kind.stems.len()];
    let mut weight = vec![0.0_f32; kind.chunk];
    let mut last = false;
    while !last {
        let mut chunks = Vec::with_capacity(run.at_once);
        let mut end = kind.chunk;
        while chunks.len() < run.at_once && !last {
            ahead.extend(song.by_ref().take(kind.chunk - ahead.len()));
            end = ahead.len();
            last = end < kind.chunk;
            let mut chunk = ahead.clone();
            chunk.resize(kind.chunk, [0.0; 2]);
            chunks.push(chunk);
            ahead.drain(..kind.step.min(end));
        }
        if stop() {
            return Ok(false);
        }
        let split = (run.chunks)(&chunks).map_err(Failed::Model)?;
        for (n, chunk) in split.iter().enumerate() {
            for (sum, stem) in stems.iter_mut().zip(chunk) {
                for ((sum, frame), fade) in sum.iter_mut().zip(stem).zip(&fade) {
                    sum[0] += frame[0] * fade;
                    sum[1] += frame[1] * fade;
                }
            }
            weight.iter_mut().zip(&fade).for_each(|(sum, fade)| *sum += fade);
            // Nothing later adds to what's before the next chunk; after the last one, that's all of it.
            let last = last && n + 1 == split.len();
            let ready = if last { end } else { kind.step };
            let finished: Stems = stems.iter().map(|sum| (skip.min(ready)..ready).map(|i| sum[i].map(|side| side / weight[i])).collect()).collect();
            done(&finished, last)?;
            skip = 0;
            for sum in &mut stems {
                sum.drain(..kind.step);
                sum.resize(kind.chunk, [0.0; 2]);
            }
            weight.drain(..kind.step);
            weight.resize(kind.chunk, 0.0);
        }
    }
    Ok(true)
}

/// How much each moment of a chunk counts: less towards its ends, where the model hears only one side of it.
fn fade(kind: &Kind) -> Vec<f32> {
    (0..kind.chunk).map(|i| ((i.min(kind.chunk - 1 - i) + 1) as f32 / kind.fade as f32).min(1.0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tone on the left and another on the right.
    pub fn tones(rate: u32, length: usize) -> Vec<Frame> {
        let at = |i: usize, pitch: f64| (std::f64::consts::TAU * pitch * i as f64 / f64::from(rate)).sin() as f32 * 0.5;
        (0..length).map(|i| [at(i, 440.0), at(i, 3_000.0)]).collect()
    }

    /// The furthest two sounds are from each other.
    pub fn furthest(a: &[Frame], b: &[Frame]) -> f32 {
        assert_eq!(a.len(), b.len());
        a.iter().flatten().zip(b.iter().flatten()).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
    }

    /// Splits a song into fixed shares of itself, in place of a model.
    fn in_shares(kind: &Kind, song: &[Frame], rate: u32) -> Stems {
        let shares: Vec<f32> = (0..kind.stems.len()).map(|i| 0.1 * (i + 1) as f32).collect();
        let mut stems = vec![Vec::new(); kind.stems.len()];
        let one = |chunk: &Vec<Frame>| shares.iter().map(|share| chunk.iter().map(|frame| frame.map(|side| side * share)).collect()).collect();
        let run = Run { at_once: 3, chunks: &|chunks| Ok(chunks.iter().map(one).collect()) };
        let finished = split_with(kind, run, song.iter().copied(), rate, &|| false, &mut |parts| {
            stems.iter_mut().zip(parts).for_each(|(stem, part)| stem.extend(part));
            Ok(())
        });
        assert!(matches!(finished, Ok(true)));
        stems
    }

    #[test]
    fn stems_are_as_long_as_the_song_and_have_no_seams() {
        for kind in &KINDS {
            // Songs that end before, at and just after the places where chunks do.
            for length in [0, 1, 500, kind.step - kind.fade, kind.chunk - kind.fade, kind.chunk - kind.fade + 1, kind.chunk, 2 * kind.step + 77, 5 * kind.step + 9] {
                let song = tones(RATE, length);
                for (i, stem) in in_shares(kind, &song, RATE).iter().enumerate() {
                    let share: Vec<Frame> = song.iter().map(|frame| frame.map(|side| side * 0.1 * (i + 1) as f32)).collect();
                    assert!(furthest(stem, &share) < 1e-4, "{} of {length}", kind.name);
                }
            }
        }
    }

    #[test]
    fn a_song_at_another_rate_comes_back_at_that_rate() {
        for (rate, length) in [(48_000, 400_003), (48_000, 10), (32_000, 60_000), (96_000, 100_001)] {
            let song = tones(rate, length);
            let stems = in_shares(&KINDS[0], &song, rate);
            let whole: Vec<Frame> = song.iter().map(|frame| frame.map(|side| side * 0.1)).collect();
            assert_eq!(stems[0].len(), length);
            // The song begins and ends at once here, which no lower rate can hold.
            let inside = 200.min(length / 2)..length - 200.min(length / 2);
            assert!(furthest(&stems[0][inside.clone()], &whole[inside]) < 1e-3, "{rate}");
        }
    }

    #[test]
    fn it_stops_between_chunks_and_says_what_went_wrong() {
        let (kind, song) = (&KINDS[0], tones(RATE, 600_000));
        let whole = || Run { at_once: 1, chunks: &|chunks| Ok(chunks.iter().map(|chunk| vec![chunk.clone(), chunk.clone()]).collect()) };
        let mut saved = 0;
        let stopped = split_with(kind, whole(), song.iter().copied(), RATE, &|| true, &mut |_| { saved += 1; Ok(()) });
        assert!(matches!(stopped, Ok(false)) && saved == 0);
        let failed = split_with(kind, Run { at_once: 1, chunks: &|_| Err("no".into()) }, song.iter().copied(), RATE, &|| false, &mut |_| Ok(()));
        assert!(matches!(failed, Err(Failed::Model(why)) if why == "no"));
        let unsaved = split_with(kind, whole(), song.iter().copied(), RATE, &|| false, &mut |_| Err(hound::Error::Unsupported));
        assert!(matches!(unsaved, Err(Failed::Save(_))));
    }
}
