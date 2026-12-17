//! More of Suno's ways of making a song from a song, in Make from it, as the desktop's stems.rs and sections.rs
//! send them: Split into 12 stems, Pull out one part, Add vocals, Add instrumental, Replace a section, Mashup
//! with the marked song, Sample it and Build a song around it. Join the marked songs in Studio (More options) and
//! My taste (the account) are here too.

use serde_json::{Value, json};
use tinpan_core::Error;
use tinpan_core::clip::{SunoClip, format_time};
use tinpan_core::create::{self, GenerateRequest, Infill, Mode, Sample, StemCondition, SunoModel};
use tinpan_core::i18n::{t, tf};
use tinpan_core::obfuscate;
use tinpan_net::Command;

use crate::from_song::{Sent, choice, finished, form, keys, lines, model_choice, models_for, seconds, start, style_of, text, voices, workspace_choice};
use crate::{State, plain, say};

/// The requests about one song handled here.
pub const OPS: [&str; 15] = [
    "twelve_stems",
    "pull_out_form",
    "pull_out",
    "add_vocals_form",
    "add_vocals",
    "add_instrumental_form",
    "add_instrumental",
    "section_form",
    "replace_section",
    "song_mashup_form",
    "song_mashup",
    "sample_form",
    "sample",
    "around_form",
    "around",
];

/// The requests about no one song: Join the marked songs in Studio, and My taste.
pub const LIST_OPS: [&str; 3] = ["join_studio_form", "join_studio", "my_taste"];

/// Suno makes a section of up to two minutes, as its Studio checks it.
const LONGEST_SECTION: f64 = 120.0;

pub fn asked(op: &str, request: &Value, clip: &SunoClip, state: &mut State) -> Result<Value, Error> {
    let sent = Sent { request, values: &request["values"] };
    match op {
        "twelve_stems" => {
            finished(clip)?;
            let request = GenerateRequest::stem_split(&clip.id, &plain_title(clip), true);
            start(tf("Splitting {0} into up to 12 stems. Its stems, under Related songs, lists them once they're ready.", &[&clip.display_title()]), request, &stem_model(), state)
        }
        "pull_out_form" => finished(clip).map(|()| pull_out_form(clip)),
        "pull_out" => pull_out(&sent, clip, state),
        "add_vocals_form" => finished(clip).and_then(|()| add_vocals_form(clip, state)),
        "add_vocals" => add_vocals(&sent, clip, state),
        "add_instrumental_form" => finished(clip).and_then(|()| add_instrumental_form(clip, state)),
        "add_instrumental" => add_instrumental(&sent, clip, state),
        "section_form" => finished(clip).and_then(|()| section_form(clip, state)),
        "replace_section" => replace_section(&sent, clip, state),
        "song_mashup_form" => finished(clip).and_then(|()| mashup_form(request, clip, state)),
        "song_mashup" => mashup(&sent, clip, state),
        "sample_form" => finished(clip).and_then(|()| sample_form(clip, state)),
        "sample" => sample(&sent, clip, state),
        "around_form" => finished(clip).and_then(|()| around_form(clip, state)),
        _ => around(&sent, clip, state),
    }
}

fn plain_title(clip: &SunoClip) -> String {
    clip.title.as_deref().map(str::trim).unwrap_or("").to_string()
}

/// Suno's stem model, which every stem split goes to.
fn stem_model() -> SunoModel {
    SunoModel { external_key: create::STEM_MODEL.into(), can_use: true, ..SunoModel::default() }
}

/// A time box that may be left empty (None), or what to say when it isn't a time.
fn optional_time(sent: &Sent, id: &str) -> Result<Option<f64>, Error> {
    let typed = sent.text(id);
    if typed.is_empty() {
        return Ok(None);
    }
    seconds(&typed).map(Some).ok_or_else(|| Error::api(t("Type the start and end as seconds, or minutes:seconds.")))
}

/// A start and an end that may be left empty; the end has to come after the start.
fn optional_part(sent: &Sent) -> Result<(Option<f64>, Option<f64>), Error> {
    let (start_at, end) = (optional_time(sent, "from")?, optional_time(sent, "to")?);
    if let (Some(s), Some(e)) = (start_at, end)
        && e <= s
    {
        return Err(Error::api(t("The end has to come after the start, inside the song.")));
    }
    Ok((start_at, end))
}

