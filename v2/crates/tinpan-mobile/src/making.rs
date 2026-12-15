//! Create a song: the form, sending it, and following the new songs until Suno has finished them.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tinpan_core::Error;
use tinpan_core::captcha_page as page;
use tinpan_core::clip::SunoClip;
use tinpan_core::create::{self, GenerateRequest, Mode, SunoModel, finished_text};
use tinpan_core::i18n::{plural, t, tf};
use tinpan_core::obfuscate::{self, ObfuscationMode};
use tinpan_net::{Command, Network};

use crate::{State, failure, from_song, plain, say, song, writing};

/// How often songs being made are asked about, how long for, and how many failed asks end it.
pub const CHECK_EVERY: Duration = Duration::from_secs(5);
const GIVE_UP_AFTER: Duration = Duration::from_secs(10 * 60);
const FAILURES_IN_A_ROW: u8 = 5;

fn models(state: &State) -> Vec<SunoModel> {
    state.billing.as_ref().map(|billing| create::usable(&billing.models)).unwrap_or_default()
}

/// Where the app keeps the MIDI file chosen for a melody, under its files folder.
pub const MIDI_FOLDER: &str = "midi";

/// The Create form, in the desktop window's order and words: one form, laid out like Cover's, filled in as it
/// was last sent. A field is `text`, `lines`, `number`, `check` or `choice`; a `button` sends its request with
/// every field's value.
pub fn form(state: &State) -> Value {
    let models = models(state);
    if models.is_empty() {
        return say(t("Models haven't loaded yet."));
    }
    let was = |id: &str, new: Value| state.create_values.get(id).cloned().unwrap_or(new);
    let field = |id: &str, label: &str, kind: &str, new: Value| json!({ "id": id, "label": plain(t(label)), "kind": kind, "value": was(id, new) });
    let choice = |id: &str, label: &str, choices: Vec<String>, at: Value| json!({ "id": id, "label": plain(t(label)), "kind": "choice", "choices": choices, "value": at });
    // The persona and workspace ids behind the lists' lines go with the request, as they were when it opened.
    let (mut persona, personas) = from_song::persona_choice(state);
    // Chosen again by id, so a persona made or deleted meanwhile can't swap one for another.
    let chosen_persona = state.create_persona.as_deref().and_then(|id| personas.iter().position(|p| *p == id)).map_or(0, |at| at + 1);
    persona["value"] = json!(chosen_persona);
    let (mut workspace, workspaces) = from_song::workspace_choice(state);
    let chosen_workspace = state.create_workspace.as_deref().and_then(|id| workspaces.iter().position(|w| *w == id)).unwrap_or(0);
    workspace["value"] = json!(chosen_workspace);
    let create = json!({ "kind": "button", "label": plain(t("_Create")), "request": { "op": "create", "personas": personas, "workspaces": workspaces } });
    let names: Vec<String> = models.iter().map(SunoModel::display_name).collect();
    let takes = vec![t("1 take (2 songs)"), t("2 takes (4 songs)"), t("3 takes (6 songs)"), t("5 takes (10 songs)")];
    // The MIDI file is chosen on the phone and kept in the app's own folder; the box holds its name.
    let midi_pick = json!({ "kind": "button", "label": plain(t("Choose a MIDI file fo_r the melody...")).replace("...", ""),
        "pick": { "mime": "audio/midi", "folder": MIDI_FOLDER, "field": "midi", "said": t("The MIDI file is chosen. Describe the song, then Create.") } });
    let no_midi = json!({ "kind": "button", "label": plain(t("No MIDI file")), "stay": true, "fill": { "fields": { "midi": "" }, "if_empty": {}, "said": t("No MIDI file.") }, "request": {} });
    json!({
        "event": "form",
        // Opens as a tab of its own that stays after sending, so variations can be made one after another.
        "tab": true,
        "title": t("Create a song"),
        "fields": [
            field("description", "_Description: Suno writes the words from it (leave empty to use your own lyrics)", "lines", json!("")),
            json!({ "id": "midi", "label": plain(t("Melody from a MIDI file, with a description (optional)")), "kind": "text", "read_only": true, "value": was("midi", json!("")) }),
            midi_pick,
            no_midi,
            field("title", "_Title", "text", json!("")),
            field("lyrics", "_Lyrics: your own words (leave empty for Suno's)", "lines", json!("")),
            choice("obfuscate", "Lyrics obfuscation", obfuscate::choices(), was("obfuscate", json!(0))),
            field("topic", "_Generate lyrics about (a topic)", "text", json!("")),
            writing::button("Write l_yrics", json!({ "op": "write_lyrics" })),
            writing::button("Lyrics drafts...", json!({ "op": "lyrics_drafts" })),
            field("cowrite", "What to c_hange in the lyrics (for example: make the chorus rhyme)", "text", json!("")),
            writing::button("Rewrite my lyrics _now", json!({ "op": "cowrite", "into": "create" })),
            writing::button("Back to my w_ords", json!({ "op": "lyrics_back" })),
            field("instrumental", "_Instrumental (no singing)", "check", json!(false)),
            field("mumble", "M_umble: sing sounds instead of words", "check", json!(false)),
            field("style", "_Style", "text", json!("")),
            writing::boost_button(),
            writing::ideas_button(),
            field("exclude", "_Exclude styles", "text", json!("")),
            field("suno_weirdness", "Let Suno choose the weirdness", "check", json!(true)),
            field("weirdness", "_Weirdness", "number", json!("50")),
            field("suno_influence", "Let Suno choose the style influence", "check", json!(true)),
            field("influence", "Style in_fluence", "number", json!("50")),
            choice("variety", "Variety (v6 and later)", create::variety_choices(), was("variety", json!(0))),
            field("my_taste", "Use my taste (Suno shapes the song by what you make and like)", "check", json!(false)),
            field("taste_lyrics", "Use my taste for the lyrics too", "check", json!(false)),
            field("newer_mode", "Suno's newer description mode, as on its Create page (off for the older one)", "check", json!(true)),
            choice("length", "Song length, with your own lyrics (v6 and later)", create::length_choices(), was("length", json!(0))),
            choice("model", "_Model", names, json!(create::starting_model(&models, &state.last_model))),
            persona,
            field("persona_id", "Or type _a persona ID", "text", json!("")),
            choice("voice", "_Voice", vec![t("Any voice"), t("Male vocals"), t("Female vocals")], was("voice", json!(0))),
            field("max_mode", "Ma_x mode (Suno's highest quality)", "check", json!(false)),
            choice("takes", "Takes", takes, was("takes", json!(0))),
            choice("vary", "Vary across takes", vec![t("None"), t("Weirdness"), t("Style influence")], was("vary", json!(0))),
            workspace,
            create,
        ],
    })
}

