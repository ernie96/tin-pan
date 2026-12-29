//! Playing: starting a song, stepping to the next and previous, Suno's own player as a fallback, seeking and volume.

use tinpan_core::Error;
use tinpan_core::clip::{SunoClip, format_time};
use tinpan_core::downloaded::only_a_file;
use tinpan_core::i18n::{t, tf};

use crate::net::Command;
use crate::net::speed::NORMAL;
use crate::sleep_timer::SleepTimer;
use crate::views::ViewKey;
use crate::{App, discover, signin, speech, web_player};

/// Songs kept in memory after playing or fetching ahead, so going back and forth starts at once.
const KEPT_SONGS: usize = 4;
/// Resume picks a song up where it was only when that's later than this; otherwise it starts as usual.
const RESUME_AFTER_SECONDS: f64 = 5.0;

impl App {
    pub(crate) fn play_selected(&mut self) {
        if let Some(clip) = self.selected() {
            if self.shown().key == ViewKey::Queue {
                // From Up next: the song leaves the queue, and the playing list carries on after it. With nothing
                // playing there's no such list.
                if self.resume.is_none() {
                    if self.playing.is_some() || self.wanted.is_some() {
                        self.resume = self.step_from();
                    } else {
                        self.playing_from = ViewKey::Queue;
                    }
                }
                self.unqueue(&clip.id);
            } else {
                // The view on screen becomes the one F9 and a song's end carry on through.
                self.playing_from = self.shown().key.clone();
                self.resume = None;
            }
            self.play(clip);
        }
    }

    pub(crate) fn play(&mut self, clip: SunoClip) {
        if clip.id.starts_with(discover::NO_SONG) {
            speech::say(&tf("{0} has no song to play.", &[&clip.display_title()]));
            return;
        }
        if !clip.can_play() {
            speech::say(&if clip.has_failed() { t("That song failed to generate.") } else { t("That song isn't finished yet.") });
            return;
        }
        // Enter again on a song that's on its way: one fetch is enough.
        if self.wanted.as_deref() == Some(clip.id.as_str()) && self.web_song.is_none() {
            log::info!("{} is on its way already", clip.id);
            return;
        }
        self.player.stop();
        self.playing = None;
        self.web_song = None;
        // What was to come next is replaced by this song.
        self.waiting_for_next = None;
        self.pages_for_next = 0;
        self.autoplay_pending = false;
        self.wanted = Some(clip.id.clone());
        if let Some(path) = self.file_to_play(&clip) {
            self.play_file(clip, &path);
            return;
        }
        if only_a_file(&clip) {
            self.wanted = None;
            speech::say_error(&tf("{0} isn't in the download folder any more.", &[&clip.display_title()]));
            return;
        }
        if !self.signed_in_or_say() {
            self.wanted = None;
            return;
        }
        // Settings can have every song play through Suno's own player.
        if !self.config.current.audio.play_directly {
            self.play_on_web(clip);
            return;
        }
        if let Some(at) = self.kept.iter().position(|(id, _)| *id == clip.id) {
            let (_, data) = self.kept.remove(at).unwrap_or_default();
            self.start_song(clip, data);
        } else if self.fetching_ahead.contains(&clip.id) {
            log::info!("{} is on its way already", clip.id);
        } else {
            log::info!("Fetching {} to play", clip.id);
            self.net.send(Command::FetchSong { clip: Box::new(clip), ahead: false });
        }
    }

    pub(crate) fn song_arrived(&mut self, clip: SunoClip, data: Vec<u8>, ahead: bool) {
        if ahead {
            self.fetching_ahead.remove(&clip.id);
        }
        // Only the song asked for last starts; one fetched ahead, or that took longer, is kept for later.
        if self.wanted.as_deref() == Some(clip.id.as_str()) {
            self.start_song(clip, data);
        } else {
            self.keep(&clip, data);
        }
    }

