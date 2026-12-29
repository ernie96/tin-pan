//! A song played slower or faster with its pitch kept. rodio's own speed plays it like a tape, so the pitch moves
//! too; here the song is cut into short overlapping pieces that are laid closer together or further apart, each at
//! the nearby place where its sound best follows the piece before it (known as WSOLA).

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, SampleRate, Source};

/// The slowest, normal and fastest speeds, in percent.
pub const SLOWEST: u32 = 50;
pub const NORMAL: u32 = 100;
pub const FASTEST: u32 = 200;
/// From one speed offered to the next.
pub const STEP: u32 = 10;

/// Pieces to a second: each lasts about 21 milliseconds.
const PIECES: u32 = 48;
/// How far around its place a piece may be looked for, as a part of its length.
const SEARCH: usize = 2;
/// Every how many samples the first, rough look is made.
const ROUGH: usize = 8;

/// What the player shares with the song it plays: the speed asked for, and where the song is, in the song's own
/// time whatever the speed.
#[derive(Clone)]
pub struct Speed {
    percent: Arc<AtomicU32>,
    micros: Arc<AtomicU64>,
}

impl Speed {
    pub fn new(percent: u32) -> Self {
        let speed = Self { percent: Arc::default(), micros: Arc::default() };
        speed.set_percent(percent);
        speed
    }

    pub fn percent(&self) -> u32 {
        self.percent.load(Ordering::Relaxed)
    }

    pub fn set_percent(&self, percent: u32) {
        self.percent.store(percent.clamp(SLOWEST, FASTEST), Ordering::Relaxed);
    }

    pub fn position(&self) -> Duration {
        Duration::from_micros(self.micros.load(Ordering::Relaxed))
    }
}

pub struct AtSpeed<S> {
    song: S,
    speed: Speed,
    channels: ChannelCount,
    rate: SampleRate,
    /// What's played next, and how much of it already has been.
    out: Vec<f32>,
    next: usize,
    /// The part of the song being worked on (its channels one after another), the same mixed to one channel, and
    /// the frame of the song it starts at.
    ahead: Vec<f32>,
    mixed: Vec<f32>,
    start: usize,
    /// The frame that would follow what was played last, and the one the speed asks for.
    follows: usize,
    place: f64,
}

impl<S: Source<Item = f32>> AtSpeed<S> {
    pub fn new(song: S, speed: Speed) -> Self {
        let (channels, rate) = (song.channels(), song.sample_rate());
        speed.micros.store(0, Ordering::Relaxed);
        Self { song, speed, channels, rate, out: Vec::new(), next: 0, ahead: Vec::new(), mixed: Vec::new(), start: 0, follows: 0, place: 0.0 }
    }

    /// Goes on from this frame of the song, which the song itself has just moved to.
    fn go_on_from(&mut self, frame: usize) {
        (self.channels, self.rate) = (self.song.channels(), self.song.sample_rate());
        self.out.clear();
        self.next = 0;
        self.ahead.clear();
        self.mixed.clear();
        self.start = frame;
        self.follows = frame;
        self.place = frame as f64;
        self.say_place();
    }

    fn say_place(&self) {
        let micros = self.place * 1e6 / f64::from(self.rate.get());
        self.speed.micros.store(micros as u64, Ordering::Relaxed);
    }

    /// The frame after the last one read.
    fn end(&self) -> usize {
        self.start + self.mixed.len()
    }

    /// Reads the song up to this frame; false when it ends (or its channels or rate change) before it.
    fn read_to(&mut self, frame: usize) -> bool {
        let channels = self.channels.get() as usize;
        while self.end() < frame {
            if self.song.channels() != self.channels || self.song.sample_rate() != self.rate {
                return false;
            }
            let from = self.ahead.len();
            self.ahead.extend(self.song.by_ref().take(channels));
            if self.ahead.len() < from + channels {
                self.ahead.truncate(from);
                return false;
            }
            self.mixed.push(self.ahead[from..].iter().sum());
        }
        true
    }