/// What the forms here send besides the song: the models offered and the workspaces.
fn carried(models: &[SunoModel], workspaces: Vec<&str>) -> Value {
    json!({ "models": keys(models), "workspaces": workspaces })
}

/// What Add vocals, Add instrumental, Mashup, Sample and Build share: the model, title, style, styles left out
/// and workspace.
fn part_request(sent: &Sent, model: &SunoModel) -> GenerateRequest {
    let mut request = GenerateRequest::new(&model.external_key, Mode::Custom);
    request.title = sent.text("title");
    request.tags = sent.text("style");
    request.negative_tags = sent.text("exclude");
    request.is_remix = true;
    request.workspace_id = sent.workspace();
    request
}

// ── Stems ───────────────────────────────────────────────────────────

/// Pull out one part: Split from Mix's groups first, then Advanced Split's instruments.
fn pull_out_form(clip: &SunoClip) -> Value {
    let mut parts: Vec<String> = create::STEM_GROUPS.iter().map(|g| t(g.2)).collect();
    parts.extend(create::STEM_INSTRUMENTS.iter().map(|i| (*i).to_string()));
    let intro = tf("Pulls one part out of {0}. Suno sends back the part and the song without it, each in two versions, under Its stems. The first 12 parts are Split from Mix (Pro and Premier plans); the instruments after them are Advanced Split (Premier). Each costs credits.", &[&clip.display_title()]);
    form(tf("Pull out one part of {0}", &[&clip.display_title()]), intro, vec![choice("part", "_Part", parts, 0)], "Pull out", "pull_out", clip, json!({}))
}

fn pull_out(sent: &Sent, clip: &SunoClip, state: &mut State) -> Result<Value, Error> {
    let at = sent.chosen("part");
    let (key, name) = match create::STEM_GROUPS.get(at) {
        Some(group) => (group.0, t(group.2)),
        None => {
            let instrument = at.checked_sub(create::STEM_GROUPS.len()).and_then(|i| create::STEM_INSTRUMENTS.get(i)).copied().ok_or_else(|| Error::api(t("Something went wrong. Details are in the log.")))?;
            (instrument, instrument.to_string())
        }
    };
    let request = GenerateRequest::stem_extract(&clip.id, &plain_title(clip), key);
    start(tf("Pulling {0} out of {1}. Its stems, under Related songs, lists it once it's ready.", &[&name, &clip.display_title()]), request, &stem_model(), state)
}

/// Add vocals: Suno sings your lyrics over this song's music.
fn add_vocals_form(clip: &SunoClip, state: &State) -> Result<Value, Error> {
    let (models, at) = models_for(state, "overpainting", "songs with vocals added", &["overpaint"])?;
    let (workspace, workspaces) = workspace_choice(state);
    let fields = vec![
        text("title", "_Title", &plain_title(clip)),
        lines("lyrics", "_Lyrics", ""),
        choice("obfuscate", "Lyrics obfuscation", obfuscate::choices(), 0),
        text("style", "_Style", style_of(clip)),
        text("exclude", "_Exclude styles", ""),
        choice("voice", "_Voice", voices(), 0),
        model_choice(&models, at),
        workspace,
    ];
    let intro = tf("Makes a new song with singing over the music of {0}. Type the words to sing.", &[&clip.display_title()]);
    Ok(form(tf("Add vocals to {0}", &[&clip.display_title()]), intro, fields, "Add vocals", "add_vocals", clip, carried(&models, workspaces)))
}

fn add_vocals(sent: &Sent, clip: &SunoClip, state: &mut State) -> Result<Value, Error> {
    if sent.text("lyrics").is_empty() {
        return Err(Error::api(t("Type the lyrics to sing first.")));
    }
    let model = sent.model(state)?;
    let mut request = part_request(sent, &model);
    request.prompt = sent.lyrics();
    request.vocal_gender = create::vocal_gender(sent.chosen("voice"));
    request.task = Some("overpainting".into());
    request.overpainting_clip_id = Some(clip.id.clone());
    start(tf("Adding vocals to {0}.", &[&clip.display_title()]), request, &model, state)
}

