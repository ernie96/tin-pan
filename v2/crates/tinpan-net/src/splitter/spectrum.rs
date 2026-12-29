//! Sound as the frequencies in it over time, as the models take it, and back.

use std::f32::consts::TAU;
use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use super::Frame;
use super::model::{Family, Shape};

/// How far apart the columns are, in frames.
const HOP: usize = 1_024;

pub(super) struct Spectrum {
    window: Vec<f32>,
    bins: usize,
    columns: usize,
    before: usize,
    family: Family,
    to: Arc<dyn Fft<f32>>,
    back: Arc<dyn Fft<f32>>,
}

impl Spectrum {
    pub fn new(shape: &Shape) -> Self {
        let mut planner = FftPlanner::new();
        // A Hann window; the second kind leaves out the zeros at its ends.
        let (first, whole) = match shape.family {
            Family::Mdx => (0.0, shape.window as f32),
            Family::ScFormer => (1.0, shape.window as f32 + 1.0),
        };
        let window = (0..shape.window).map(|i| 0.5 - 0.5 * (TAU * (i as f32 + first) / whole).cos()).collect();
        Self { window, bins: shape.bins, columns: shape.columns, before: shape.before, family: shape.family, to: planner.plan_fft_forward(shape.window), back: planner.plan_fft_inverse(shape.window) }
    }

    /// Where a number is among the ones a model takes and gives. `part` is 0 for the left side's real part, 1 for its
    /// imaginary part, 2 and 3 for the right side's.
    fn place(&self, part: usize, bin: usize, column: usize) -> usize {
        match self.family {
            Family::Mdx => (part * self.bins + bin) * self.columns + column,
            Family::ScFormer => 2 * ((part / 2 * self.bins + bin) * self.columns + column) + part % 2,
        }
    }

    /// The chunk's frequencies.
    pub fn of(&self, chunk: &[Frame]) -> Vec<f32> {
        let size = self.window.len();
        let mut parts = vec![0.0; 4 * self.bins * self.columns];
        let mut both = vec![Complex::default(); size];
        let mut scratch = vec![Complex::default(); self.to.get_inplace_scratch_len()];
        for column in 0..self.columns {
            // Both sides go through at once, the left as the real part and the right as the imaginary.
            for (i, (value, window)) in both.iter_mut().zip(&self.window).enumerate() {
                let [left, right] = self.at(chunk, column * HOP + i);
                *value = Complex::new(left * window, right * window);
            }
            self.to.process_with_scratch(&mut both, &mut scratch);
            for bin in 0..self.bins {
                let (here, there) = (both[bin], both[(size - bin) % size].conj());
                let (left, right) = ((here + there) * 0.5, (here - there) * Complex::new(0.0, -0.5));
                for (part, value) in [left.re, left.im, right.re, right.im].into_iter().enumerate() {
                    parts[self.place(part, bin, column)] = value;
                }
            }
        }
        parts
    }

    /// A frame of the chunk with what's put before and after it.
    fn at(&self, chunk: &[Frame], at: usize) -> Frame {
        let last = chunk.len() as isize - 1;
        let at = at as isize - self.before as isize;
        let at = match at {
            _ if (0..=last).contains(&at) => at,
            _ if self.family == Family::ScFormer => return [0.0; 2],
            _ if at < 0 => -at,
            _ => 2 * last - at,
        };
        chunk[at as usize]
    }

    /// The sound of these frequencies: `length` frames of it, a chunk's.
    pub fn sound(&self, parts: &[f32], length: usize) -> Vec<Frame> {
        let size = self.window.len();
        let mut sound = vec![[0.0_f32; 2]; (self.columns - 1) * HOP + size];
        let mut weight = vec![0.0_f32; sound.len()];
        let mut both = vec![Complex::default(); size];
        let mut scratch = vec![Complex::default(); self.back.get_inplace_scratch_len()];
        for column in 0..self.columns {
            both.fill(Complex::default());
            for bin in 0..self.bins {
                let part = |part: usize| parts[self.place(part, bin, column)];
                let (left, right) = (Complex::new(part(0), part(1)), Complex::new(part(2), part(3)));
                let i = Complex::new(0.0, 1.0);
                if bin == 0 {
                    both[0] = Complex::new(left.re, right.re);
                } else {
                    both[bin] = left + right * i;
                    both[size - bin] = left.conj() + right.conj() * i;
                }
            }
            self.back.process_with_scratch(&mut both, &mut scratch);
            for (i, (value, window)) in both.iter().zip(&self.window).enumerate() {
                let at = column * HOP + i;
                sound[at][0] += value.re * window / size as f32;
                sound[at][1] += value.im * window / size as f32;
                weight[at] += window * window;
            }
        }
        (self.before..self.before + length).map(|at| sound[at].map(|side| side / weight[at].max(1e-8))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::KINDS;
    use super::super::tests::{furthest, tones};
    use super::*;

    #[test]
    fn sound_comes_back_out_of_its_frequencies() {
        for kind in &KINDS {
            let spectrum = Spectrum::new(&kind.shape);
            let chunk = tones(44_100, kind.chunk);
            let sound = spectrum.sound(&spectrum.of(&chunk), chunk.len());
            // Its last moments are in fewer windows, and count for little: the next chunk has them too.
            let inside = 0..chunk.len() - kind.shape.window;
            assert!(furthest(&sound[inside.clone()], &chunk[inside]) < 1e-3, "{}", kind.name);
        }
    }

    #[test]
    fn each_side_has_its_own_numbers() {
        for kind in &KINDS {
            let spectrum = Spectrum::new(&kind.shape);
            let left: Vec<Frame> = tones(44_100, kind.chunk).into_iter().map(|[left, _]| [left, 0.0]).collect();
            let parts = spectrum.of(&left);
            let loudest = |part: usize| (0..kind.shape.bins).map(|bin| parts[spectrum.place(part, bin, 100)].abs()).fold(0.0, f32::max);
            assert!(loudest(0).max(loudest(1)) > 100.0 && loudest(2).max(loudest(3)) < 0.01, "{}", kind.name);
            // The tone is where a 440 Hz one belongs.
            let bin = (440.0 * kind.shape.window as f32 / 44_100.0).round() as usize;
            let size = |bin: usize| parts[spectrum.place(0, bin, 100)].hypot(parts[spectrum.place(1, bin, 100)]);
            assert!((0..kind.shape.bins).all(|other| size(other) <= size(bin)), "{}", kind.name);
        }
    }
}