    /// Keeps a song's file for going back to it. A song Suno is still making is fetched again each time: what
    /// it sends of one is only what there is so far.
    fn keep(&mut self, clip: &SunoClip, data: Vec<u8>) {
        if !clip.is_complete() {
            return;
        }
        self.kept.retain(|(id, _)| *id != clip.id);
        self.kept.push_front((clip.id.clone(), data));
        self.kept.truncate(KEPT_SONGS);
    }

    fn start_song(&mut self, clip: SunoClip, data: Vec<u8>) {
        self.wanted = None;
        log::info!("Starting {} ({} KB)", clip.id, data.len() / 1024);
        // A copy stays, so going back to it starts at once.
        self.keep(&clip, data.clone());
        match self.player.play(data) {
            Ok(()) => {
                self.song_started(clip);
                self.fetch_next_ahead();
            }
            Err(e) => {
                log::warn!("Playing {} in Tin Pan didn't work ({e}); using Suno's player", clip.id);
                self.play_on_web(clip);
            }
        }
    }

    /// The song has started, here or on Suno's own player: it's said and shown as the one playing. Resume
    /// (Ctrl+Shift+F8) starts where the song was.
    pub(crate) fn song_started(&mut self, clip: SunoClip) {
        match self.resume_at.take().filter(|(id, _)| *id == clip.id) {
            Some((_, seconds)) if seconds > RESUME_AFTER_SECONDS => {
                self.player.seek_by(seconds);
                speech::say(&tf("Resuming {0} at {1}.", &[&clip.display_title(), &format_time(seconds)]));
            }
            _ => speech::say(&tf("Playing: {0}.", &[&clip.display_title()])),
        }
        self.playing = Some(clip);
        self.show_playing_cue();
        self.load_live_lyrics(false);
    }

    /// Fetches the next playable song in the playing view while this one plays, so it starts at once. One Suno is
    /// still making waits for its turn: it may be finished by then.
    pub(crate) fn fetch_next_ahead(&mut self) {
        let Some(next) = self.next_song().filter(SunoClip::is_complete) else { return };
        // Nothing to fetch for one that plays from its file.
        if !self.signed_in || self.file_to_play(&next).is_some() || self.kept.iter().any(|(id, _)| *id == next.id) || !self.fetching_ahead.insert(next.id.clone()) {
            return;
        }
        self.net.send(Command::FetchSong { clip: Box::new(next), ahead: true });
    }

    pub(crate) fn play_pause(&mut self) {
        if self.player.is_loaded() {
            speech::say(&if self.player.toggle_pause() { t("Playing.") } else { t("Paused.") });
        } else {
            self.play_selected();
        }
    }

    pub(crate) fn stop(&mut self) {
        if self.stop_playing() {
            speech::say(&t("Stopped."));
        }
    }

    /// Stops without a word; whether there was anything to stop.
    pub(crate) fn stop_playing(&mut self) -> bool {
        // A song still on its way, here or in Suno's player, or the next one being looked for, is called off too, so
        // it can't start later.
        let pending = self.wanted.take().is_some() | self.web_song.take().is_some() | self.waiting_for_next.take().is_some() | std::mem::take(&mut self.autoplay_pending);
        self.pages_for_next = 0;
        let stopped = self.playing.take().is_some() || pending;
        if stopped {
            self.player.stop();
            self.show_playing_cue();
            // The song the sleep timer waited for has no end now.
            if self.sleep_timer == Some(SleepTimer::SongEnd) {
                self.sleep_timer = None;
            }
        }
        stopped
    }

    /// Where F7 and F9 start from: the playing song (or the one on its way) in its view, or the selected song in
    /// the view on screen.
    fn step_from(&self) -> Option<(ViewKey, String)> {
        match self.playing.as_ref().map(|p| &p.id).or(self.wanted.as_ref()) {
            Some(_) if self.resume.is_some() => self.resume.clone(),
            Some(id) => Some((self.playing_from.clone(), id.clone())),
            None => Some((self.shown().key.clone(), self.list().selected()?)),
        }
    }

