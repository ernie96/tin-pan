//! Listen for Credits, as the desktop's (listen.rs): Suno's rater profile first when it wants one, then each
//! task opens on a screen of its own (ListenActivity) with its songs and its questions. A rating goes when
//! every question asked has an answer and every song has been heard for the time Suno asks (the app counts
//! that); Suno's Turnstile check is passed first when it wants one.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use tinpan_core::Error;
use tinpan_core::i18n::{t, tf};
use tinpan_core::listen::{Answer, BACKGROUNDS, CREATOR_TYPES, GENRES, LANGUAGES, OTHER, Profile, SETUPS, Task, letter};
use tinpan_net::Command;

use crate::{State, id_part, making, plain, say};

/// The requests handled here.
pub const OPS: [&str; 7] = ["listen_start", "listen_profile", "listen_send", "listen_skip", "listen_release", "listen_check_done", "listen_check_failed"];

/// Listen for Credits' own Turnstile check (captcha_page's provider 3).
const CHECK_PROVIDER: i32 = 3;

/// The task being rated: it, whether Suno wants its check with the rating, and a rating waiting for that
/// check. It stays until the next task comes, in case Suno asks for its check after the rating went.
pub struct Rating {
    task: Task,
    check_due: bool,
    waiting: Option<(BTreeMap<String, Value>, BTreeMap<String, u32>)>,
}

pub fn asked(op: &str, request: &Value, state: &mut State) -> Result<Value, Error> {
    match op {
        "listen_start" => {
            state.then.push(Command::ListenStart);
            Ok(say(t("Getting a song to rate.")))
        }
        "listen_profile" => profile_sent(&request["values"], state),
        "listen_send" => send(request, state),
        "listen_skip" => {
            let rating = state.rating.take().ok_or_else(gone)?;
            state.then.push(Command::ListenSkip { task_id: rating.task.id, listened: listened(request) });
            Ok(json!({}))
        }
        "listen_release" => {
            state.rating = None;
            state.then.push(Command::ListenRelease);
            Ok(json!({}))
        }
        "listen_check_done" => {
            let token = request["token"].as_str().unwrap_or("").to_string();
            let Some(rating) = state.rating.as_mut() else { return Ok(json!({})) };
            let Some((answers, listened)) = rating.waiting.take().filter(|_| !token.is_empty()) else {
                return Ok(say(t("Suno's check wasn't passed, so the rating wasn't sent. You can try again.")));
            };
            state.then.push(Command::ListenSend { task_id: rating.task.id.clone(), answers, listened, check: Some(token) });
            state.rating_sent = true;
            Ok(json!({}))
        }
        // The check wasn't passed: nothing was sent, and the task goes back to Suno to give again.
        _ => {
            state.rating = None;
            state.then.push(Command::ListenRelease);
            Ok(say(t("Suno's check wasn't passed, so the rating wasn't sent. You can try again.")))
        }
    }
}

fn gone() -> Error {
    Error::api(t("That one isn't available any more. Here's another."))
}

/// The seconds the app counted for each song, by the song's key.
fn listened(request: &Value) -> BTreeMap<String, u32> {
    request["listened"].as_object().into_iter().flatten().map(|(key, seconds)| (key.clone(), seconds.as_u64().unwrap_or(0) as u32)).collect()
}

// ── The rater profile ───────────────────────────────────────────────

