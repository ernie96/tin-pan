//! The desktop's Library menu tools that make something new without a song to start from: Make speech,
//! Make sounds, and Make a voice from your singing. Each has the desktop's fields, checks and words.
//! Tin Pan doesn't record: the voice's two recordings are files made with any recorder, chosen on the phone.

use std::path::PathBuf;

use serde_json::{Value, json};
use tinpan_core::Error;
use tinpan_core::create::{self, GenerateRequest, SunoModel};
use tinpan_core::i18n::{t, tf};
use tinpan_core::voice::{Phrase, Singing};
use tinpan_net::{Command, VoiceDetails};

use crate::{State, from_song, plain, say};

/// The requests handled here.
pub const OPS: [&str; 7] = ["speech_form", "speech", "sounds_form", "sounds", "voice_form", "voice_singing", "voice_check"];

/// Speech and Sounds need the plan's models first; the form is asked for again once they're in.
pub const NEEDS_PLAN: [&str; 2] = ["speech_form", "sounds_form"];

/// A voice waiting for the recording of its phrase: what Suno has of the singing, the phrase, the details
/// typed, and which try this is.
pub struct Waiting {
    singing: Box<Singing>,
    phrase: Box<Phrase>,
    details: Box<VoiceDetails>,
    attempt: u8,
}

pub fn asked(op: &str, request: &Value, state: &mut State) -> Result<Value, Error> {
    if NEEDS_PLAN.contains(&op) && state.billing.is_none() {
        state.wanted_form = Some(request.clone());
        state.then.push(Command::Account { say: None });
        return Ok(json!({}));
    }
    let values = &request["values"];
    let text = |id: &str| values[id].as_str().unwrap_or("").trim().to_string();
    let chosen = |id: &str| values[id].as_u64().unwrap_or(0) as usize;
    match op {
        "speech_form" => Ok(speech_form(state)),
        "speech" => {
            let words = text("script");
            if words.is_empty() {
                return Err(Error::api(t("Type the words to speak first.")));
            }
            let gender = match chosen("voice") {
                1 => Some("m"),
                2 => Some("f"),
                _ => None,
            };
            let mut generate = create::speech_request(&words, &text("tone"), values["music"] == true, gender);
            generate.workspace_id = workspace(request);
            let model = models(state).into_iter().find(|m| m.external_key == create::SPEECH_MODEL).unwrap_or_else(|| SunoModel { external_key: create::SPEECH_MODEL.to_string(), ..SunoModel::default() });
            start(t("Making speech."), generate, &model, state)
        }
        "sounds_form" => sounds_form(state),
        "sounds" => {
            let description = text("sound");
            if description.is_empty() {
                return Err(Error::api(t("Describe the sound first.")));
            }
            let typed = text("tempo");
            let bpm = if typed.is_empty() {
                None
            } else {
                Some(typed.parse::<u32>().ok().filter(|b| (1..=300).contains(b)).ok_or_else(|| Error::api(tf("{0} must be between {1} and {2}.", &[&t("Beats a minute"), &1, &300])))?)
            };
            let key = chosen("key").checked_sub(1).and_then(|at| create::SOUND_KEYS.get(at).copied());
            let model_key = request["models"].get(chosen("model")).and_then(Value::as_str).unwrap_or("");
            let Some(model) = create::sound_models(&models(state)).into_iter().find(|m| m.external_key == model_key) else {
                return Err(Error::api(t("Models haven't loaded yet.")));
            };
            let mut generate = create::sound_request(&model.external_key, &description, chosen("kind") == 1, bpm, key);
            generate.workspace_id = workspace(request);
            start(t("Making sounds."), generate, &model, state)
        }
        "voice_form" => voice_form(request["path"].as_str().unwrap_or("")),
        "voice_singing" => voice_singing(request, state),
        "voice_check" => {
            let Some(waiting) = state.voice.take() else { return Ok(json!({})) };
            let path = PathBuf::from(request["path"].as_str().unwrap_or(""));
            if !path.is_file() {
                state.voice = Some(waiting);
                return Err(Error::api(t("Choose the recording of the phrase.")));
            }
            state.then.push(Command::VoiceCheck { singing: waiting.singing, phrase: waiting.phrase, path, details: waiting.details, attempt: waiting.attempt });
            Ok(say(t("Sending the phrase to Suno to check.")))
        }
        other => Err(Error::api(format!("Unknown request: {other}"))),
    }
}

fn models(state: &State) -> Vec<SunoModel> {
    state.billing.as_ref().map(|billing| create::usable(&billing.models)).unwrap_or_default()
}

/// The chosen workspace; None for My Workspace, where new things go anyway.
fn workspace(request: &Value) -> Option<String> {
    let at = request["values"]["workspace"].as_u64().unwrap_or(0) as usize;
    request["workspaces"].get(at).and_then(Value::as_str).filter(|id| *id != "default").map(str::to_string)
}

