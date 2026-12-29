//! The desktop's Playback menu, for the phone: the app plays (Playback.kt), and this gives it its words and
//! the lines of a song's timed lyrics. The entries' requests are the app's own (`seek_percent`, `restart`,
//! `resume`, `now_playing`, `up_next`, `queue_clear`, `live_lyrics`, `all_lyric_lines`, `speed`, `sleep`), as are Add
//! to queue and Play next on a song: the queue and where a song is are the app's. It asks for the lists of speeds and
//! of times to sleep (`speeds`, `sleep_times`) with what's set now.

use std::time::Duration;

use serde_json::{Value, json};
use tinpan_core::clip::SunoClip;
use tinpan_core::i18n::{t, tf};
use tinpan_core::lyrics::{AlignedWord, lines_from, spoken, with_untimed_lines};
use tinpan_core::sleep::{self, When};
use tinpan_net::Command;
use tinpan_net::speed::{FASTEST, NORMAL, SLOWEST, STEP};

use crate::{State, plain};

/// The Playback menu as a list; each entry stays, so several can be used one after another. An iPhone chooses where
/// sound goes itself (`iphone`), so it has one entry for that and no second output to switch to.
pub fn menu(iphone: bool) -> Value {
    let row = |label: &str, request: Value| json!({ "id": "", "text": plain(t(label)), "open": request });
    let mut rows = vec![
        row("_What's playing", json!({ "op": "now_playing" })),
        row("Bac_k 10 percent", json!({ "op": "seek_percent", "by": -10 })),
        row("Forwar_d 10 percent", json!({ "op": "seek_percent", "by": 10 })),
        row("Back to the s_tart", json!({ "op": "restart" })),
        row("_Resume where I left off", json!({ "op": "resume" })),
        row("Up next", json!({ "op": "up_next" })),
        row("Clear Up ne_xt", json!({ "op": "queue_clear" })),
        row("Pla_yback speed", json!({ "op": "speeds" })),
        row("Sleep t_imer...", json!({ "op": "sleep_times" })),
        row("Read _lyrics as they're sung, on or off", json!({ "op": "live_lyrics" })),
        row("Read hu_ms and backing vocals too, on or off", json!({ "op": "all_lyric_lines" })),
        // The outputs are the phone's, so choosing and switching are the app's.
        row("_Audio output...", json!({ "op": "output" })),
    ];
    if !iphone {
        rows.push(row("Se_cond audio output...", json!({ "op": "second_output" })));
        rows.push(row("Switc_h to the other output", json!({ "op": "toggle_output" })));
    }
    json!({ "event": "list", "title": t("Playback"), "rows": rows })
}

/// The speeds as a list, which closes once one is picked; `now` is the one songs play at.
pub fn speeds(now: Option<u64>) -> Value {
    let rows: Vec<Value> = (SLOWEST..=FASTEST).step_by(STEP as usize).map(|percent| {
        let (text, said) = if percent == NORMAL { (plain(t("_Normal speed")), t("Normal speed.")) } else { (format!("{percent}%"), tf("Speed {0}%.", &[&percent])) };
        let text = if now == Some(percent.into()) { format!("{text}, {}", t("chosen")) } else { text };
        json!({ "id": percent.to_string(), "text": text, "open": { "op": "speed", "percent": percent, "said": said }, "once": true })
    }).collect();
    json!({ "event": "list", "title": plain(t("Pla_yback speed")), "rows": rows, "select": now.map(|percent| percent.to_string()) })
}

/// The sleep timer's times as a list, which closes once one is picked. `left` is how many seconds are left of the one
/// that's on; at a song's end it's that one that's on.
pub fn sleep_times(left: Option<u64>, at_song_end: bool) -> Value {
    let now = match left {
        _ if at_song_end => When::SongEnd,
        Some(left) => When::In(Duration::from_secs(left)),
        None => When::Never,
    };
    let rows: Vec<Value> = sleep::choices(now).into_iter().map(|(when, text)| {
        let mut request = json!({ "op": "sleep", "said": sleep::said(when) });
        match when {
            When::Never => {}
            When::In(time) => request["seconds"] = time.as_secs().into(),
            When::SongEnd => request["song_end"] = true.into(),
        }
        json!({ "id": "", "text": text, "open": request, "once": true })
    }).collect();
    let mut list = json!({ "event": "list", "title": t("Sleep timer"), "rows": rows });
    if matches!(now, When::In(_)) {
        list["said"] = sleep::label(now).into();
    }
    list
}

/// The playing song's timed lyrics are asked for; `all_lines` adds the written lines Suno didn't time.
pub fn ask(clip: SunoClip, all_lines: bool, state: &mut State) {
    state.then.push(Command::TimedLyrics { clip_id: clip.id.clone() });
    state.timed_for = Some((clip, all_lines));
}

/// The lines, each with when it starts, as they're to be said; none for a song no longer asked about.
pub fn lines(clip_id: &str, words: &[AlignedWord], state: &mut State) -> Option<Value> {
    let (clip, all_lines) = state.timed_for.take_if(|(clip, _)| clip.id == clip_id)?;
    let mut lines = lines_from(words);
    if all_lines && let Some(written) = clip.lyrics() {
        lines = with_untimed_lines(lines, written, clip.duration());
    }
    let lines: Vec<Value> = lines.iter().map(|line| json!({ "start": line.start, "text": spoken(&line.text) })).collect();
    Some(json!({ "event": "timed_lyrics", "id": clip_id, "lines": lines }))
}