/// Add instrumental: Suno makes music under this song's singing. The lyrics start as the song's own, which Suno
/// uses to follow the singing.
fn add_instrumental_form(clip: &SunoClip, state: &State) -> Result<Value, Error> {
    let (models, at) = models_for(state, "underpainting", "songs with music added", &["underpaint"])?;
    let (workspace, workspaces) = workspace_choice(state);
    let fields = vec![
        text("title", "_Title", &plain_title(clip)),
        text("style", "_Style", style_of(clip)),
        text("exclude", "_Exclude styles", ""),
        lines("lyrics", "Lyrics of the sin_ging", clip.lyrics().unwrap_or("")),
        model_choice(&models, at),
        workspace,
    ];
    let intro = tf("Makes a new song with music under the singing of {0}. Describe the music in Style.", &[&clip.display_title()]);
    Ok(form(tf("Add an instrumental to {0}", &[&clip.display_title()]), intro, fields, "Add instrumental", "add_instrumental", clip, carried(&models, workspaces)))
}

fn add_instrumental(sent: &Sent, clip: &SunoClip, state: &mut State) -> Result<Value, Error> {
    if sent.text("style").is_empty() {
        return Err(Error::api(t("Describe the music in Style first.")));
    }
    let model = sent.model(state)?;
    let mut request = part_request(sent, &model);
    request.prompt = sent.text("lyrics");
    request.task = Some("underpainting".into());
    request.underpainting_clip_id = Some(clip.id.clone());
    start(tf("Adding an instrumental to {0}.", &[&clip.display_title()]), request, &model, state)
}

// ── Sections, mashups and samples ───────────────────────────────────

/// Replace a section: Suno makes the part from Start to End again, with the new words if you give some,
/// fitting it to the music around it. The rest of the song stays as it is.
fn section_form(clip: &SunoClip, state: &State) -> Result<Value, Error> {
    let (models, at) = models_for(state, "infill", "replaced sections", &["infill"])?;
    let length = clip.duration().unwrap_or(0.0);
    let middle = length / 2.0;
    let (workspace, workspaces) = workspace_choice(state);
    let fields = vec![
        text("from", "St_art (seconds, or minutes:seconds)", &format_time((middle - 15.0).max(0.0).floor())),
        text("to", "_End (seconds, or minutes:seconds)", &format_time((middle + 15.0).min(length).floor())),
        lines("words", "_Words for the section", ""),
        text("style", "_Style", style_of(clip)),
        model_choice(&models, at),
        workspace,
    ];
    let intro = tf("Makes the part of {0} from Start to End again, fitting it to the music around it. Suno sends back the new part with up to 15 seconds of the song either side, as a song of its own. Type the words for that part, or leave Words empty for music only. Up to two minutes.", &[&clip.display_title()]);
    Ok(form(tf("Replace a section of {0}", &[&clip.display_title()]), intro, fields, "Replace section", "replace_section", clip, carried(&models, workspaces)))
}

fn replace_section(sent: &Sent, clip: &SunoClip, state: &mut State) -> Result<Value, Error> {
    let length = clip.duration().unwrap_or(0.0);
    let (Some(start_at), Some(end)) = (seconds(&sent.text("from")), seconds(&sent.text("to"))) else {
        return Err(Error::api(t("Type the start and end as seconds, or minutes:seconds.")));
    };
    if end <= start_at || (length > 0.0 && end > length + 0.5) {
        return Err(Error::api(t("The end has to come after the start, inside the song.")));
    }
    if end - start_at > LONGEST_SECTION {
        return Err(Error::api(t("Suno replaces up to two minutes at a time.")));
    }
    let model = sent.model(state)?;
    // v4.5 replaces sections with its own infill model, as Suno's form does.
    let key = if model.external_key == "chirp-auk" { "chirp-auk-infill".to_string() } else { model.external_key.clone() };
    let mut request = GenerateRequest::new(&key, Mode::Custom);
    let title = plain_title(clip);
    request.title = if title.is_empty() { t("Section") } else { tf("{0} (Section)", &[&title]) };
    request.tags = sent.text("style");
    request.prompt = sent.text("words");
    request.task = Some("infill".into());
    request.is_remix = true;
    request.infill = Some(Infill::new(&clip.id, start_at, end, length));
    request.workspace_id = sent.workspace();
    start(tf("Replacing a section of {0}.", &[&clip.display_title()]), request, &model, state)
}