/// Sent as the desktop's start_job sends it, once the lengths fit the model.
fn start(starting: String, request: GenerateRequest, model: &SunoModel, state: &mut State) -> Result<Value, Error> {
    if let Some(problem) = request.check_lengths(model.limits()) {
        return Err(Error::api(problem));
    }
    state.then.push(Command::Generate { request: Box::new(request), model_takes_voice: model.takes_voice_personas(), job: true });
    Ok(say(starting))
}

fn field(id: &str, label: &str, kind: &str, value: Value) -> Value {
    json!({ "id": id, "label": plain(t(label)), "kind": kind, "value": value })
}

fn choice(id: &str, label: &str, choices: Vec<String>, at: usize) -> Value {
    json!({ "id": id, "label": plain(t(label)), "kind": "choice", "choices": choices, "value": at })
}

fn speech_form(state: &State) -> Value {
    let (workspace, workspaces) = from_song::workspace_choice(state);
    let fields = json!([
        field("script", "_Words to speak", "lines", json!("")),
        field("tone", "_Tone (for example: warm, calm narrator)", "text", json!("")),
        field("music", "With _music under the words", "check", json!(true)),
        choice("voice", "_Voice", vec![t("Let Suno choose"), t("Male"), t("Female")], 0),
        workspace,
        { "kind": "button", "label": t("Make speech"), "request": { "op": "speech", "workspaces": workspaces } },
    ]);
    let intro = t("Suno reads your words aloud in a voice, with music under them or not. It makes two versions, as with songs.");
    json!({ "event": "form", "tab": true, "title": t("Make speech"), "intro": intro, "fields": fields })
}

fn sounds_form(state: &State) -> Result<Value, Error> {
    let plan = models(state);
    if plan.is_empty() {
        return Err(Error::api(t("Models haven't loaded yet.")));
    }
    let models = create::sound_models(&plan);
    if models.is_empty() {
        return Err(Error::api(tf("None of the models on your plan can make {0}.", &[&t("sounds")])));
    }
    let at = models.iter().position(|m| m.is_default).unwrap_or(0);
    let mut keys = vec![t("Let Suno choose")];
    keys.extend(create::SOUND_KEYS.iter().map(|k| k.to_string()));
    let (workspace, workspaces) = from_song::workspace_choice(state);
    let fields = json!([
        field("sound", "_Sound", "lines", json!("")),
        choice("kind", "_Type", vec![t("One-shot"), t("Loop")], 0),
        field("tempo", "_Beats a minute (empty lets Suno choose)", "number", json!("")),
        choice("key", "_Key", keys, 0),
        choice("model", "_Model", models.iter().map(SunoModel::display_name).collect(), at),
        workspace,
        { "kind": "button", "label": t("Make sounds"), "request": { "op": "sounds", "models": models.iter().map(|m| m.external_key.as_str()).collect::<Vec<_>>(), "workspaces": workspaces } },
    ]);
    let intro = t("Makes a sound effect, a sample or a loop from a description, such as rain on a tin roof or a funky drum loop.");
    Ok(json!({ "event": "form", "tab": true, "title": t("Make sounds"), "intro": intro, "fields": fields }))
}

// ── Make a voice from your singing ──────────────────────────────────

/// The form for the recording of the singing just chosen on the phone.
fn voice_form(path: &str) -> Result<Value, Error> {
    if !PathBuf::from(path).is_file() {
        return Err(Error::api(t("Choose the recording of you singing.")));
    }
    let fields = json!([
        field("name", "_Name", "text", json!("")),
        field("description", "_Description (optional)", "lines", json!("")),
        field("styles", "S_tyles it suits (optional)", "text", json!("")),
        { "kind": "button", "label": t("Next"), "request": { "op": "voice_singing", "path": path } },
    ]);
    let intro = t("Makes a voice persona that sings new songs in your voice. Choose a clear recording of you singing, without music, from about 30 seconds to a few minutes. Suno then asks you to record a short phrase to check the voice is yours. The voice stays private.");
    Ok(json!({ "event": "form", "title": t("Make a voice from your singing"), "intro": intro, "fields": fields }))
}