/// The MIDI file the form names, in the app's folder: a plain name only, never a way out of the folder.
fn midi_path(name: &str, state: &State) -> Option<std::path::PathBuf> {
    let name = name.trim();
    (!name.is_empty() && !name.contains(['/', '\\']) && name != ".." && name != ".").then(|| state.files_dir.join(MIDI_FOLDER).join(name))
}

/// Make from it, Reuse prompt: the Create form filled with the song's title, lyrics or description, style,
/// styles to leave out, instrumental, sliders, persona and model where it has them, as the desktop's does.
/// The desktop asks before replacing what its one Create window holds; on the phone the form opens as a new tab,
/// so the Create tabs already open keep what they hold and there's nothing to ask.
pub fn reuse(clip: &SunoClip, state: &mut State) -> Value {
    let meta = clip.metadata.clone().unwrap_or_default();
    let text = |v: &Option<String>| v.as_deref().map(str::trim).unwrap_or("").to_string();
    let mut values = if state.create_values.is_object() { state.create_values.clone() } else { json!({}) };
    values["description"] = json!(text(&meta.gpt_description_prompt));
    values["lyrics"] = json!(text(&meta.prompt));
    values["title"] = json!(clip.title.as_deref().map(str::trim).unwrap_or(""));
    values["style"] = json!(text(&meta.tags));
    values["exclude"] = json!(text(&meta.negative_tags));
    values["instrumental"] = json!(meta.make_instrumental == Some(true));
    values["mumble"] = json!(meta.is_mumble == Some(true));
    values["variety"] = json!(meta.variety().map_or(0, |v| usize::from(v) + 1));
    values["length"] = json!(create::length_position(meta.gen_duration));
    // A slider the song doesn't say goes back to Let Suno choose.
    let [weirdness, influence, _] = meta.sliders();
    for (value, id, suno) in [(weirdness, "weirdness", "suno_weirdness"), (influence, "influence", "suno_influence")] {
        if let Some(v) = value {
            values[id] = json!((v as i32).to_string());
        }
        values[suno] = json!(value.is_none());
    }
    values["persona_id"] = json!("");
    state.create_persona = Some(text(&meta.persona_id)).filter(|id| !id.is_empty());
    // The song's model, when it's one your plan offers; otherwise the form keeps its own.
    let model = clip.model_name.as_deref().map(str::trim).unwrap_or("").to_lowercase();
    if let Some(offered) = models(state).into_iter().find(|m| !model.is_empty() && (m.external_key.to_lowercase() == model || m.name.trim().to_lowercase() == model)) {
        state.last_model = offered.external_key;
    }
    state.create_values = values;
    let mut filled = form(state);
    // Without models there's no Create window to fill, and that's what's said.
    if filled["event"] == "form" {
        filled["said"] = json!(tf("The prompt of {0} is in the Create window.", &[&clip.display_title()]));
    }
    filled
}