fn pick(items: &[(&str, &'static str)], current: &str) -> (Vec<String>, usize) {
    let mut names = vec![t("Choose one")];
    names.extend(items.iter().map(|(_, name)| t(name)));
    (names, items.iter().position(|(key, _)| *key == current).map_or(0, |i| i + 1))
}

/// Suno wants the rater profile before the first rating: its own questions, with what was answered before.
pub fn profile_form(known: Option<Profile>) -> Value {
    let known = known.unwrap_or_default();
    let choice = |id: &str, label: &str, (choices, at): (Vec<String>, usize)| json!({ "id": id, "label": plain(t(label)), "kind": "choice", "choices": choices, "value": at });
    let check = |id: String, label: &str, value: bool| json!({ "id": id, "label": t(label), "kind": "check", "value": value });
    let mut fields = vec![
        choice("creator", "_Which describes you best?", pick(&CREATOR_TYPES, &known.creator_type)),
        choice("background", "Your _musical background", pick(&BACKGROUNDS, &known.musical_background)),
        choice("setup", "What you _listen on", pick(&SETUPS, &known.listening_setup)),
        json!({ "kind": "heading", "label": t("Genres you know well") }),
    ];
    fields.extend(GENRES.iter().map(|(key, name)| check(format!("genre_{key}"), name, known.genres.iter().any(|g| g == key))));
    fields.push(json!({ "id": "other_genres", "label": plain(t("_Other genres")), "kind": "text", "value": known.other_genres }));
    fields.push(json!({ "kind": "heading", "label": t("Languages you speak fluently") }));
    fields.extend(LANGUAGES.iter().map(|(key, name)| check(format!("language_{key}"), name, known.languages.iter().any(|l| l == key))));
    fields.push(json!({ "id": "other_languages", "label": plain(t("Other lan_guages")), "kind": "text", "value": known.other_languages }));
    fields.push(json!({ "kind": "button", "label": t("Save and continue"), "request": { "op": "listen_profile" } }));
    let intro = t("Before the first rating, Suno asks about you as a listener, so it can give you songs you can judge. You can change this later.");
    json!({ "event": "form", "title": t("About you as a listener"), "intro": intro, "fields": fields })
}

fn profile_sent(values: &Value, state: &mut State) -> Result<Value, Error> {
    let chosen = |id: &str, items: &[(&str, &str)]| values[id].as_u64().and_then(|i| (i as usize).checked_sub(1)).and_then(|i| items.get(i)).map_or(String::new(), |(key, _)| key.to_string());
    let ticked = |prefix: &str, items: &[(&str, &str)]| items.iter().filter(|(key, _)| values[format!("{prefix}{key}")] == true).map(|(key, _)| key.to_string()).collect();
    let text = |id: &str| values[id].as_str().unwrap_or("").trim().to_string();
    let profile = Profile {
        creator_type: chosen("creator", &CREATOR_TYPES),
        musical_background: chosen("background", &BACKGROUNDS),
        listening_setup: chosen("setup", &SETUPS),
        genres: ticked("genre_", &GENRES),
        other_genres: text("other_genres"),
        languages: ticked("language_", &LANGUAGES),
        other_languages: text("other_languages"),
    };
    if !profile.is_complete() {
        return Err(Error::api(t("Suno needs an answer to each question, and at least one genre and one language.")));
    }
    state.then.push(Command::ListenSaveProfile { profile: Box::new(profile) });
    Ok(say(t("Getting a song to rate.")))
}

// ── A task ──────────────────────────────────────────────────────────

/// A task to rate: its songs written where the app plays them from, and the screen to rate it on.
pub fn task(task: Task, songs: Vec<Vec<u8>>, check_due: bool, state: &mut State) -> Value {
    let dir = state.song_dir.join("listen");
    let _ = std::fs::remove_dir_all(&dir);
    let mut shown_songs = Vec::new();
    for (i, (song, data)) in task.songs.iter().zip(songs).enumerate() {
        let path = dir.join(format!("{}-{}", i, id_part(&song.key)));
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, data)) {
            log::warn!("Listen for Credits: a song wasn't written: {e}");
            state.then.push(Command::ListenRelease);
            return say(t("Something went wrong. Details are in the log."));
        }
        // As the phone's player takes it (a WAV on iOS).
        let path = crate::for_this_phone(path);
        shown_songs.push(json!({ "key": song.key, "label": plain(tf("Song _{0}: play or pause", &[&letter(i)])), "letter": letter(i), "path": path }));
    }
    let mut intro = vec![task.question.clone(), task.instructions.clone()];
    intro.push(tf("Listen to each song for at least {0} seconds, answer the questions, then Send rating.", &[&task.min_listen_seconds]));
    if let Some(credits) = task.credits {
        intro.push(tf("This one earns {0} credits.", &[&credits]));
    }
    let questions: Vec<Value> = task
        .questions
        .iter()
        .map(|q| {
            let label = if q.description.is_empty() { q.label.clone() } else { format!("{}: {}", q.label, q.description) };
            let (kind, choices) = match &q.answer {
                Answer::One(choices) => ("one", choices.as_slice()),
                Answer::Many(choices) => ("many", choices.as_slice()),
                Answer::Text => ("text", &[][..]),
            };
            json!({
                "key": q.key,
                "label": label,
                "kind": kind,
                "choices": choices.iter().map(|c| json!({ "label": c.label, "value": c.value })).collect::<Vec<_>>(),
                "allow_other": q.allow_other,
                "other_label": tf("Other, for {0}:", &[&q.label]),
                "shown_when": q.shown_when.as_ref().map(|(key, values)| json!({ "key": key, "values": values })),
            })
        })
        .collect();
    // The rating before it went: said on this screen, which is in front when Suno's answer comes.
    let said = if std::mem::take(&mut state.rating_sent) { t("Rating sent.") } else { String::new() };
    let event = json!({
        "event": "listen_task",
        "said": said,
        "title": t("Listen for Credits"),
        "intro": intro.into_iter().filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n\n"),
        "songs": shown_songs,
        "min_seconds": task.min_listen_seconds,
        "questions": questions,
        "other": OTHER,
        "texts": {
            "not_answered": t("Not answered"),
            "other": t("Other"),
            "send": plain(t("_Send rating")),
            "skip": plain(t("S_kip this one")),
            "heard": t("Song {0} has been heard long enough."),
            "didnt_play": t("That song didn't play."),
        },
    });
    state.rating = Some(Rating { task, check_due, waiting: None });
    event
}

