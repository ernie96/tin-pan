//! The sleep timer (Playback menu): pauses the song after a while, getting quieter over the last seconds, or stops
//! when the song playing ends. It says nothing when it does, so as not to wake anyone; the message history has it.

use std::time::{Duration, Instant};

use tinpan_core::i18n::t;
use tinpan_core::sleep::{self, When};

use crate::{App, dialogs, speech};

/// How long the song takes to fade out.
const FADE: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SleepTimer {
    At(Instant),
    SongEnd,
}

/// How loud a song is with this much time left, as a part of its volume.
fn loudness(left: Duration) -> f32 {
    (left.as_secs_f32() / FADE.as_secs_f32()).min(1.0)
}

impl App {
    /// Playback menu, Sleep timer: when to pause, or off.
    pub(crate) fn choose_sleep_timer(&mut self) {
        let now = match self.sleep_timer {
            None => When::Never,
            Some(SleepTimer::At(end)) => When::In(end.saturating_duration_since(Instant::now())),
            Some(SleepTimer::SongEnd) => When::SongEnd,
        };
        let (choices, lines): (Vec<When>, Vec<String>) = sleep::choices(now).into_iter().unzip();
        let Some(i) = dialogs::pick(&self.frame, &t("Sleep timer"), &sleep::label(now), &t("Choose"), &lines) else { return };
        self.player.set_fade(1.0);
        self.sleep_timer = match choices[i] {
            When::Never => None,
            When::In(time) => Some(SleepTimer::At(Instant::now() + time)),
            When::SongEnd => Some(SleepTimer::SongEnd),
        };
        speech::say(&sleep::said(choices[i]));
    }

    /// Twice a second: fades the song out over the timer's last seconds, then pauses it.
    pub(crate) fn check_sleep_timer(&mut self) {
        let Some(SleepTimer::At(end)) = self.sleep_timer else { return };
        let left = end.saturating_duration_since(Instant::now());
        self.player.set_fade(loudness(left));
        if !left.is_zero() {
            return;
        }
        self.sleep_timer = None;
        if self.playing.is_some() && self.player.is_loaded() {
            if !self.player.is_paused() {
                self.player.toggle_pause();
                speech::note(&t("The sleep timer paused the song."));
            }
        } else if self.stop_playing() {
            // It was still on its way, and would have started by itself.
            speech::note(&t("The sleep timer stopped the music."));
        }
        self.player.set_fade(1.0);
    }

    /// The song is over: whether the sleep timer was waiting for that, and so nothing plays after it.
    pub(crate) fn sleeps_after_song(&mut self) -> bool {
        if self.sleep_timer != Some(SleepTimer::SongEnd) {
            return false;
        }
        self.sleep_timer = None;
        self.stop_playing();
        speech::note(&t("The sleep timer stopped the music."));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_ten_seconds_get_quieter() {
        assert_eq!(loudness(Duration::from_secs(600)), 1.0);
        assert_eq!(loudness(Duration::from_secs(10)), 1.0);
        assert_eq!(loudness(Duration::from_secs(5)), 0.5);
        assert_eq!(loudness(Duration::ZERO), 0.0);
    }
}