/// Create: your own lyrics when the Lyrics box has words (or Mumble is ticked, or Instrumental with no
/// description), otherwise the description, which Suno writes the words from. Checked as the desktop does, and
/// sent to Suno once for each take.
pub fn start(request: &Value, state: &mut State, network: &Network) -> Result<Value, Error> {
    let values = &request["values"];
    let text = |id: &str| values[id].as_str().unwrap_or("").trim().to_string();
    let ticked = |id: &str| values[id].as_bool().unwrap_or(false);
    let chosen = |id: &str| values[id].as_u64().unwrap_or(0) as usize;
    let (words, described) = (!text("lyrics").is_empty(), !text("description").is_empty());
    let simple = if words || ticked("mumble") || (!described && ticked("instrumental")) {
        false
    } else if described {
        true
    } else {
        return Err(Error::api(t("Describe the song, or put your own words in the Lyrics box.")));
    };
    let midi = if text("midi").is_empty() { None } else { Some(midi_path(&text("midi"), state).filter(|path| path.is_file()).ok_or_else(|| Error::api(tf("There's no MIDI file at {0}.", &[&text("midi")])))?) };
    if midi.is_some() && !simple {
        return Err(Error::api(t("A MIDI melody goes with a description. Empty the Lyrics box, or choose No MIDI file.")));
    }
    let instrumental = ticked("instrumental");
    let models = models(state);
    let Some(model) = models.get(chosen("model")) else { return Err(Error::api(t("Models haven't loaded yet."))) };
    // A number that isn't one counts as the middle.
    let percent = |id: &str, suno_chooses: &str| (!ticked(suno_chooses)).then(|| text(id).parse::<f64>().unwrap_or(50.0).clamp(0.0, 100.0));
    let voice = chosen("voice");
    let mut generate = GenerateRequest::new(&model.external_key, if simple { Mode::Simple } else { Mode::Custom });
    // Suno sings whatever `prompt` holds, so a description goes in its own field.
    generate.prompt = if simple || instrumental { String::new() } else { obfuscate::obfuscate_lyrics(&text("lyrics"), ObfuscationMode::from_index(chosen("obfuscate")), true) };
    generate.description = simple.then(|| text("description"));
    generate.title = if simple { String::new() } else { text("title") };
    // With your own lyrics the voice goes as Suno's own setting; a described song takes it as style words.
    generate.tags = [text("style"), if simple { create::voice_tag(voice).to_string() } else { String::new() }].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
    generate.negative_tags = text("exclude");
    generate.instrumental = instrumental;
    generate.vocal_gender = if simple || instrumental { None } else { create::vocal_gender(voice) };
    generate.max_mode = ticked("max_mode");
    generate.weirdness = percent("weirdness", "suno_weirdness");
    generate.style_influence = percent("influence", "suno_influence");
    generate.variety = create::chosen_variety(model, chosen("variety"));
    generate.mumble = !simple && !instrumental && ticked("mumble");
    generate.use_personalization = ticked("my_taste");
    generate.personalize_lyrics = generate.use_personalization && ticked("taste_lyrics");
    generate.newer_description = simple && ticked("newer_mode");
    // Length goes with your own lyrics, on the models with Variety (v6 and later), as Suno's form offers it.
    generate.length = if simple || model.variety_default().is_none() { None } else { create::chosen_length(chosen("length")) };
    if generate.mumble && !model.takes_mumble() {
        return Err(Error::api(t("The model you chose can't mumble. Choose v4.5+ or newer, or untick Mumble.")));
    }
    // A typed persona ID goes before the one chosen; the list's first line is No persona.
    let carried = |list: &str, at: usize| request[list].get(at).and_then(Value::as_str).map(str::to_string);
    let typed = text("persona_id");
    let picked = chosen("persona").checked_sub(1).and_then(|at| carried("personas", at));
    generate.persona_id = if typed.is_empty() { picked.clone() } else { Some(typed) };
    generate.workspace_id = carried("workspaces", chosen("workspace")).filter(|id| id != "default");
    if let Some(problem) = generate.check_lengths(model.limits()) {
        return Err(Error::api(problem));
    }
    let takes_voice = model.takes_voice_personas();
    state.last_model = model.external_key.clone();
    state.create_values = values.clone();
    state.create_workspace = generate.workspace_id.clone();
    state.create_persona = picked;
    let takes: usize = match chosen("takes") {
        1 => 2,
        2 => 3,
        3 => 5,
        _ => 1,
    };
    let send = |one: GenerateRequest| match &midi {
        Some(path) => network.send(Command::GenerateWithMidi { request: Box::new(one), midi: path.clone(), model_takes_voice: takes_voice }),
        None => network.send(Command::Generate { request: Box::new(one), model_takes_voice: takes_voice, job: false }),
    };
    if takes == 1 {
        send(generate);
        return Ok(say(if midi.is_some() { t("Sending the MIDI file and the song to Suno.") } else { t("Sending to Suno.") }));
    }
    for take in 0..takes {
        let mut one = generate.clone();
        let along = (15.0 + take as f64 / (takes - 1) as f64 * 70.0).round();
        match chosen("vary") {
            1 => one.weirdness = Some(along),
            2 => one.style_influence = Some(along),
            _ => {}
        }
        send(one);
    }
    Ok(say(tf("Starting {0} ({1}).", &[&plural(takes as i64, "{0} take", "{0} takes"), &plural(takes as i64 * 2, "{0} song", "{0} songs")])))
}