/// The marked song to make a mashup with: the first finished one that isn't this song. The app sends the marked
/// songs of the list with Make from it.
fn other_marked(request: &Value, clip: &SunoClip) -> Option<SunoClip> {
    request["clips"].as_array()?.iter().filter_map(SunoClip::from_value).find(|c| c.id != clip.id && c.is_complete())
}

fn mark_first() -> Error {
    Error::api(t("Mark the other song first (Mark or unmark, in its actions), then choose Mashup on this one."))
}

/// Mashup: this song and one marked song made into a new one, in the style you describe.
fn mashup_form(request: &Value, clip: &SunoClip, state: &State) -> Result<Value, Error> {
    let other = other_marked(request, clip).ok_or_else(mark_first)?;
    let (models, at) = models_for(state, "mashup_condition", "mashups", &["mashup"])?;
    let (workspace, workspaces) = workspace_choice(state);
    let fields = vec![
        text("title", "_Title", &tf("{0} x {1}", &[&plain_title(clip), &plain_title(&other)])),
        lines("lyrics", "_Lyrics", ""),
        text("style", "_Style", style_of(clip)),
        text("exclude", "_Exclude styles", ""),
        model_choice(&models, at),
        workspace,
    ];
    let intro = tf("Makes a new song from {0} and {1} together. Leave Lyrics empty for an instrumental, or type the words to sing.", &[&clip.display_title(), &other.display_title()]);
    let mut carried = carried(&models, workspaces);
    carried["other"] = json!(other);
    Ok(form(tf("Mashup of {0} and {1}", &[&clip.display_title(), &other.display_title()]), intro, fields, "Make mashup", "song_mashup", clip, carried))
}

fn mashup(sent: &Sent, clip: &SunoClip, state: &mut State) -> Result<Value, Error> {
    let other = SunoClip::from_value(&sent.request["other"]).ok_or_else(mark_first)?;
    let model = sent.model(state)?;
    let mut request = part_request(sent, &model);
    request.prompt = sent.text("lyrics");
    request.instrumental = request.prompt.is_empty();
    request.task = Some("mashup_condition".into());
    request.mashup_clip_ids = Some(vec![clip.id.clone(), other.id.clone()]);
    start(tf("Making a mashup of {0} and {1}.", &[&clip.display_title(), &other.display_title()]), request, &model, state)
}

/// Sample: a new song built on a part of this one, in the style you describe.
fn sample_form(clip: &SunoClip, state: &State) -> Result<Value, Error> {
    let (models, at) = models_for(state, "sample_condition", "songs built on a sample", &["sample"])?;
    let length = clip.duration().unwrap_or(0.0);
    let (workspace, workspaces) = workspace_choice(state);
    let fields = vec![
        text("from", "St_art (seconds, or minutes:seconds)", &format_time(0.0)),
        text("to", "_End (seconds, or minutes:seconds)", &if length > 0.0 { format_time(length.min(30.0).floor()) } else { String::new() }),
        text("title", "_Title", ""),
        lines("lyrics", "_Lyrics", ""),
        text("style", "_Style", ""),
        text("exclude", "E_xclude styles", ""),
        model_choice(&models, at),
        workspace,
    ];
    let intro = tf("Makes a new song built on the part of {0} from Start to End. Leave Lyrics empty for an instrumental.", &[&clip.display_title()]);
    Ok(form(tf("Sample {0}", &[&clip.display_title()]), intro, fields, "Make song", "sample", clip, carried(&models, workspaces)))
}