    /// The next (or previous) playable song in the view the playing song came from. When your songs' next
    /// one isn't loaded yet, up to 3 more pages are loaded first, as in Tin Pan 1; `ended` says it's because
    /// a song played to its end, which says "End of library." quietly when there's no more.
    pub(crate) fn step_on(&mut self, direction: i32, ended: bool) {
        // Up next comes first; once it's empty the list carries on from where it was.
        if direction > 0
            && let Some(clip) = self.take_queued()
        {
            if self.resume.is_none() {
                self.resume = self.step_from();
            }
            self.play(clip);
            return;
        }
        let Some((key, from)) = self.step_from() else { return };
        if direction > 0 && key == ViewKey::Library && self.next_song().is_none() && self.has_more && self.pages_for_next < 3 {
            self.pages_for_next += 1;
            self.waiting_for_next = Some(ended);
            if !self.loading_more {
                self.load_next_page();
            }
            return;
        }
        self.pages_for_next = 0;
        if direction > 0 && ended && self.next_song().is_none() {
            if self.config.current.audio.autoplay
                && self.signed_in
                && let Some(seed) = self.playing.as_ref().filter(|song| !only_a_file(song))
            {
                self.autoplay_pending = true;
                self.net.send(Command::Autoplay { seed_id: seed.id.clone() });
                return;
            }
            self.list_ended();
            return;
        }
        let songs = self.find_view(&key).map(|v| v.songs.clone()).unwrap_or_default();
        // The list may have been reloaded or closed without the song: then there's nothing to go on to.
        let index = songs.iter().position(|s| s.id == from);
        let next = index.and_then(|index| if direction > 0 { songs[index + 1..].iter().find(|s| s.can_play()) } else { songs[..index].iter().rev().find(|s| s.can_play()) });
        match next.cloned() {
            Some(clip) => {
                // The view keeps up when it's on screen.
                if self.shown().key == key {
                    self.list().select(Some(&clip.id));
                }
                self.playing_from = key;
                self.resume = None;
                self.play(clip);
            }
            None => speech::say(&match (direction > 0, &key) {
                (true, ViewKey::Playlist(_)) => t("End of playlist."),
                (false, _) if index.is_some() => t("First song."),
                _ => t("End of list."),
            }),
        }
    }

    /// The playing list has no more songs: playing stops, and says so quietly.
    pub(crate) fn list_ended(&mut self) {
        let key = self.step_from().map(|(key, _)| key);
        self.playing = None;
        self.resume = None;
        self.show_playing_cue();
        speech::say_quietly(&match key {
            Some(ViewKey::Library) => t("End of library."),
            Some(ViewKey::Playlist(_)) => t("End of playlist."),
            _ => t("End of list."),
        });
    }

    /// The song couldn't be fetched to play here: it plays from its file if it was downloaded, or Suno's own player
    /// tries, unless the sign-in is the problem.
    pub(crate) fn song_failed(&mut self, clip: SunoClip, error: Error) {
        if self.wanted.as_deref() != Some(clip.id.as_str()) {
            return;
        }
        if matches!(error, Error::SignInRequired(_)) {
            self.wanted = None;
            self.sign_in_ended();
            return;
        }
        log::warn!("Fetching {} to play didn't work ({error})", clip.id);
        if !self.play_download_instead(&clip) {
            self.play_on_web(clip);
        }
    }

    /// Plays the song through Suno's own player, off screen; it's said once it starts.
    pub(crate) fn play_on_web(&mut self, clip: SunoClip) {
        if !signin::web_pages_work(&t("Playing needs the Microsoft Edge WebView2 Runtime. Install it from Microsoft, then try again.")) {
            self.wanted = None;
            return;
        }
        self.wanted = Some(clip.id.clone());
        self.player.play_web(&self.frame, &clip.id);
        self.web_song = Some(clip);
    }