/// The words the app says for these, translated.
pub fn texts() -> Value {
    json!({
        // The line over the player's buttons: the song, and whether it's playing.
        "playing_song": t("Playing, {0}"),
        "paused_song": t("Paused, {0}"),
        "didnt_play": t("That song didn't play."),
        "end_of_list": t("End of list."),
        "up_next": t("Up next"),
        "remove_from_queue": t("Remove from Up next"),
        "plays_next": t("{0} plays next."),
        "added_to_queue": t("Added {0} to Up next."),
        "removed_from_queue": t("Removed {0} from Up next."),
        "queue_empty": t("Up next is empty."),
        "queue_cleared": t("Up next cleared."),
        "cant_play_yet": t("{0} can't be played yet."),
        "nothing_to_resume": t("Nothing to resume yet."),
        "resuming": t("Resuming {0} at {1}."),
        "first_song": t("First song."),
        "playing_at": t("Playing: {0}, {1}."),
        "paused_at": t("Paused: {0}, {1}."),
        "of": t("{0} of {1}"),
        "at_speed": t("{0}, speed {1}%"),
        "sleep_paused": t("The sleep timer paused the song."),
        "sleep_stopped": t("The sleep timer stopped the music."),
        "lyrics_on": t("Lyrics will be read as they're sung."),
        "lyrics_off": t("Lyrics won't be read as they're sung."),
        "all_lines_on": t("Hums and backing vocals will be read too."),
        "all_lines_off": t("Only the lines Suno timed will be read."),
        "no_timed_lyrics": t("This song has no timed lyrics."),
        // Audio output, as the desktop's, without its key.
        "output_title": t("Audio output"),
        "second_output_title": plain(t("Se_cond audio output...")).trim_end_matches('.').to_string(),
        "default_output": t("Default output"),
        "phone_speaker": t("Phone speaker"),
        "headphones": t("Headphones"),
        "none": t("None"),
        "chosen": t("chosen"),
        "not_connected": t("not connected"),
        "playing_on": t("Playing on {0}."),
        "second_output_is": t("Second output: {0}."),
        "no_second_output": t("No second output."),
        "second_output_first": t("Choose a second output first: Playback menu, Second audio output."),
        "output_fell_back": t("{0} can't be used right now, so songs play on the default output."),
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn word(word: &str, start: f64) -> AlignedWord {
        AlignedWord { word: word.into(), start, end: start + 0.5 }
    }

    #[test]
    fn timed_lyrics_come_as_lines_for_the_song_asked_about_only() {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        let clip = SunoClip::from_value(&json!({ "id": "abc", "title": "Rain", "status": "complete" })).unwrap();
        ask(clip, false, &mut state);
        assert!(matches!(state.then.pop(), Some(Command::TimedLyrics { .. })));
        assert!(lines("other", &[word("La\n", 1.0)], &mut state).is_none(), "not the song asked about");
        let event = lines("abc", &[word("Rain ", 1.0), word("falls\n", 1.5), word("Again\n", 4.0)], &mut state).unwrap();
        let shown = event["lines"].as_array().unwrap();
        assert_eq!(shown.len(), 2);
        assert_eq!(shown[1]["start"], 4.0);
        assert!(state.timed_for.is_none(), "answered once");
        assert!(menu(false)["rows"].as_array().unwrap().iter().all(|r| !r["text"].as_str().unwrap().contains('_')));
    }

    fn chosen(list: &Value) -> Vec<&str> {
        list["rows"].as_array().unwrap().iter().filter_map(|row| row["text"].as_str().unwrap().strip_suffix(", chosen")).collect()
    }

    #[test]
    fn a_speed_is_picked_from_a_list_that_says_the_one_now() {
        let list = speeds(Some(120));
        assert_eq!((chosen(&list), list["select"].as_str()), (vec!["120%"], Some("120")));
        let rows = list["rows"].as_array().unwrap();
        assert_eq!((rows.len(), rows[0]["open"]["percent"].as_u64(), rows[15]["open"]["percent"].as_u64()), (16, Some(50), Some(200)));
        assert_eq!(rows[3]["open"]["said"], "Speed 80%.");
        assert_eq!((rows[5]["text"].as_str(), rows[5]["open"]["said"].as_str()), (Some("Normal speed"), Some("Normal speed.")));
    }

    #[test]
    fn the_sleep_timer_says_what_is_left_and_what_was_picked() {
        let off = sleep_times(None, false);
        assert_eq!((chosen(&off), off.get("said")), (vec!["Off"], None));
        let running = sleep_times(Some(61), false);
        assert_eq!((chosen(&running), running["said"].as_str()), (vec![], Some("Pause the music (2 minutes left now)")));
        let rows = running["rows"].as_array().unwrap();
        assert_eq!(rows[3]["open"], json!({ "op": "sleep", "seconds": 900, "said": "The music pauses in 15 minutes." }));
        assert_eq!(chosen(&sleep_times(None, true)), ["When this song ends"]);
        assert_eq!(rows.last().unwrap()["open"]["song_end"], true);
    }
}