    /// Lets go of the song before this frame.
    fn forget_before(&mut self, frame: usize) {
        let frames = frame.saturating_sub(self.start).min(self.mixed.len());
        self.ahead.drain(..frames * self.channels.get() as usize);
        self.mixed.drain(..frames);
        self.start += frames;
    }

    /// Plays the frames from `follows` to `to` as they are.
    fn copy_to(&mut self, to: usize) {
        let channels = self.channels.get() as usize;
        self.out.extend_from_slice(&self.ahead[(self.follows - self.start) * channels..(to - self.start) * channels]);
        self.follows = to;
        self.place = to as f64;
    }

    /// Makes the next piece; false at the song's end.
    fn make_piece(&mut self) -> bool {
        self.out.clear();
        self.next = 0;
        self.say_place();
        let piece = (self.rate.get() / PIECES).max(1) as usize;
        let percent = self.speed.percent();
        if percent == NORMAL {
            self.read_to(self.follows + piece);
            self.copy_to(self.end().min(self.follows + piece));
        } else {
            let reach = piece / SEARCH;
            let wanted = self.place as usize;
            if self.read_to((self.follows + piece).max(wanted + reach + piece)) {
                let found = self.best_match(wanted.saturating_sub(reach).max(self.start), wanted + reach, piece);
                self.cross_to(found, piece);
                self.follows = found + piece;
                self.place += piece as f64 * f64::from(percent) / f64::from(NORMAL);
            } else {
                // The song's last moment, too short to match, is played as it is.
                self.copy_to(self.end().max(self.follows));
            }
        }
        self.forget_before(self.follows.min((self.place as usize).saturating_sub(piece)));
        if !self.out.is_empty() {
            return true;
        }
        // Nothing left of what was read: either the song is over, or it goes on with other channels or another rate.
        self.go_on_from(self.end());
        self.read_to(self.start + 1) && self.make_piece()
    }

    /// The frame from `first` to `last` whose sound is most like what would follow the piece before.
    fn best_match(&self, first: usize, last: usize, piece: usize) -> usize {
        let at = |frame: usize| &self.mixed[frame - self.start..frame - self.start + piece];
        let follows = at(self.follows);
        let alike = |frame: usize| {
            let sound = at(frame);
            let strength = dot(sound, sound);
            if strength > 0.0 { dot(follows, sound) / strength.sqrt() } else { 0.0 }
        };
        let best = |frames: &mut dyn Iterator<Item = usize>, start: (usize, f32)| {
            frames.map(|frame| (frame, alike(frame))).fold(start, |best, found| if found.1 > best.1 { found } else { best })
        };
        // The wanted place itself wins when nothing around it is more alike, as in silence.
        let wanted = (self.place as usize).clamp(first, last);
        let rough = best(&mut (first..=last).step_by(ROUGH), (wanted, alike(wanted)));
        best(&mut (rough.0.saturating_sub(ROUGH).max(first)..=(rough.0 + ROUGH).min(last)), rough).0
    }

    /// Plays a piece that fades from what would follow the last one into the one starting at `found`.
    fn cross_to(&mut self, found: usize, piece: usize) {
        let channels = self.channels.get() as usize;
        let (old, new) = ((self.follows - self.start) * channels, (found - self.start) * channels);
        for i in 0..piece {
            let turn = (i as f32 + 0.5) / piece as f32 * std::f32::consts::FRAC_PI_2;
            let part = turn.sin() * turn.sin();
            for c in i * channels..(i + 1) * channels {
                self.out.push(self.ahead[old + c] * (1.0 - part) + self.ahead[new + c] * part);
            }
        }
    }
}

/// The two sounds multiplied and added up, eight at a time so the compiler can do them together.
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut sums = [0.0f32; 8];
    let (a, b) = (a.chunks_exact(8), b.chunks_exact(8));
    let rest: f32 = a.remainder().iter().zip(b.remainder()).map(|(x, y)| x * y).sum();
    for (a, b) in a.zip(b) {
        for (sum, (x, y)) in sums.iter_mut().zip(a.iter().zip(b)) {
            *sum += x * y;
        }
    }
    sums.iter().sum::<f32>() + rest
}