    /// What Suno's player did: started (said, as a song here is), or couldn't (said why).
    pub(crate) fn poll_web_player(&mut self) {
        let Some(event) = self.player.poll_web() else { return };
        match event {
            web_player::Event::Started => {
                let Some(clip) = self.web_song.take() else { return };
                if self.wanted.as_deref() != Some(clip.id.as_str()) {
                    return;
                }
                self.wanted = None;
                self.song_started(clip);
            }
            // The song's end is noticed below, as for songs played here.
            web_player::Event::Ended => {}
            web_player::Event::OutputFailed { not_found } => {
                let name = if self.on_second_output { self.second_output().unwrap_or_default() } else { self.main_output() };
                speech::say_error(&if not_found {
                    if cfg!(windows) { tf("{0} isn't connected, so the song plays on the Windows default output.", &[&name]) } else { tf("{0} isn't connected, so the song plays on the default output.", &[&name]) }
                } else {
                    if cfg!(windows) { tf("Couldn't switch to {0}, so the song plays on the Windows default output.", &[&name]) } else { tf("Couldn't switch to {0}, so the song plays on the default output.", &[&name]) }
                });
            }
            web_player::Event::Failed { no_button } => {
                self.wanted = None;
                if self.web_song.take().is_some_and(|clip| self.play_download_instead(&clip)) {
                    return;
                }
                speech::say_error(&if no_button {
                    t("Suno's player didn't offer this song. It may be private to another account, or still being made.")
                } else {
                    t("Suno's player didn't start this song. Try again.")
                });
            }
        }
    }

    pub(crate) fn check_song_ended(&mut self) {
        self.poll_web_player();
        let ended = self.playing.is_some() && self.wanted.is_none() && !self.player.is_loaded() && self.waiting_for_next.is_none() && !self.autoplay_pending;
        if ended && !self.sleeps_after_song() {
            self.step_on(1, true);
        }
    }

    /// The next playable song after the playing one (or the selected one), if it's loaded.
    pub(crate) fn next_song(&self) -> Option<SunoClip> {
        if let Some(queued) = self.up_next().iter().find(|s| s.can_play()) {
            return Some(queued.clone());
        }
        let (key, from) = self.step_from()?;
        let songs = self.find_view(&key)?.songs.as_slice();
        let index = songs.iter().position(|s| s.id == from)?;
        songs[index + 1..].iter().find(|s| s.can_play()).cloned()
    }

    /// Moves through the song; false when nothing is playing.
    pub(crate) fn seek(&mut self, seconds: f64) -> bool {
        if self.playing.is_none() {
            return false;
        }
        let at = self.player.seek_by(seconds);
        speech::say(&format_time(at.as_secs_f64()));
        true
    }

    pub(crate) fn seek_percent(&mut self, part: f64) {
        if let Some(total) = self.player.total() {
            self.seek(total.as_secs_f64() * part);
        }
    }

    /// To this place in the song, from 0 at its start to 1 at its end (a click on the line under the tabs).
    pub(crate) fn seek_to_part(&mut self, part: f64) {
        if let Some(total) = self.player.total() {
            self.seek(total.as_secs_f64() * part - self.player.position().as_secs_f64());
        }
    }

    pub(crate) fn change_volume(&mut self, delta: f32) {
        self.player.set_volume(self.player.volume() + delta);
        self.config.current.audio.default_volume = self.player.volume();
        self.strip.volume.set_value((self.player.volume() * 100.0).round() as i32);
        self.save_settings();
        speech::say(&tf("Volume {0:0}.", &[&(self.player.volume() * 100.0).round()]));
    }

    /// Plays songs this fast from now on, in percent of their own speed. Lasts until Tin Pan closes.
    pub(crate) fn set_playback_speed(&mut self, percent: u32) {
        self.player.set_speed(percent);
        speech::say(&match self.player.speed() {
            NORMAL => t("Normal speed."),
            percent => tf("Speed {0}%.", &[&percent]),
        });
    }

    pub(crate) fn now_playing(&self) {
        let Some(clip) = &self.playing else {
            speech::say_error(&t("Nothing playing."));
            return;
        };
        let place = self.place_in_song();
        let line = if self.player.is_paused() { "Paused: {0}, {1}." } else { "Playing: {0}, {1}." };
        speech::say_error(&tf(line, &[&clip.display_title(), &place]));
    }
}