fn sample(sent: &Sent, clip: &SunoClip, state: &mut State) -> Result<Value, Error> {
    let (start_at, end) = optional_part(sent)?;
    if sent.text("style").is_empty() {
        return Err(Error::api(t("Describe the new song in Style first.")));
    }
    let model = sent.model(state)?;
    let mut request = part_request(sent, &model);
    request.prompt = sent.text("lyrics");
    request.instrumental = request.prompt.is_empty();
    request.task = Some("sample_condition".into());
    request.sample = Some(Sample { clip_id: clip.id.clone(), start: start_at, end });
    start(tf("Making a song built on {0}.", &[&clip.display_title()]), request, &model, state)
}

/// Build a song around it: Suno keeps this song (a stem, such as a drum or vocal part, works best) and makes the
/// rest around it, adding what you name.
fn around_form(clip: &SunoClip, state: &State) -> Result<Value, Error> {
    let (models, at) = models_for(state, "stem_condition", "songs built around a stem", &["stem_condition"])?;
    let length = clip.duration().unwrap_or(0.0);
    let (workspace, workspaces) = workspace_choice(state);
    let fields = vec![
        text("add", "What to a_dd (for example: add bass, piano)", ""),
        text("style", "_Style", ""),
        text("title", "_Title", ""),
        lines("lyrics", "_Lyrics (empty for an instrumental)", ""),
        text("from", "St_art (seconds, or minutes:seconds)", &format_time(0.0)),
        text("to", "_End (seconds, or minutes:seconds)", &if length > 0.0 { format_time(length.floor()) } else { String::new() }),
        model_choice(&models, at),
        workspace,
    ];
    let intro = tf("Keeps {0} and makes a song around it. Works best on a stem, such as a drum or vocal part. Say what to add, for example: add bass, piano. Suno makes two songs.", &[&clip.display_title()]);
    Ok(form(tf("Build a song around {0}", &[&clip.display_title()]), intro, fields, "Build song", "around", clip, carried(&models, workspaces)))
}

fn around(sent: &Sent, clip: &SunoClip, state: &mut State) -> Result<Value, Error> {
    let what = sent.text("add");
    if what.is_empty() {
        return Err(Error::api(t("Say what to add first, for example: add bass, piano.")));
    }
    let (start_at, end) = optional_part(sent)?;
    let model = sent.model(state)?;
    let mut request = part_request(sent, &model);
    request.prompt = sent.text("lyrics");
    request.instrumental = request.prompt.is_empty();
    request.task = Some("stem_condition".into());
    let add = if what.to_lowercase().starts_with("add ") { what } else { format!("add {what}") };
    request.stem_condition = Some(StemCondition { clip_id: clip.id.clone(), add, start: start_at, end });
    start(tf("Building a song around {0}.", &[&clip.display_title()]), request, &model, state)
}

// ── Join in Studio, and My taste ────────────────────────────────────

fn too_few_marked() -> Error {
    Error::api(t("Mark at least two finished songs (Mark or unmark, in their actions), in the order to join them, then choose this again."))
}

pub fn list_asked(op: &str, request: &Value, state: &mut State) -> Result<Value, Error> {
    match op {
        "join_studio_form" => join_form(request),
        "join_studio" => {
            let parts: Vec<(String, f64)> =
                request["parts"].as_array().into_iter().flatten().filter_map(|part| Some((part["id"].as_str()?.to_string(), part["length"].as_f64()?))).collect();
            if parts.len() < 2 {
                return Err(too_few_marked());
            }
            let typed = request["values"]["title"].as_str().unwrap_or("").trim().to_string();
            let title = if typed.is_empty() { request["title"].as_str().unwrap_or("").to_string() } else { typed };
            let said = tf("Joining {0} songs in Suno Studio. This can take a minute or two.", &[&parts.len()]);
            state.then.push(Command::JoinInStudio { title, parts });
            Ok(say(said))
        }
        _ => {
            state.then.push(Command::MyTaste);
            Ok(json!({}))
        }
    }
}