/// A song Suno wants a captcha for before it makes it.
pub struct Waiting {
    pub request: Box<GenerateRequest>,
    /// 1 hCaptcha, 2 Turnstile.
    pub provider: i32,
    pub takes_voice: Option<bool>,
    pub job: bool,
}

/// Suno wants a captcha first. The app passes it in a web view, signed in as the user, with the scripts
/// given here (the desktop's own), and sends the token back; one check runs at a time.
pub fn captcha_needed(mut waiting: Waiting, state: &mut State) -> Option<Value> {
    log::info!("Captcha required (provider {})", waiting.provider);
    waiting.provider = if waiting.provider == 2 { 2 } else { 1 };
    let provider = waiting.provider;
    state.captcha_waiting.push(waiting);
    (state.captcha_waiting.len() == 1).then(|| captcha_check(provider))
}

fn captcha_check(provider: i32) -> Value {
    captcha_event(provider, "captcha_done", "captcha_failed")
}

/// The check, with the requests the app sends back: `done_op` with the token, or `failed_op`.
pub fn captcha_event(provider: i32, done_op: &str, failed_op: &str) -> Value {
    json!({
        "event": "captcha",
        "done_op": done_op,
        "failed_op": failed_op,
        "url": page::URL,
        "loaded": page::LOADED,
        "loaded_value": page::LOADED_VALUE,
        "load": page::load(provider),
        "ready": page::ready(provider),
        "reset": page::RESET,
        "solve_hidden": page::solve(provider, false),
        "solve_shown": page::solve(provider, true),
        "result": page::RESULT,
        "said": t("Passing Suno's captcha first. This can take half a minute."),
        "shown_said": t("Suno wants you to confirm you're a person. A Suno check window is open; press the check box in it if there is one."),
    })
}