fn voice_singing(request: &Value, state: &mut State) -> Result<Value, Error> {
    let values = &request["values"];
    let text = |id: &str, longest: usize| values[id].as_str().unwrap_or("").trim().chars().take(longest).collect::<String>();
    let path = PathBuf::from(request["path"].as_str().unwrap_or(""));
    if !path.is_file() {
        return Err(Error::api(t("Choose the recording of you singing.")));
    }
    let name = text("name", 100);
    if name.is_empty() {
        return Err(Error::api(t("Give the voice a name.")));
    }
    let Some(Some(seconds)) = tinpan_net::song_source::length_of(&path) else {
        return Err(Error::api(t("Tin Pan can't read that file as audio.")));
    };
    if seconds < 10.0 {
        return Err(Error::api(t("That recording is too short. Sing for at least 10 seconds.")));
    }
    let details = VoiceDetails { name, description: text("description", 500), styles: text("styles", 300) };
    state.then.push(Command::VoiceSinging { path, seconds, details: Box::new(details), language: tinpan_core::i18n::current().to_string() });
    Ok(say(t("Sending your singing to Suno. This can take a minute.")))
}

/// Suno has the singing and a phrase to check it with: the recording of the phrase is chosen next.
pub fn phrase(singing: Box<Singing>, phrase: Box<Phrase>, details: Box<VoiceDetails>, attempt: u8, state: &mut State) -> Value {
    let intro = tf("Suno checks the voice is yours. Record yourself saying this phrase in your own voice, in under 15 seconds, then choose the recording:\n\n{0}", &[&phrase.text]);
    state.voice = Some(Waiting { singing, phrase, details, attempt });
    let rows = [
        json!({ "id": "", "text": intro }),
        json!({ "id": "", "text": plain(t("Recording of you saying the _phrase")), "open": { "op": "voice_check" }, "pick": { "field": "path", "mime": "audio/*" }, "once": true }),
    ];
    json!({ "event": "list", "title": t("Check it's your voice"), "rows": rows })
}

#[cfg(test)]
mod tests {
    use tinpan_core::billing::BillingInfo;

    use super::*;

    fn state() -> State {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        let billing: BillingInfo = serde_json::from_value(json!({ "models": [
            { "external_key": "chirp-x", "name": "v5", "is_default_model": true, "can_use": true, "capabilities": ["all"] },
            { "external_key": "chirp-goose", "name": "Speech", "can_use": true },
        ] }))
        .unwrap();
        state.billing = Some(billing);
        state
    }

    #[test]
    fn speech_needs_words_and_goes_to_sunos_speech_model() {
        let mut state = state();
        let form = asked("speech_form", &json!({}), &mut state).unwrap();
        let mut request = form["fields"].as_array().unwrap().iter().find(|f| f["kind"] == "button").unwrap()["request"].clone();
        request["values"] = json!({ "script": " ", "music": true });
        assert!(asked("speech", &request, &mut state).is_err());
        request["values"] = json!({ "script": "Hello there", "tone": "calm", "music": false, "voice": 2 });
        asked("speech", &request, &mut state).unwrap();
        let Some(Command::Generate { request: sent, job: true, .. }) = state.then.pop() else { panic!("not sent") };
        assert_eq!((sent.model.as_str(), sent.prompt.as_str(), sent.vocal_gender.as_deref(), sent.backing_music), ("chirp-goose", "Hello there", Some("f"), Some(false)));
    }

    #[test]
    fn sounds_check_the_tempo_and_send_the_key_chosen() {
        let mut state = state();
        let form = asked("sounds_form", &json!({}), &mut state).unwrap();
        let mut request = form["fields"].as_array().unwrap().iter().find(|f| f["kind"] == "button").unwrap()["request"].clone();
        request["values"] = json!({ "sound": "rain on a tin roof", "tempo": "400", "model": 0 });
        assert!(asked("sounds", &request, &mut state).is_err(), "beats a minute from 1 to 300");
        request["values"] = json!({ "sound": "rain on a tin roof", "tempo": "90", "key": 1, "kind": 1, "model": 0 });
        asked("sounds", &request, &mut state).unwrap();
        let Some(Command::Generate { request: sent, .. }) = state.then.pop() else { panic!("not sent") };
        assert_eq!(sent.title, "Rain On A Tin Roof");
        assert_eq!(sent.sound_configs, Some(json!({ "user_loop": true, "user_tempo": 90, "user_key": "C" })));
    }

    #[test]
    fn a_voice_needs_a_name_and_a_readable_recording() {
        let mut state = state();
        assert!(voice_form("nowhere.wav").is_err());
        let file = std::env::temp_dir().join(format!("tinpan-voice-test-{}.wav", std::process::id()));
        std::fs::write(&file, [1, 2, 3]).unwrap();
        let path = file.to_string_lossy().to_string();
        let mut request = voice_form(&path).unwrap()["fields"][3]["request"].clone();
        request["values"] = json!({ "name": "" });
        assert!(asked("voice_singing", &request, &mut state).is_err());
        request["values"] = json!({ "name": "Me" });
        assert!(asked("voice_singing", &request, &mut state).is_err(), "not audio");
        assert!(state.then.is_empty());
        let _ = std::fs::remove_file(file);
    }
}