/// Join the marked songs in Studio: Suno Studio places them one after another, in the list's order, and exports
/// them as one song.
fn join_form(request: &Value) -> Result<Value, Error> {
    let songs: Vec<SunoClip> = request["clips"].as_array().into_iter().flatten().filter_map(SunoClip::from_value).filter(SunoClip::is_complete).collect();
    if songs.len() < 2 {
        return Err(too_few_marked());
    }
    if songs.iter().any(|s| s.duration().unwrap_or(0.0) <= 0.0) {
        return Err(Error::api(t("Suno hasn't said how long one of the marked songs is. Refresh the list, then try again.")));
    }
    let parts: Vec<Value> = songs.iter().map(|s| json!({ "id": s.id, "length": s.duration().unwrap_or(0.0) })).collect();
    let title = tf("{0} (Joined)", &[&plain_title(&songs[0])]);
    Ok(json!({
        "event": "form",
        "title": t("Join the marked songs in Studio"),
        "intro": tf("Joins {0} songs one after another, in the list's order, in a Suno Studio project, and exports them as one new song.", &[&songs.len()]),
        "fields": [
            text("title", "_Title", &title),
            { "kind": "button", "label": plain(t("Join")), "request": { "op": "join_studio", "parts": parts, "title": title } },
        ],
    }))
}

