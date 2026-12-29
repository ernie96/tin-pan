//! Changes a song's rate, which Suno's files have at 48 kHz and the models at 44.1.

use std::collections::VecDeque;
use std::f64::consts::PI;

use super::Frame;

/// How many frames on each side of a moment count towards it, at the lower rate.
const REACH: usize = 48;
/// How much of the lower rate's range is kept: 20 kHz of 22.05.
const KEPT: f64 = 0.95;

pub(super) struct Resampler {
    /// For every `down` frames in, `up` come out.
    up: usize,
    down: usize,
    /// For each of the `up` places a frame out can have between two frames in, how much each frame around it counts.
    weights: Vec<Vec<f32>>,
    /// How many frames before a moment count towards it.
    before: usize,
    held: VecDeque<Frame>,
    /// Where the next frame out is, from the first held frame it needs, in parts of `up` to a frame.
    place: usize,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        let shared = greatest_shared(from, to);
        let (up, down) = ((to / shared) as usize, (from / shared) as usize);
        if up == down {
            return Self { up, down, weights: Vec::new(), before: 0, held: VecDeque::new(), place: 0 };
        }
        // Going to a lower rate, what it can't hold is taken out, over as many more frames.
        let scale = (f64::from(to) / f64::from(from)).min(1.0) * KEPT;
        let before = (REACH as f64 / scale).ceil() as usize;
        let weights = (0..up).map(|place| weights(before, place as f64 / up as f64, scale)).collect();
        // Silence before the song, so its first frame is in the middle of the first window.
        Self { up, down, weights, before, held: vec![[0.0; 2]; before].into(), place: 0 }
    }

    /// Takes more of the song, and gives as much as can be told by now.
    pub fn push(&mut self, frames: &[Frame]) -> Vec<Frame> {
        if self.weights.is_empty() {
            return frames.to_vec();
        }
        self.held.extend(frames);
        let mut out = Vec::with_capacity(frames.len() * self.up / self.down + 1);
        loop {
            let first = self.place / self.up;
            let weights = &self.weights[self.place % self.up];
            if first + weights.len() > self.held.len() {
                self.held.drain(..first);
                self.place -= first * self.up;
                return out;
            }
            let mut sum = [0.0_f32; 2];
            for (frame, weight) in self.held.range(first..).zip(weights) {
                sum[0] += frame[0] * weight;
                sum[1] += frame[1] * weight;
            }
            out.push(sum);
            self.place += self.down;
        }
    }

    /// The end of the song, which was held until more came.
    pub fn end(&mut self) -> Vec<Frame> {
        self.push(&vec![[0.0; 2]; self.before + 1])
    }
}

/// A whole song at another rate.
pub(super) fn all(song: impl Iterator<Item = Frame>, from: u32, to: u32) -> impl Iterator<Item = Frame> {
    const AT_ONCE: usize = 8_192;
    let mut resampler = Resampler::new(from, to);
    let mut song = song.fuse();
    let mut ended = false;
    std::iter::from_fn(move || {
        if ended {
            return None;
        }
        let some: Vec<Frame> = song.by_ref().take(AT_ONCE).collect();
        ended = some.is_empty();
        Some(if ended { resampler.end() } else { resampler.push(&some) })
    })
    .flatten()
}

/// How much each frame counts for a moment `between` one frame and the next: a sinc under a Hann window.
fn weights(before: usize, between: f64, scale: f64) -> Vec<f32> {
    let weights: Vec<f64> = (0..=2 * before)
        .map(|i| {
            let away = i as f64 - before as f64 - between;
            let x = away * scale;
            let sinc = if x.abs() < 1e-9 { 1.0 } else { (PI * x).sin() / (PI * x) };
            let window = (away / (before as f64 + 1.0)).clamp(-1.0, 1.0);
            sinc * (0.5 + 0.5 * (PI * window).cos())
        })
        .collect();
    let sum: f64 = weights.iter().sum();
    weights.into_iter().map(|weight| (weight / sum) as f32).collect()
}

fn greatest_shared(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { greatest_shared(b, a % b) }
}