/// The captcha was passed: the song that waited for it goes to Suno again with the token. A token is
/// good for one song, so the next one waiting gets a check of its own.
pub fn captcha_passed(token: &str, state: &mut State, network: &Network) -> Value {
    if token.is_empty() {
        return captcha_failed(state);
    }
    if state.captcha_waiting.is_empty() {
        return json!({});
    }
    let Waiting { mut request, provider, takes_voice, job } = state.captcha_waiting.remove(0);
    request.token = Some(token.into());
    request.token_provider = Some(provider);
    network.send(Command::Generate { request, model_takes_voice: takes_voice, job });
    state.captcha_waiting.first().map_or_else(|| json!({}), |next| captcha_check(next.provider))
}

/// The captcha wasn't passed, or was given up on: the song that waited for it isn't made, as on the desktop,
/// where each song has its own check. Songs from other tabs still waiting get their check next.
pub fn captcha_failed(state: &mut State) -> Value {
    let not_made = t("Suno's captcha wasn't passed, so no song was made. You can try again, or make this one on suno.com.");
    if !state.captcha_waiting.is_empty() {
        state.captcha_waiting.remove(0);
    }
    match state.captcha_waiting.first() {
        Some(next) => {
            let mut check = captcha_check(next.provider);
            check["said"] = json!(format!("{not_made} {}", check["said"].as_str().unwrap_or("")));
            check
        }
        None => failure("failed", &Error::api(not_made), json!({})),
    }
}

/// Suno started the songs: they go to the top of the library and are followed until they're ready.
pub fn started(clips: &[SunoClip], job: bool, state: &mut State) -> Value {
    for clip in clips.iter().filter(|clip| !clip.is_complete() && !clip.has_failed()) {
        state.watching.entry(clip.id.clone()).or_insert_with(Instant::now);
    }
    state.last_check = Instant::now();
    let said = match (job, clips.len()) {
        (true, 0) => t("Suno accepted it. New songs will show up when you refresh."),
        (true, 1) => t("Started. You'll hear when it's ready."),
        (true, _) => t("Started. You'll hear when they're ready."),
        (false, 1) => t("Making 1 song. You'll hear when it's ready."),
        (false, count) => tf("Making {0} songs. You'll hear when they're ready.", &[&count]),
    };
    json!({ "event": "added", "rows": clips.iter().map(|clip| song(clip, true)).collect::<Vec<_>>(), "said": said, "level": "quiet" })
}

/// The request that asks how the songs being made are doing, when it's time for one.
pub fn check_due(state: &mut State) -> Option<Command> {
    state.watching.retain(|_, since| since.elapsed() < GIVE_UP_AFTER);
    if state.watching.is_empty() || state.checking || state.last_check.elapsed() < CHECK_EVERY {
        return None;
    }
    state.checking = true;
    state.last_check = Instant::now();
    Some(Command::CheckSongs { ids: state.watching.keys().cloned().collect() })
}