impl<S: Source<Item = f32>> Iterator for AtSpeed<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.next >= self.out.len() && !self.make_piece() {
            return None;
        }
        let sample = self.out[self.next];
        self.next += 1;
        Some(sample)
    }
}

impl<S: Source<Item = f32>> Source for AtSpeed<S> {
    fn current_span_len(&self) -> Option<usize> {
        Some(self.out.len().saturating_sub(self.next)).filter(|n| *n > 0)
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.rate
    }

    /// The song's own length, as its position is in the song's own time.
    fn total_duration(&self) -> Option<Duration> {
        self.song.total_duration()
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.song.try_seek(position)?;
        self.go_on_from((position.as_secs_f64() * f64::from(self.song.sample_rate().get())).round() as usize);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::song_source::SongSource;
    use rodio::buffer::SamplesBuffer;
    use std::num::NonZero;

    const RATE: u32 = 48_000;

    fn stereo(seconds: f64, sound: impl Fn(f64) -> f32) -> SamplesBuffer {
        let samples: Vec<f32> = (0..(seconds * f64::from(RATE)) as usize).flat_map(|i| [sound(i as f64 / f64::from(RATE)); 2]).collect();
        SamplesBuffer::new(NonZero::new(2).unwrap(), NonZero::new(RATE).unwrap(), samples)
    }

    fn tone(hertz: f64) -> impl Fn(f64) -> f32 {
        move |t| ((t * hertz * std::f64::consts::TAU).sin() * 0.5) as f32
    }

    /// The left channel's pitch, by how often it crosses zero going up.
    fn pitch(samples: &[f32]) -> f64 {
        let left: Vec<f32> = samples.iter().step_by(2).copied().collect();
        let crossings = left.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        crossings as f64 * f64::from(RATE) / left.len() as f64
    }

    #[test]
    fn a_song_at_normal_speed_plays_exactly_as_it_is() {
        let song = stereo(1.3, tone(440.0));
        let plain: Vec<f32> = song.clone().collect();
        let speed = Speed::new(NORMAL);
        assert_eq!(AtSpeed::new(song, speed.clone()).collect::<Vec<f32>>(), plain);
        assert_eq!(speed.position().as_millis(), 1300);
    }

    #[test]
    fn speed_changes_the_length_and_not_the_pitch_or_loudness() {
        for percent in [50, 70, 90, 110, 150, 200] {
            for hertz in [60.0, 440.0, 3000.0] {
                let played: Vec<f32> = AtSpeed::new(stereo(1.5, tone(hertz)), Speed::new(percent)).collect();
                let seconds = played.len() as f64 / 2.0 / f64::from(RATE);
                let expected = 1.5 * 100.0 / f64::from(percent);
                assert!((seconds - expected).abs() < 0.05, "{percent}% of 1.5 s took {seconds} s");
                // Whole waves are counted, so the count can be one off.
                assert!((pitch(&played) - hertz).abs() < hertz * 0.01 + 1.0 / seconds, "{hertz} Hz at {percent}% became {}", pitch(&played));
                let loudness = (played.iter().map(|s| f64::from(s * s)).sum::<f64>() / played.len() as f64).sqrt();
                assert!((loudness - 0.3535).abs() < 0.02, "{hertz} Hz at {percent}% has loudness {loudness}");
                let jump = played.chunks_exact(2).map(|f| f[0]).collect::<Vec<_>>().windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
                let steepest = (hertz * std::f64::consts::TAU / f64::from(RATE) * 0.5) as f32;
                assert!(jump < steepest * 1.6 + 0.01, "{hertz} Hz at {percent}% clicks: a jump of {jump}, of {steepest} at most in the tone");
            }
        }
    }

    #[test]
    fn a_chord_stays_as_loud_and_has_no_clicks() {
        let chord = |t: f64| (tone(110.0)(t) + tone(277.2)(t) + tone(329.6)(t) + tone(880.0)(t)) / 4.0;
        let loudness = |samples: &[f32]| (samples.iter().map(|s| f64::from(s * s)).sum::<f64>() / samples.len() as f64).sqrt();
        let jump = |samples: &[f32]| samples.iter().step_by(2).zip(samples.iter().step_by(2).skip(1)).map(|(a, b)| (b - a).abs()).fold(0.0, f32::max);
        let plain: Vec<f32> = stereo(2.0, chord).collect();
        for percent in [50, 80, 125, 200] {
            let played: Vec<f32> = AtSpeed::new(stereo(2.0, chord), Speed::new(percent)).collect();
            let (now, before) = (loudness(&played), loudness(&plain));
            assert!((now - before).abs() < before * 0.12, "{percent}%: {now}, {before} before");
            assert!(jump(&played) < jump(&plain) * 1.2, "{percent}%: a jump of {}, {} before", jump(&played), jump(&plain));
        }
    }

    #[test]
    fn the_speed_can_change_while_the_song_plays_without_a_click() {
        let speed = Speed::new(NORMAL);
        let mut song = AtSpeed::new(stereo(6.0, tone(220.0)), speed.clone());
        let mut played = Vec::new();
        for percent in [100, 150, 80, 100, 200] {
            speed.set_percent(percent);
            played.extend(song.by_ref().take(RATE as usize));
        }
        let left: Vec<f32> = played.iter().step_by(2).copied().collect();
        let jump = left.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        assert!(jump < 0.025, "a jump of {jump}");
        // Half a second each at 100, 150, 80, 100 and 200 percent.
        let at = speed.position().as_secs_f64();
        assert!((at - 3.15).abs() < 0.1, "at {at}");
    }

    #[test]
    fn the_place_is_the_songs_own_and_seeking_goes_to_it() {
        // The sound says where in the song it is: louder every second.
        let song = stereo(8.0, |t| tone(500.0)(t) * (0.1 + 0.2 * t.floor() as f32));
        let speed = Speed::new(150);
        let mut song = AtSpeed::new(song, speed.clone());
        let _ = song.by_ref().take(RATE as usize * 2 * 2).count();
        assert!((speed.position().as_secs_f64() - 3.0).abs() < 0.05, "{:?}", speed.position());
        song.try_seek(Duration::from_millis(6200)).unwrap();
        assert_eq!(speed.position().as_millis(), 6200);
        let loudest = song.by_ref().take(RATE as usize / 5).fold(0.0, f32::max);
        assert!((loudest - 0.65).abs() < 0.02, "it plays the seventh second: {loudest}");
    }

    #[test]
    fn suno_files_play_at_other_speeds_too() {
        for file in ["tone-opus.m4a", "tone-opus.webm", "tone-live.webm"] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata").join(file);
            let song = SongSource::new(std::fs::read(path).unwrap()).unwrap();
            let played: Vec<f32> = AtSpeed::new(song, Speed::new(75)).collect();
            let seconds = played.len() as f64 / 2.0 / f64::from(RATE);
            assert!((seconds - 4.0).abs() < 0.1, "{file}: {seconds}");
            assert!((pitch(&played) - 440.0).abs() < 6.0, "{file}: {}", pitch(&played));
        }
    }

    #[test]
    fn silence_and_very_short_songs_are_fine() {
        for percent in [50, 100, 200] {
            let silent: Vec<f32> = AtSpeed::new(stereo(1.0, |_| 0.0), Speed::new(percent)).collect();
            assert!(silent.iter().all(|s| *s == 0.0) && !silent.is_empty());
            for seconds in [0.0, 0.001, 0.02, 0.05] {
                let played = AtSpeed::new(stereo(seconds, tone(440.0)), Speed::new(percent)).count();
                assert!(played % 2 == 0 && (played > 0) == (seconds > 0.0), "{seconds} s at {percent}%: {played}");
            }
        }
    }
}