/// Account, My taste: Suno's own summary of what you make and like.
pub fn my_taste(summary: Option<String>) -> Value {
    let text = summary.unwrap_or_else(|| t("Suno has no summary of your taste yet. It writes one once you've made and liked more songs."));
    crate::page(t("My taste, as Suno sums it up"), text)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use tinpan_core::billing::BillingInfo;

    use super::*;

    fn state() -> State {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        // No capabilities or combinations listed: Suno's older table, which lets this model do all of these.
        let billing: BillingInfo = serde_json::from_value(json!({ "models": [{ "external_key": "chirp-crow", "name": "v5", "is_default_model": true, "can_use": true }] })).unwrap();
        state.billing = Some(billing);
        state
    }

    fn song(id: &str, title: &str) -> SunoClip {
        SunoClip::from_value(&json!({ "id": id, "title": title, "status": "complete", "metadata": { "duration": 125.0, "tags": "folk", "prompt": "La la" } })).unwrap()
    }

    /// What a form's button sends once every field holds `values`.
    fn pressed(form: &Value, values: Value) -> Value {
        let mut request = form["fields"].as_array().unwrap().iter().find(|f| f["kind"] == "button").unwrap()["request"].clone();
        request["values"] = values;
        request
    }

    fn generated(state: &mut State) -> GenerateRequest {
        let Some(Command::Generate { request, job: true, .. }) = state.then.pop() else { panic!("nothing was sent") };
        *request
    }

    #[test]
    fn twelve_stems_and_one_part_go_to_sunos_stem_model() {
        let mut state = state();
        let rain = song("a", "Rain");
        asked("twelve_stems", &json!({}), &rain, &mut state).unwrap();
        let split = generated(&mut state);
        assert_eq!((split.model.as_str(), split.task.as_deref(), split.stem.map(|s| s.task)), (create::STEM_MODEL, Some("gen_stem"), Some("twelve".to_string())));
        let form = asked("pull_out_form", &json!({}), &rain, &mut state).unwrap();
        assert_eq!(form["fields"][0]["choices"].as_array().unwrap().len(), create::STEM_GROUPS.len() + create::STEM_INSTRUMENTS.len());
        asked("pull_out", &pressed(&form, json!({ "part": 2 })), &rain, &mut state).unwrap();
        assert_eq!(generated(&mut state).stem.and_then(|s| s.name).as_deref(), Some("Drum Kit"));
        asked("pull_out", &pressed(&form, json!({ "part": 12 })), &rain, &mut state).unwrap();
        assert_eq!(generated(&mut state).stem.and_then(|s| s.name).as_deref(), Some(create::STEM_INSTRUMENTS[0]));
        assert!(asked("pull_out", &pressed(&form, json!({ "part": 9999 })), &rain, &mut state).is_err());
    }

    #[test]
    fn a_section_is_checked_before_it_is_sent() {
        let mut state = state();
        let rain = song("a", "Rain");
        let form = asked("section_form", &json!({}), &rain, &mut state).unwrap();
        assert_eq!((&form["fields"][0]["value"], &form["fields"][1]["value"]), (&json!("0:47"), &json!("1:17")), "the middle 30 seconds");
        assert!(asked("replace_section", &pressed(&form, json!({ "from": "1:00", "to": "0:30" })), &rain, &mut state).is_err());
        assert!(asked("replace_section", &pressed(&form, json!({ "from": "0:00", "to": "2:05" })), &rain, &mut state).is_err(), "over two minutes");
        assert!(state.then.is_empty());
        asked("replace_section", &pressed(&form, json!({ "from": "0:30", "to": "1:00", "words": "new words" })), &rain, &mut state).unwrap();
        let request = generated(&mut state);
        assert_eq!((request.task.as_deref(), request.prompt.as_str(), request.title.as_str()), (Some("infill"), "new words", "Rain (Section)"));
        assert_eq!(request.infill.map(|i| (i.start, i.end)), Some((30.0, 60.0)));
    }

    #[test]
    fn a_mashup_needs_a_marked_song_and_is_made_with_it() {
        let mut state = state();
        let rain = song("a", "Rain");
        assert!(mashup_form(&json!({ "clips": [rain] }), &rain, &state).is_err(), "only this song is marked");
        let form = mashup_form(&json!({ "clips": [rain, song("b", "Snow")] }), &rain, &state).unwrap();
        assert_eq!(form["fields"][0]["value"], "Rain x Snow");
        asked("song_mashup", &pressed(&form, json!({ "style": "pop" })), &rain, &mut state).unwrap();
        let request = generated(&mut state);
        assert_eq!((request.mashup_clip_ids, request.instrumental), (Some(vec!["a".to_string(), "b".to_string()]), true));
    }

    #[test]
    fn songs_made_from_parts_say_what_is_missing() {
        let mut state = state();
        let rain = song("a", "Rain");
        let sent = |values: Value| json!({ "models": ["chirp-crow"], "values": values });
        assert!(asked("add_vocals", &sent(json!({ "lyrics": " " })), &rain, &mut state).is_err());
        assert!(asked("add_instrumental", &sent(json!({ "style": "" })), &rain, &mut state).is_err());
        assert!(asked("sample", &sent(json!({ "style": "" })), &rain, &mut state).is_err());
        assert!(asked("sample", &sent(json!({ "style": "jazz", "from": "0:20", "to": "0:10" })), &rain, &mut state).is_err());
        assert!(asked("around", &sent(json!({ "add": "" })), &rain, &mut state).is_err());
        assert!(state.then.is_empty());
        asked("around", &sent(json!({ "add": "bass, piano", "from": "", "to": "" })), &rain, &mut state).unwrap();
        let request = generated(&mut state);
        assert_eq!(request.stem_condition.map(|s| (s.add, s.start, s.end)), Some(("add bass, piano".to_string(), None, None)));
        asked("add_vocals", &sent(json!({ "lyrics": "Fa la", "voice": 2 })), &rain, &mut state).unwrap();
        let request = generated(&mut state);
        assert_eq!((request.overpainting_clip_id.as_deref(), request.task.as_deref(), request.vocal_gender.as_deref()), (Some("a"), Some("overpainting"), Some("f")));
    }

    #[test]
    fn joining_needs_two_finished_songs_and_sends_them_in_order() {
        let mut state = state();
        assert!(list_asked("join_studio_form", &json!({ "clips": [song("a", "Rain")] }), &mut state).is_err());
        let form = list_asked("join_studio_form", &json!({ "clips": [song("a", "Rain"), song("b", "Snow")] }), &mut state).unwrap();
        assert_eq!(form["fields"][0]["value"], "Rain (Joined)");
        list_asked("join_studio", &pressed(&form, json!({ "title": "" })), &mut state).unwrap();
        let Some(Command::JoinInStudio { title, parts }) = state.then.pop() else { panic!("nothing was sent") };
        assert_eq!((title.as_str(), parts.iter().map(|p| p.0.as_str()).collect::<Vec<_>>()), ("Rain (Joined)", vec!["a", "b"]));
        assert_eq!(my_taste(None)["event"], "page");
    }
}