/// The answers as Suno takes them, or why not yet: each question asked needs one when it's required, and
/// "Other" needs its words. `values`: each question's chosen values; `others`: the words for Other.
fn answers(task: &Task, values: &Value, others: &Value) -> Result<BTreeMap<String, Value>, Error> {
    let chosen: BTreeMap<String, Vec<String>> = task
        .questions
        .iter()
        .map(|q| (q.key.clone(), values[&q.key].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::trim).filter(|v| !v.is_empty()).map(str::to_string).collect()))
        .collect();
    let mut out = BTreeMap::new();
    for q in task.questions.iter().filter(|q| q.is_shown(&chosen)) {
        let values = chosen.get(&q.key).cloned().unwrap_or_default();
        if values.is_empty() {
            if q.required {
                return Err(Error::api(tf("Answer {0} first.", &[&q.label])));
            }
            continue;
        }
        if values.iter().any(|v| v == OTHER) {
            let words = others[&q.key].as_str().unwrap_or("").trim().to_string();
            if words.is_empty() {
                return Err(Error::api(tf("Say what Other means for {0} first.", &[&q.label])));
            }
            out.insert(format!("{}_other", q.key), Value::String(words));
        }
        let value = match q.answer {
            Answer::Many(_) => Value::Array(values.into_iter().map(Value::String).collect()),
            _ => Value::String(values.into_iter().next().unwrap_or_default()),
        };
        out.insert(q.key.clone(), value);
    }
    Ok(out)
}

fn send(request: &Value, state: &mut State) -> Result<Value, Error> {
    let rating = state.rating.as_mut().ok_or_else(gone)?;
    let min = rating.task.min_listen_seconds;
    let heard = listened(request);
    if let Some((i, _)) = rating.task.songs.iter().enumerate().find(|(_, song)| heard.get(&song.key).copied().unwrap_or(0) < min) {
        return Err(Error::api(tf("Listen to song {0} for at least {1} seconds first.", &[&letter(i), &min])));
    }
    let found = answers(&rating.task, &request["values"], &request["others"])?;
    if rating.check_due {
        // Suno's check first; the rating goes with its token.
        rating.waiting = Some((found, heard));
        return Ok(making::captcha_event(CHECK_PROVIDER, "listen_check_done", "listen_check_failed"));
    }
    state.then.push(Command::ListenSend { task_id: rating.task.id.clone(), answers: found, listened: heard, check: None });
    state.rating_sent = true;
    Ok(json!({ "event": "listen_sent" }))
}