/// How the songs being made are doing: each row as it is now, and one line when some have finished.
pub fn checked(result: Result<Vec<SunoClip>, Error>, state: &mut State) -> Vec<Value> {
    state.checking = false;
    let clips = match result {
        Ok(clips) => clips,
        Err(error) => {
            log::warn!("Checking on new songs failed: {error}");
            state.watch_failures += 1;
            if matches!(error, Error::SignInRequired(_)) || state.watch_failures >= FAILURES_IN_A_ROW {
                state.watching.clear();
                state.watch_failures = 0;
            }
            return Vec::new();
        }
    };
    state.watch_failures = 0;
    let mut events: Vec<Value> = clips.iter().map(|clip| json!({ "event": "row", "row": song(clip, true), "said": "" })).collect();
    let finished: Vec<&SunoClip> = clips.iter().filter(|clip| clip.is_complete() || clip.has_failed()).collect();
    for clip in &finished {
        state.watching.remove(&clip.id);
    }
    if !finished.is_empty() {
        events.push(crate::quiet(finished_text(&finished)));
    }
    events
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use tinpan_core::billing::BillingInfo;

    use super::*;

    fn state() -> State {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        let billing: BillingInfo = serde_json::from_value(json!({ "models": [{ "external_key": "chirp-x", "name": "v5", "is_default_model": true, "can_use": true }] })).unwrap();
        state.billing = Some(billing);
        state
    }

    fn clip(id: &str, status: &str) -> SunoClip {
        SunoClip::from_value(&json!({ "id": id, "title": id, "status": status })).unwrap()
    }

    #[test]
    fn the_form_lists_the_plans_models_and_remembers_what_was_sent() {
        let mut state = state();
        let form = form(&state);
        let fields = form["fields"].as_array().unwrap();
        assert_eq!(form["event"], "form");
        assert_eq!(fields.iter().find(|f| f["id"] == "model").unwrap()["choices"], json!(["v5"]));
        assert!(fields.iter().all(|f| !f["label"].as_str().unwrap().contains('_')));
        let makes: Vec<&Value> = fields.iter().filter(|f| f["kind"] == "button" && f["stay"] != true && f["pick"].is_null()).collect();
        assert_eq!((makes.len(), &makes[0]["request"]["op"]), (1, &json!("create")), "one Create, at the end; the rest help and stay");
        assert_eq!(fields.last().unwrap()["request"]["op"], "create");
        state.create_values = json!({ "style": "folk", "instrumental": true });
        let again = super::form(&state);
        let value = |id: &str| again["fields"].as_array().unwrap().iter().find(|f| f["id"] == id).unwrap()["value"].clone();
        assert_eq!((value("style"), value("instrumental"), value("title")), (json!("folk"), json!(true), json!("")));
    }

    #[test]
    fn reuse_prompt_fills_a_new_create_tab_from_the_song() {
        let mut state = state();
        let song = SunoClip::from_value(&json!({ "id": "a", "title": "Rain", "status": "complete", "model_name": "v5",
            "metadata": { "prompt": "la la", "tags": "folk", "negative_tags": "metal", "persona_id": "p9", "control_sliders": { "weirdness_constraint": 0.3 } } })).unwrap();
        let filled = reuse(&song, &mut state);
        assert_eq!(filled["tab"], true);
        let value = |form: &Value, id: &str| form["fields"].as_array().unwrap().iter().find(|f| f["id"] == id).unwrap()["value"].clone();
        assert_eq!(filled["event"], "form");
        assert!(filled["said"].as_str().unwrap().contains("Rain"));
        assert_eq!((value(&filled, "lyrics"), value(&filled, "style"), value(&filled, "exclude"), value(&filled, "title")), (json!("la la"), json!("folk"), json!("metal"), json!("Rain")));
        assert_eq!(state.create_persona.as_deref(), Some("p9"));
        assert_eq!(state.last_model, "chirp-x", "the song's model, found by its name");
        assert_eq!(reuse(&song, &mut state)["event"], "form", "again: another tab, nothing asked");
    }

    #[test]
    fn the_workspace_songs_were_made_in_is_chosen_again() {
        let mut state = state();
        state.personas = vec![tinpan_core::create::Persona { id: "p1".into(), name: "Ana".into() }];
        state.workspaces = vec![tinpan_core::api::Workspace { id: "w1".into(), name: "Demos".into(), songs: None }];
        let form = form(&state);
        let create = form["fields"].as_array().unwrap().iter().find(|f| f["request"]["op"] == "create").unwrap()["request"].clone();
        assert_eq!((&create["personas"], &create["workspaces"]), (&json!(["p1"]), &json!(["default", "w1"])));
        let mut request = create;
        request["mode"] = json!("custom");
        request["values"] = json!({ "instrumental": true, "workspace": 1, "persona": 1 });
        start(&request, &mut state, &Network::start()).unwrap();
        assert_eq!((state.create_workspace.as_deref(), state.create_persona.as_deref()), (Some("w1"), Some("p1")));
        // A persona made meanwhile comes first in the list; the one chosen is still chosen.
        state.personas.insert(0, tinpan_core::create::Persona { id: "p0".into(), name: "Bo".into() });
        let again = super::form(&state);
        let value = |id: &str| again["fields"].as_array().unwrap().iter().find(|f| f["id"] == id).unwrap()["value"].clone();
        assert_eq!((value("workspace"), value("persona")), (json!(1), json!(2)));
    }

    #[test]
    fn create_uses_the_lyrics_box_or_the_description_as_the_desktop_does() {
        let mut state = state();
        let network = Network::start();
        let create = |values: Value| json!({ "op": "create", "personas": [], "workspaces": ["default"], "values": values });
        assert!(start(&create(json!({})), &mut state, &network).is_err(), "nothing to make a song from");
        assert!(start(&create(json!({ "lyrics": "la la", "midi": "tune.mid" })), &mut state, &network).is_err(), "no such MIDI file");
        assert!(start(&create(json!({ "lyrics": "la la", "mumble": true })), &mut state, &network).is_err(), "this model can't mumble");
        assert!(state.create_values.is_null(), "nothing was sent");
        start(&create(json!({ "description": "a waltz", "lyrics": " " })), &mut state, &network).unwrap();
        start(&create(json!({ "description": "a waltz", "lyrics": "la la" })), &mut state, &network).unwrap();
        start(&create(json!({ "instrumental": true })), &mut state, &network).unwrap();
        assert_eq!(state.create_values["instrumental"], true);
        // A MIDI melody goes with a description only.
        let dir = std::env::temp_dir().join(format!("tinpan-midi-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(MIDI_FOLDER)).unwrap();
        std::fs::write(dir.join(MIDI_FOLDER).join("tune.mid"), b"MThd").unwrap();
        state.files_dir = dir.clone();
        assert!(start(&create(json!({ "lyrics": "la la", "midi": "tune.mid" })), &mut state, &network).is_err());
        assert!(start(&create(json!({ "description": "a waltz", "midi": "../tune.mid" })), &mut state, &network).is_err(), "never out of the folder");
        let said = start(&create(json!({ "description": "a waltz", "midi": "tune.mid" })), &mut state, &network).unwrap();
        assert!(said["said"].as_str().unwrap().contains("MIDI"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn reuse_prompt_brings_variety_length_and_mumble() {
        let mut state = state();
        let song = SunoClip::from_value(&json!({ "id": "a", "title": "Rain", "status": "complete",
            "metadata": { "prompt": "", "is_mumble": true, "gen_duration": 92.0, "control_sliders": { "aug_creativity": 3 } } })).unwrap();
        let filled = reuse(&song, &mut state);
        let value = |id: &str| filled["fields"].as_array().unwrap().iter().find(|f| f["id"] == id).unwrap()["value"].clone();
        assert_eq!((value("mumble"), value("variety"), value("length")), (json!(true), json!(4), json!(17)), "1:30 is the 17th line");
    }

    #[test]
    fn without_models_there_is_no_form() {
        assert_eq!(form(&State::new(PathBuf::new(), PathBuf::new()))["event"], "say");
    }

    #[test]
    fn a_form_with_nothing_to_make_a_song_from_is_turned_down() {
        let mut state = state();
        let network = Network::start();
        assert!(start(&json!({ "mode": "simple", "values": {} }), &mut state, &network).is_err());
        assert!(start(&json!({ "mode": "custom", "values": { "lyrics": " " } }), &mut state, &network).is_err());
        assert!(start(&json!({ "mode": "custom", "values": { "instrumental": true, "model": 7 } }), &mut state, &network).is_err(), "no such model");
        assert!(state.create_values.is_null());
    }

    #[test]
    fn new_songs_are_followed_until_suno_has_finished_them() {
        let mut state = state();
        let added = started(&[clip("a", "submitted"), clip("b", "submitted")], false, &mut state);
        assert_eq!((&added["event"], added["rows"].as_array().unwrap().len()), (&json!("added"), 2));
        assert_eq!(state.watching.len(), 2);
        assert!(check_due(&mut state).is_none(), "not asked about straight away");
        state.last_check = Instant::now() - CHECK_EVERY;
        assert!(matches!(check_due(&mut state), Some(Command::CheckSongs { ids }) if ids.len() == 2));
        assert!(check_due(&mut state).is_none(), "one ask at a time");
        let events = checked(Ok(vec![clip("a", "complete"), clip("b", "streaming")]), &mut state);
        assert_eq!(events.iter().filter(|e| e["event"] == "row").count(), 2);
        assert!(events.last().unwrap()["said"].as_str().unwrap().contains('a'));
        assert_eq!(state.watching.keys().collect::<Vec<_>>(), ["b"]);
    }

    #[test]
    fn a_captcha_is_passed_once_for_each_song_that_waits_for_one() {
        let mut state = state();
        let network = Network::start();
        let waiting = |provider| Waiting { request: Box::new(GenerateRequest::default()), provider, takes_voice: None, job: false };
        let check = captcha_needed(waiting(2), &mut state).unwrap();
        assert_eq!(check["event"], "captcha");
        assert!(check["solve_hidden"].as_str().unwrap().contains("turnstile") && check["load"].is_string());
        assert!(captcha_needed(waiting(1), &mut state).is_none(), "one check at a time");
        let next = captcha_passed("token", &mut state, &network);
        assert!(next["solve_shown"].as_str().unwrap().contains("hcaptcha") && next["load"].is_null(), "the second song's own check");
        assert_eq!(captcha_passed("token", &mut state, &network), json!({}));
        captcha_needed(waiting(1), &mut state);
        assert_eq!(captcha_passed("", &mut state, &network)["event"], "failed");
        assert!(state.captcha_waiting.is_empty());
        // Songs from two tabs: the first one's check failing leaves the second its own check.
        captcha_needed(waiting(1), &mut state);
        captcha_needed(waiting(2), &mut state);
        let next = captcha_failed(&mut state);
        assert_eq!(next["event"], "captcha");
        assert!(next["said"].as_str().unwrap().contains(&t("Suno's captcha wasn't passed, so no song was made. You can try again, or make this one on suno.com.")));
        assert_eq!(state.captcha_waiting.len(), 1);
        assert_eq!(captcha_failed(&mut state)["event"], "failed");
    }

    #[test]
    fn asking_stops_after_failing_five_times_in_a_row() {
        let mut state = state();
        started(&[clip("a", "submitted")], false, &mut state);
        for _ in 0..FAILURES_IN_A_ROW {
            assert!(checked(Err(Error::api("No.")), &mut state).is_empty());
        }
        assert!(state.watching.is_empty());
    }
}
