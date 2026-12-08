//! Songs Suno is making: the captcha it may want first, the new songs put at the top of your songs, and
//! asking how they are doing until each is ready or has failed.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use quiet_list::Select;
use tinpan_core::clip::SunoClip;
use tinpan_core::create::GenerateRequest;
use tinpan_core::i18n::{plural, t, tf};

use crate::net::Command;
use crate::{App, captcha, speech, with_app};

/// Songs Suno is still making are checked this often, and given up on after this long, as in Tin Pan 1.
pub const WATCH_EVERY: Duration = Duration::from_secs(5);
const GIVE_UP_AFTER: Duration = Duration::from_secs(10 * 60);
const FAILURES_IN_A_ROW: u8 = 5;

impl App {
    /// Suno wants a captcha first: it's passed in a web view here, then the request goes again with its token.
    pub(crate) fn captcha_needed(&mut self, mut request: GenerateRequest, provider: i32, model_takes_voice: Option<bool>, job: bool) {
        log::info!("Captcha required (provider {provider})");
        captcha::solve(&self.frame, provider, move |result| match result {
            Ok((token, used)) => with_app(|app| {
                request.token = Some(token);
                request.token_provider = Some(used);
                app.net.send(Command::Generate { request: Box::new(request), model_takes_voice, job });
            }),
            Err(why) => speech::say(&why),
        });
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
                self.watch_failures += 1;
                if matches!(e, tinpan_core::Error::SignInRequired(_)) || self.watch_failures >= FAILURES_IN_A_ROW {
                    self.watching.clear();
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

/// "Ready: A, B." and, for songs that failed, how many and Suno's reasons, each once; as Tin Pan 1 says it.
pub fn finished_text(clips: &[&SunoClip]) -> String {
    let mut ready: Vec<String> = Vec::new();
    for clip in clips.iter().filter(|c| !c.has_failed()) {
        let title = clip.display_title();
        if !ready.contains(&title) {
            ready.push(title);
        }
    }
    let failed: Vec<&&SunoClip> = clips.iter().filter(|c| c.has_failed()).collect();
    let mut parts = Vec::new();
    if !ready.is_empty() {
        parts.push(tf("Ready: {0}.", &[&ready.join(", ")]));
    }
    for clip in &failed {
        let m = clip.metadata.as_ref();
        log::warn!(
            "Song {} failed: task {}, error_type {}, error_message {}",
            clip.id,
            m.and_then(|m| m.task.as_deref()).unwrap_or("none"),
            m.and_then(|m| m.error_type.as_deref()).unwrap_or("none"),
            m.and_then(|m| m.error_message.as_deref()).unwrap_or("none")
        );
    }
    if !failed.is_empty() {
        let mut reasons: Vec<String> = Vec::new();
        for reason in failed.iter().filter_map(|c| c.failure_reason()) {
            let reason = format!("{}.", reason.trim_end_matches('.'));
            if !reasons.contains(&reason) {
                reasons.push(reason);
            }
        }
        let why = if reasons.is_empty() { t("Suno gave no reason.") } else { reasons.join(" ") };
        parts.push(format!("{} {why}", plural(failed.len() as i64, "{0} song failed.", "{0} songs failed.")));
    }
    parts.join(" ")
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