/// Suno wants its check with this rating after all: passed first, then the rating goes again.
pub fn check_needed(task_id: &str, answers: BTreeMap<String, Value>, listened: BTreeMap<String, u32>, state: &mut State) -> Value {
    let Some(rating) = state.rating.as_mut().filter(|rating| rating.task.id == task_id) else {
        return say(t("Suno's check wasn't passed, so the rating wasn't sent. You can try again."));
    };
    rating.waiting = Some((answers, listened));
    making::captcha_event(CHECK_PROVIDER, "listen_check_done", "listen_check_failed")
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use tinpan_core::listen::{Choice, Question, Song};

    use super::*;

    fn rated(name: &str, check_due: bool) -> State {
        let question = |key: &str, required: bool, shown_when: Option<(String, Vec<String>)>| Question {
            key: key.into(),
            label: key.to_uppercase(),
            description: String::new(),
            answer: Answer::One(vec![Choice { value: "a".into(), label: "A".into() }, Choice { value: "b".into(), label: "B".into() }]),
            required,
            allow_other: true,
            shown_when,
        };
        let task = Task {
            id: "t1".into(),
            question: "Which is better?".into(),
            instructions: String::new(),
            songs: vec![Song { key: "a".into(), url: String::new() }, Song { key: "b".into(), url: String::new() }],
            questions: vec![question("best", true, None), question("why", true, Some(("best".into(), vec!["b".into()])))],
            min_listen_seconds: 20,
            credits: Some(2.0),
        };
        let mut state = State::new(std::env::temp_dir().join(format!("tinpan-listen-{name}-{}", std::process::id())), PathBuf::new());
        let event = super::task(task, vec![vec![1], vec![2]], check_due, &mut state);
        assert_eq!(event["event"], "listen_task");
        assert!(Path::new(event["songs"][1]["path"].as_str().unwrap()).is_file(), "the songs are where the app plays them from");
        state
    }

    #[test]
    fn a_rating_needs_each_song_heard_and_each_question_asked_answered() {
        let mut state = rated("answers", false);
        let heard = json!({ "a": 20, "b": 20 });
        assert!(send(&json!({ "listened": { "a": 20, "b": 5 }, "values": { "best": ["a"] } }), &mut state).is_err(), "song B not heard long enough");
        assert!(send(&json!({ "listened": heard, "values": {} }), &mut state).is_err(), "Best not answered");
        assert!(send(&json!({ "listened": heard, "values": { "best": ["b"] } }), &mut state).is_err(), "Why is asked once Best is B");
        assert!(send(&json!({ "listened": heard, "values": { "best": ["b"], "why": [OTHER] }, "others": {} }), &mut state).is_err(), "Other needs words");
        let sent = send(&json!({ "listened": heard, "values": { "best": ["b"], "why": [OTHER] }, "others": { "why": "warmer" } }), &mut state).unwrap();
        assert_eq!(sent["event"], "listen_sent");
        let Some(Command::ListenSend { answers, check: None, .. }) = state.then.pop() else { panic!("nothing was sent") };
        assert_eq!((&answers["best"], &answers["why_other"]), (&json!("b"), &json!("warmer")));
        // Suno asks for its check after the rating went: it's passed, then the rating goes again.
        let check = check_needed("t1", answers, BTreeMap::new(), &mut state);
        assert_eq!(check["event"], "captcha");
        let _ = std::fs::remove_dir_all(&state.song_dir);
    }

    #[test]
    fn a_rating_waits_for_sunos_check_when_one_is_due() {
        let mut state = rated("check", true);
        let check = send(&json!({ "listened": { "a": 30, "b": 30 }, "values": { "best": ["a"] } }), &mut state).unwrap();
        assert_eq!((&check["event"], &check["done_op"]), (&json!("captcha"), &json!("listen_check_done")));
        assert!(state.then.is_empty());
        asked("listen_check_done", &json!({ "token": "tok" }), &mut state).unwrap();
        assert!(matches!(state.then.pop(), Some(Command::ListenSend { check: Some(token), .. }) if token == "tok"));
        let _ = std::fs::remove_dir_all(&state.song_dir);
    }

    #[test]
    fn the_profile_needs_every_answer_and_a_genre_and_a_language() {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        let form = profile_form(None);
        assert!(form["fields"].as_array().unwrap().iter().all(|f| !f["label"].as_str().unwrap_or("").contains('_')));
        assert!(profile_sent(&json!({ "creator": 1, "background": 1, "setup": 1 }), &mut state).is_err(), "no genre or language");
        let mut values = json!({ "creator": 1, "background": 1, "setup": 1 });
        values[format!("genre_{}", GENRES[0].0)] = json!(true);
        values[format!("language_{}", LANGUAGES[0].0)] = json!(true);
        profile_sent(&values, &mut state).unwrap();
        assert!(matches!(state.then.pop(), Some(Command::ListenSaveProfile { .. })));
    }
}
