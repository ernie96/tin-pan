//! Songs Suno is making: the captcha it may want first, the new songs put at the top of your songs, and
//! asking how they are doing until each is ready or has failed.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use quiet_list::Select;
use tinpan_core::clip::SunoClip;
use tinpan_core::create::{GenerateRequest, finished_text};
use tinpan_core::i18n::{plural, t};

use crate::net::Command;
use crate::{App, captcha, speech};

/// Songs Suno is still making are checked this often, and given up on after this long, as in Tin Pan 1.
pub const WATCH_EVERY: Duration = Duration::from_secs(5);
const GIVE_UP_AFTER: Duration = Duration::from_secs(10 * 60);
const FAILURES_IN_A_ROW: u8 = 5;

/// The songs that wait for the captcha being passed for another.
type Waiting = Rc<RefCell<Vec<Command>>>;

thread_local! {
    /// While a song's captcha is being passed: the songs that need one too.
    static WAITING_FOR_CAPTCHA: RefCell<Option<Waiting>> = const { RefCell::new(None) };
}

impl App {
    /// Suno wants a captcha first: it's passed in a web view here, then the request goes again with its token.
    /// One at a time: songs that need one meanwhile (several takes) wait for it and then ask Suno again, which
    /// may not want another. If it isn't passed, none of them is made.
    pub(crate) fn captcha_needed(&mut self, mut request: GenerateRequest, provider: i32, model_takes_voice: Option<bool>, job: bool) {
        log::info!("Captcha required (provider {provider})");
        let song = move |request| Command::Generate { request: Box::new(request), model_takes_voice, job };
        if let Some(waiting) = WAITING_FOR_CAPTCHA.with_borrow(Clone::clone) {
            waiting.borrow_mut().push(song(request));
            return;
        }
        let waiting = Waiting::default();
        WAITING_FOR_CAPTCHA.set(Some(waiting.clone()));
        // Sent directly, not through the app, which may be busy with a dialog when the captcha is passed.
        let commands = self.net.sender();
        captcha::solve(&self.frame, provider, move |result| {
            // Signed out since: the songs were for that account. Another captcha may be up for the new one.
            if !WAITING_FOR_CAPTCHA.with_borrow(|now| now.as_ref().is_some_and(|now| Rc::ptr_eq(now, &waiting))) {
                return;
            }
            WAITING_FOR_CAPTCHA.set(None);
            match result {
                Ok((token, used)) => {
                    request.token = Some(token);
                    request.token_provider = Some(used);
                    for command in std::iter::once(song(request)).chain(waiting.take()) {
                        commands.send(command);
                    }
                }
                Err(why) => speech::say_error(&why),
            }
        });
    }

    /// Signing out drops the songs waiting for a captcha.
    pub(crate) fn drop_songs_waiting_for_captcha(&self) {
        WAITING_FOR_CAPTCHA.set(None);
    }

    /// Suno started the songs: they go to the top of your songs and are followed until they're ready.
    pub(crate) fn songs_started(&mut self, clips: Vec<SunoClip>, job: bool) {
        let count = clips.len();
        self.upsert_songs(&clips);
        self.watch(&clips);
        speech::say_quietly(&match (job, count) {
            (true, 0) => t("Suno accepted it. New songs will show up when you refresh."),
            (true, 1) => t("Started. You'll hear when it's ready."),
            (true, _) => t("Started. You'll hear when they're ready."),
            (false, _) => plural(count as i64, "Making {0} song. You'll hear when it's ready.", "Making {0} songs. You'll hear when they're ready."),
        });
        self.net.send(Command::Account { say: None });
    }

    /// New songs go at the top of your songs; ones already shown are brought up to date wherever they are.
    pub(crate) fn upsert_songs(&mut self, clips: &[SunoClip]) {
        for clip in clips.iter().rev() {
            if self.find_song(&clip.id).is_some() {
                self.each_copy(&clip.id, |s| *s = clip.clone());
            } else {
                self.library().songs.insert(0, clip.clone());
            }
        }
        self.refresh_rows(Select::Keep);
    }

    /// Follows songs Suno is still making ("streaming" can play, but only "complete" is the finished song).
    pub(crate) fn watch(&mut self, clips: &[SunoClip]) {
        for clip in clips.iter().filter(|c| !c.is_complete() && !c.has_failed()) {
            self.watching.entry(clip.id.clone()).or_insert_with(Instant::now);
        }
    }

    /// Every few seconds: how the songs being made are doing.
    pub(crate) fn check_watched(&mut self) {
        self.track_resume();
        self.watching.retain(|_, since| since.elapsed() < GIVE_UP_AFTER);
        if self.watching.is_empty() || !self.signed_in || self.checking_watched {
            return;
        }
        self.checking_watched = true;
        self.net.send(Command::CheckSongs { ids: self.watching.keys().cloned().collect() });
    }

    pub(crate) fn watched_checked(&mut self, result: Result<Vec<SunoClip>, tinpan_core::Error>) {
        self.checking_watched = false;
        let clips = match result {
            Ok(clips) => {
                self.watch_failures = 0;
                clips
            }
            Err(e) => {
                log::warn!("Checking on new songs failed: {e}");
                // A lost connection or a busy Suno passes; the songs are still given up on after GIVE_UP_AFTER.
                if !e.may_pass() {
                    self.watch_failures += 1;
                }
                if matches!(e, tinpan_core::Error::SignInRequired(_)) || self.watch_failures >= FAILURES_IN_A_ROW {
                    self.watching.clear();
                    self.watch_failures = 0;
                }
                return;
            }
        };
        self.upsert_songs(&clips);
        let finished: Vec<&SunoClip> = clips.iter().filter(|c| c.is_complete() || c.has_failed()).collect();
        for clip in &finished {
            self.watching.remove(&clip.id);
        }
        if !finished.is_empty() {
            speech::say_quietly(&finished_text(&finished));
        }
    }
}

/// Songs being made, and since when.
pub type Watching = HashMap<String, Instant>;

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str, title: &str, status: &str) -> SunoClip {
        SunoClip { id: id.into(), title: Some(title.into()), status: Some(status.into()), ..SunoClip::default() }
    }

    #[test]
    fn finished_songs_are_said_once_each() {
        let (a, b, c) = (song("1", "Rain", "complete"), song("2", "Rain", "complete"), song("3", "Sun", "error"));
        let text = finished_text(&[&a, &b, &c]);
        assert!(text.starts_with("Ready: Rain. 1 song failed."), "{text}");
    }
}
