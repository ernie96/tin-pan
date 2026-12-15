//! What's made from a song (the desktop's Song menu, Make from it), and changing its title and lyrics.
//! Each is a form the app shows; what comes back is checked and sent to Suno as the desktop does it. The
//! songs they start go to the top of the library and are followed until they're ready, like new songs.

use serde_json::{Value, json};
use tinpan_core::Error;
use tinpan_core::clip::{SunoClip, format_time};
use tinpan_core::create::{self, GenerateRequest, Mode, RemasterRequest, SunoModel};
use tinpan_core::i18n::{t, tf};
use tinpan_core::obfuscate::{self, ObfuscationMode};
use tinpan_net::{Change, Command, EditJob};

use crate::{State, parts, plain, say, writing};

/// Suno's own values for remaster strength (variation_category) and kind (style_profile), with their words.
const STRENGTHS: [(&str, &str); 3] = [("subtle", "Subtle"), ("normal", "Normal"), ("high", "High")];
const PROFILES: [(&str, &str); 3] = [("natural", "Natural"), ("boost", "Boost"), ("clarity", "Clarity")];

/// Suno only remasters songs up to this long.
const LONGEST_REMASTER: f64 = 960.0;
const LONGEST_TITLE: usize = 100;
const LONGEST_PERSONA_NAME: usize = 80;

/// The forms that need the plan's models before they can be shown.
const NEEDS_PLAN: [&str; 11] = [
    "around_form",
    "extend_form",
    "cover_form",
    "inspire_form",
    "remaster_form",
    "reuse_prompt",
    "add_vocals_form",
    "add_instrumental_form",
    "section_form",
    "song_mashup_form",
    "sample_form",
];

/// One request about a song that isn't among the plain ones in lib.rs. Requests to Suno go in
/// `state.then`, which is sent as soon as this returns.
pub fn asked(op: &str, request: &Value, clip: SunoClip, mine: bool, state: &mut State) -> Result<Value, Error> {
    if NEEDS_PLAN.contains(&op) && state.billing.is_none() {
        // Asked for again when the plan is in.
        state.wanted_form = Some(request.clone());
        state.then.push(Command::Account { say: None });
        return Ok(json!({}));
    }
    let sent = Sent { request, values: &request["values"] };
    match op {
        "make_from" => Ok(menu(&clip, mine, &request["clips"], state)),
        "edit_form" => Ok(edit_form(&clip, mine)),
        "edit" => edit(&sent, clip, mine, state),
        "extend_form" => finished(&clip).and_then(|()| extend_form(&clip, state)),
        "extend" => extend(&sent, &clip, state),
        // The song's words come first (stored, or its timed lyrics), then the form.
        "cover_form" => {
            finished(&clip)?;
            models_for(state, "cover", "covers", &["cover"])?;
            state.then.push(Command::CoverLyrics { clip: Box::new(clip) });
            Ok(json!({}))
        }
        "cover" => cover(&sent, &clip, state),
        "inspire_form" => finished(&clip).and_then(|()| inspire_form(&clip, state)),
        "inspire" => inspire(&sent, &clip, state),
        "reuse_prompt" => Ok(crate::making::reuse(&clip, state)),
        "remaster_form" => finished(&clip).and_then(|()| remaster_form(&clip, state)),
        "remaster" => remaster(&sent, &clip, state),
        "whole_song" => {
            finished(&clip)?;
            Ok(start_edit(&clip, tf("Joining the parts of {0}.", &[&clip.display_title()]), EditJob::WholeSong, state))
        }
        "stems" => {
            finished(&clip)?;
            Ok(start_edit(&clip, tf("Splitting into stems: {0}.", &[&clip.display_title()]), EditJob::Stems, state))
        }
        "speed_form" => finished(&clip).map(|()| speed_form(&clip)),
        "speed" => speed(&sent, &clip, state),
        "reverse_form" => finished(&clip).map(|()| reverse_form(&clip)),
        "reverse" => {
            let name = sent.title_or(&clip, &t("Reversed"));
            Ok(start_edit(&clip, tf("Reversing {0}.", &[&clip.display_title()]), EditJob::Reverse { title: name }, state))
        }
        "crop_form" => finished(&clip).map(|()| crop_form(&clip)),
        "crop" => crop(&sent, &clip, state),
        "fade_form" => finished(&clip).map(|()| fade_form(&clip)),
        "fade" => fade(&sent, &clip, state),
        // Suno makes it while you carry on; you hear when it's ready.
        "make_video" => {
            finished(&clip)?;
            let said = tf("Making the video for {0}. You'll hear when it's ready.", &[&clip.display_title()]);
            state.then.push(Command::MakeVideo { clip: Box::new(clip.clone()) });
            state.changing.entry(clip.id.clone()).or_insert((clip, mine));
            Ok(say(said))
        }
        "persona_form" => finished(&clip).map(|()| persona_form(&clip)),
        "make_persona" => {
            let name: String = sent.text("name").chars().take(LONGEST_PERSONA_NAME).collect();
            if name.is_empty() {
                return Err(Error::api(t("Give the persona a name.")));
            }
            state.then.push(Command::MakePersona { clip_id: clip.id, name, description: sent.text("description"), public: sent.ticked("public") });
            Ok(json!({}))
        }
        op if parts::OPS.contains(&op) => parts::asked(op, request, &clip, state),
        other => Err(Error::api(format!("Unknown request: {other}"))),
    }
}

/// Suno only extends, covers or remasters a song once it's finished.
pub(crate) fn finished(clip: &SunoClip) -> Result<(), Error> {
    if clip.is_complete() {
        return Ok(());
    }
    Err(Error::api(if clip.has_failed() { t("That song failed to generate.") } else { t("That song isn't finished yet.") }))
}

/// Make from it, as a list to pick from; picking one closes it. `marked`: the marked songs of the list the song
/// is in, which Mashup is made with.
fn menu(clip: &SunoClip, mine: bool, marked: &Value, state: &State) -> Value {
    // The desktop's dots can come before what the plan allows ("Remaster... (2 free left)"); the phone shows none.
    let row = |(label, op): &(&str, &str)| {
        let mut open = json!({ "op": op, "clip": clip, "mine": mine });
        if *op == "song_mashup_form" {
            open["clips"] = marked.clone();
        }
        json!({ "id": "", "text": plain(menu_label(label, op, state).replace("...", "")), "open": open, "once": true })
    };
    let entries = [
        ("_Extend...", "extend_form"),
        ("_Cover...", "cover_form"),
        ("Use as _inspiration...", "inspire_form"),
        ("Re_use prompt", "reuse_prompt"),
        ("Re_master...", "remaster_form"),
        ("_Get whole song", "whole_song"),
        ("S_tems", "stems"),
        ("Split into _12 stems (50 credits)", "twelve_stems"),
        ("Pu_ll out one part...", "pull_out_form"),
        ("_Add vocals...", "add_vocals_form"),
        ("Add i_nstrumental...", "add_instrumental_form"),
        ("Replace a section...", "section_form"),
        ("Mashup with the marked song...", "song_mashup_form"),
        ("Sample it...", "sample_form"),
        ("Build a song around it...", "around_form"),
        ("Change s_peed...", "speed_form"),
        ("Re_verse...", "reverse_form"),
        ("Cr_op...", "crop_form"),
        ("_Fade in or out...", "fade_form"),
        ("Make a vi_deo", "make_video"),
        ("Make a pe_rsona...", "persona_form"),
    ];
    json!({ "event": "list", "title": plain(t("_Make from it")), "rows": entries.iter().map(row).collect::<Vec<_>>() })
}

/// Cover and Remaster say what the plan allows, as the desktop's Song menu does: the free ones left on the
/// free plan, or that remasters need Pro or Premier once none are left.
fn menu_label(label: &str, op: &str, state: &State) -> String {
    let Some(billing) = &state.billing else { return t(label) };
    let paid = billing.is_paid();
    let free = paid == Some(false);
    match op {
        "cover_form" if free && billing.free_covers_left.is_some() => tf("_Cover... ({0} free left)", &[&billing.free_covers_left.unwrap_or(0)]),
        "remaster_form" if free && billing.free_remasters_left.is_some_and(|n| n > 0) => tf("Re_master... ({0} free left)", &[&billing.free_remasters_left.unwrap_or(0)]),
        "remaster_form" if paid != Some(true) => tf("{0} (needs Pro or Premier)", &[&t("Re_master...")]),
        _ => t(label),
    }
}

// ── What a form is made of ──────────────────────────────────────────

pub(crate) fn text(id: &str, label: &str, value: &str) -> Value {
    json!({ "id": id, "label": plain(t(label)), "kind": "text", "value": value })
}

pub(crate) fn lines(id: &str, label: &str, value: &str) -> Value {
    json!({ "id": id, "label": plain(t(label)), "kind": "lines", "value": value })
}

fn number(id: &str, label: &str, value: i64) -> Value {
    json!({ "id": id, "label": plain(t(label)), "kind": "number", "value": value.to_string() })
}

pub(crate) fn check(id: &str, label: &str, value: bool) -> Value {
    json!({ "id": id, "label": plain(t(label)), "kind": "check", "value": value })
}

pub(crate) fn choice(id: &str, label: &str, choices: Vec<String>, at: usize) -> Value {
    json!({ "id": id, "label": plain(t(label)), "kind": "choice", "choices": choices, "value": at })
}

/// A number from 0 to 100 Suno can also choose itself: the tick box, then the number.
fn slider(id: &str, label: &str, suno_label: &str) -> [Value; 2] {
    [check(&format!("suno_{id}"), suno_label, true), number(id, label, 50)]
}

/// A form about one song. Its one button sends `op` with the song and whatever else `carried` holds.
pub(crate) fn form(title: String, intro: String, mut fields: Vec<Value>, button: &str, op: &str, clip: &SunoClip, mut carried: Value) -> Value {
    carried["op"] = json!(op);
    carried["clip"] = json!(clip);
    fields.push(json!({ "kind": "button", "label": plain(t(button)), "request": carried }));
    // A tab of its own, as Create is: it stays after sending, for another variation.
    json!({ "event": "form", "tab": true, "title": title, "intro": intro, "fields": fields })
}

/// A form as it came back: the request its button carried and every field's value.
pub(crate) struct Sent<'a> {
    pub(crate) request: &'a Value,
    pub(crate) values: &'a Value,
}

impl Sent<'_> {
    pub(crate) fn text(&self, id: &str) -> String {
        self.values[id].as_str().unwrap_or("").trim().to_string()
    }

    pub(crate) fn ticked(&self, id: &str) -> bool {
        self.values[id].as_bool().unwrap_or(false)
    }

    pub(crate) fn chosen(&self, id: &str) -> usize {
        self.values[id].as_u64().unwrap_or(0) as usize
    }

    /// A number box's value within its range; one that isn't a number counts as `otherwise`.
    fn number(&self, id: &str, otherwise: f64, min: f64, max: f64) -> f64 {
        self.text(id).replace(',', ".").parse::<f64>().ok().filter(|n| n.is_finite()).unwrap_or(otherwise).clamp(min, max)
    }

    /// A number box that must hold a number in its range (empty counts as `otherwise`), or what to say.
    fn within(&self, id: &str, label: &str, otherwise: f64, min: f64, max: f64) -> Result<f64, Error> {
        let typed = self.text(id);
        if typed.is_empty() {
            return Ok(otherwise);
        }
        typed.replace(',', ".").parse::<f64>().ok().filter(|n| (min..=max).contains(n)).ok_or_else(|| Error::api(tf("{0} must be from {1} to {2}.", &[&plain(t(label)), &trim(min), &trim(max)])))
    }

    fn percent(&self, id: &str) -> Option<f64> {
        (!self.ticked(&format!("suno_{id}"))).then(|| self.number(id, 50.0, 0.0, 100.0))
    }

    /// A time box's seconds within the song, or what to say about it.
    fn time(&self, id: &str, name: &str, max: f64) -> Result<f64, Error> {
        seconds(&self.text(id)).filter(|s| (0.0..=max).contains(s)).ok_or_else(|| Error::api(tf("{0} must be between {1} and {2}.", &[&t(name), &format_time(0.0), &format_time(max)])))
    }

    /// The typed title, or "Rain (Reversed)" when none was.
    fn title_or(&self, clip: &SunoClip, suffix: &str) -> String {
        Some(self.text("title")).filter(|typed| !typed.is_empty()).unwrap_or_else(|| titled(clip, suffix))
    }

    /// The id behind the chosen line of a list whose ids the form carried.
    fn carried(&self, list: &str, at: usize) -> Option<String> {
        self.request[list].get(at).and_then(Value::as_str).map(str::to_string)
    }

    /// The chosen model, as the plan has it now.
    pub(crate) fn model(&self, state: &State) -> Result<SunoModel, Error> {
        let key = self.carried("models", self.chosen("model"));
        let plan = state.billing.as_ref().map(|billing| create::usable(&billing.models)).unwrap_or_default();
        plan.into_iter().find(|model| Some(&model.external_key) == key.as_ref()).ok_or_else(|| Error::api(t("Models haven't loaded yet.")))
    }

    /// The chosen persona; the list's first line is No persona.
    fn persona(&self) -> Option<String> {
        self.chosen("persona").checked_sub(1).and_then(|at| self.carried("personas", at))
    }

    /// The chosen workspace; None for My Workspace, where new songs go anyway.
    pub(crate) fn workspace(&self) -> Option<String> {
        self.carried("workspaces", self.chosen("workspace")).filter(|id| id != "default")
    }

    pub(crate) fn lyrics(&self) -> String {
        obfuscate::obfuscate_lyrics(&self.text("lyrics"), ObfuscationMode::from_index(self.chosen("obfuscate")), true)
    }
}

/// Seconds, or minutes:seconds; "." or "," before the fraction.
pub(crate) fn seconds(text: &str) -> Option<f64> {
    let number = |text: &str| text.trim().replace(',', ".").parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0);
    match text.split_once(':') {
        Some((minutes, rest)) => Some(f64::from(minutes.trim().parse::<u32>().ok()?) * 60.0 + number(rest).filter(|s| *s < 60.0)?),
        None => number(text),
    }
}

/// "Rain (Reversed)", or the suffix alone for a song with no title.
fn titled(clip: &SunoClip, suffix: &str) -> String {
    match clip.title.as_deref().map(str::trim).filter(|title| !title.is_empty()) {
        Some(title) => format!("{title} ({suffix})"),
        None => suffix.to_string(),
    }
}

/// 1.5 as "1.5" and 2.0 as "2".
fn trim(value: f64) -> String {
    format!("{value:.2}").trim_end_matches('0').trim_end_matches('.').to_string()
}

pub(crate) fn style_of(clip: &SunoClip) -> &str {
    clip.metadata.as_ref().and_then(|m| m.tags.as_deref()).unwrap_or("")
}

pub(crate) fn voices() -> Vec<String> {
    vec![t("Any voice"), t("Male vocals"), t("Female vocals")]
}

/// The models that can make `what` with these sources, as Suno's web client offers them, and the one to
/// start on. Picking one Suno can't use was a way to get "song failed".
pub(crate) fn models_for(state: &State, task: &str, what: &str, conditions: &[&str]) -> Result<(Vec<SunoModel>, usize), Error> {
    let plan = state.billing.as_ref().map(|billing| create::usable(&billing.models)).unwrap_or_default();
    if plan.is_empty() {
        return Err(Error::api(t("Models haven't loaded yet.")));
    }
    let fits = create::models_for(&plan, task, conditions);
    if fits.is_empty() {
        return Err(Error::api(tf("None of the models on your plan can make {0}.", &[&t(what)])));
    }
    let at = create::starting_model(&fits, &state.last_model);
    Ok((fits, at))
}

pub(crate) fn model_choice(models: &[SunoModel], at: usize) -> Value {
    choice("model", "_Model", models.iter().map(SunoModel::display_name).collect(), at)
}

pub(crate) fn keys(models: &[SunoModel]) -> Vec<&str> {
    models.iter().map(|model| model.external_key.as_str()).collect()
}

/// The Persona list, No persona first, and the id behind each line after it, taken when the form opens
/// so personas read again meanwhile can't swap one for another.
pub(crate) fn persona_choice(state: &State) -> (Value, Vec<&str>) {
    let mut names = vec![t("No persona")];
    names.extend(state.personas.iter().map(|persona| persona.name.clone()));
    (choice("persona", "_Persona", names, 0), state.personas.iter().map(|persona| persona.id.as_str()).collect())
}

/// The Workspace list, My Workspace first (id "default"), and the id behind each line.
pub(crate) fn workspace_choice(state: &State) -> (Value, Vec<&str>) {
    let others = || state.workspaces.iter().filter(|workspace| workspace.id != "default");
    let mut names = vec![t("My Workspace")];
    names.extend(others().map(|workspace| workspace.name.clone()));
    let mut ids = vec!["default"];
    ids.extend(others().map(|workspace| workspace.id.as_str()));
    (choice("workspace", "Workspace", names, 0), ids)
}

/// Sends a song made from another (extend, cover, inspiration), saying what started.
pub(crate) fn start(starting: String, request: GenerateRequest, model: &SunoModel, state: &mut State) -> Result<Value, Error> {
    if request.has_sliders() && model.takes_sliders() == Some(false) {
        return Err(Error::api(tf("{0} doesn't take weirdness or influence numbers. Tick Let Suno choose for each, or choose another model.", &[&model.display_name()])));
    }
    if let Some(problem) = request.check_lengths(model.limits()) {
        return Err(Error::api(problem));
    }
    state.then.push(Command::Generate { request: Box::new(request), model_takes_voice: model.takes_voice_personas(), job: true });
    Ok(say(starting))
}

fn start_edit(clip: &SunoClip, starting: String, job: EditJob, state: &mut State) -> Value {
    state.then.push(Command::Edit { clip_id: clip.id.clone(), job });
    say(starting)
}

// ── Title and lyrics ────────────────────────────────────────────────

fn edit_form(clip: &SunoClip, mine: bool) -> Value {
    let fields = vec![text("title", "_Title", clip.title.as_deref().unwrap_or("")), lines("lyrics", "_Lyrics", clip.lyrics().unwrap_or(""))];
    let intro = t("Changes what Suno shows for this song. The audio stays the same.");
    form(tf("Edit {0}", &[&clip.display_title()]), intro, fields, "Save", "edit", clip, json!({ "mine": mine }))
}

/// Only what was changed goes to Suno.
fn edit(sent: &Sent, clip: SunoClip, mine: bool, state: &mut State) -> Result<Value, Error> {
    let typed: String = sent.text("title").chars().take(LONGEST_TITLE).collect();
    let title = Some(typed).filter(|new| new != clip.title.as_deref().unwrap_or("").trim());
    let lyrics = Some(sent.text("lyrics")).filter(|new| new != clip.lyrics().unwrap_or(""));
    if title.is_some() || lyrics.is_some() {
        state.then.push(Command::Change { clip_id: clip.id.clone(), change: Change::Details { title, lyrics } });
        // One with another change on its way keeps that change.
        state.changing.entry(clip.id.clone()).or_insert((clip, mine));
    }
    Ok(json!({}))
}

// ── Extend ──────────────────────────────────────────────────────────

/// Uploaded audio is extended with its own task.
fn extend_task(clip: &SunoClip) -> &'static str {
    if clip.metadata.as_ref().and_then(|m| m.kind.as_deref()) == Some("upload") { "upload_extend" } else { "extend" }
}

fn extend_form(clip: &SunoClip, state: &State) -> Result<Value, Error> {
    let (models, at) = models_for(state, extend_task(clip), "extensions", &["extend"])?;
    let length = clip.duration().unwrap_or(0.0);
    let (persona, personas) = persona_choice(state);
    let (workspace, workspaces) = workspace_choice(state);
    let mut fields = vec![
        text("from", "Extend f_rom (seconds, or minutes:seconds)", &if length > 0.0 { format_time(length.floor()) } else { String::new() }),
        text("title", "_Title", clip.title.as_deref().unwrap_or("")),
        lines("lyrics", "_Lyrics for the new part", ""),
        choice("obfuscate", "Lyrics obfuscation", obfuscate::choices(), 0),
        text("style", "_Style", style_of(clip)),
        writing::boost_button(),
        writing::ideas_button(),
        text("exclude", "_Exclude styles", ""),
        model_choice(&models, at),
    ];
    fields.extend(slider("weirdness", "_Weirdness", "Let Suno choose the weirdness"));
    fields.extend(slider("influence", "Style in_fluence", "Let Suno choose the style influence"));
    fields.extend([persona, choice("voice", "_Voice", voices(), 0), check("max_mode", "Ma_x mode", false), workspace]);
    let intro = tf("Continues {0} from a point you choose. Leave lyrics empty to let Suno carry on. Use Get whole song afterwards to join the parts.", &[&clip.display_title()]);
    let carried = json!({ "models": keys(&models), "personas": personas, "workspaces": workspaces });
    Ok(form(tf("Extend {0}", &[&clip.display_title()]), intro, fields, "Extend", "extend", clip, carried))
}

fn extend(sent: &Sent, clip: &SunoClip, state: &mut State) -> Result<Value, Error> {
    let length = clip.duration().unwrap_or(0.0);
    let at = sent.time("from", "Extend from", if length > 0.0 { length } else { 3600.0 })?;
    let model = sent.model(state)?;
    let mut request = GenerateRequest::new(&model.external_key, Mode::Custom);
    request.title = sent.text("title");
    request.prompt = sent.lyrics();
    request.tags = sent.text("style");
    request.negative_tags = sent.text("exclude");
    request.continue_clip_id = Some(clip.id.clone());
    request.continue_at = Some(at);
    request.task = Some(extend_task(clip).to_string());
    request.persona_id = sent.persona();
    request.weirdness = sent.percent("weirdness");
    request.style_influence = sent.percent("influence");
    request.max_mode = sent.ticked("max_mode");
    request.vocal_gender = create::vocal_gender(sent.chosen("voice"));
    request.is_remix = true;
    request.workspace_id = sent.workspace();
    start(tf("Extending {0}.", &[&clip.display_title()]), request, &model, state)
}

// ── Cover ───────────────────────────────────────────────────────────

/// The form, once the song's words are in.
pub fn cover_form(clip: &SunoClip, original: &str, state: &State) -> Result<Value, Error> {
    let (models, at) = models_for(state, "cover", "covers", &["cover"])?;
    let was_instrumental = clip.metadata.as_ref().and_then(|m| m.make_instrumental) == Some(true) || original.is_empty();
    let start_title = clip.title.as_deref().map(str::trim).filter(|title| !title.is_empty()).map(|title| tf("{0} (Cover)", &[&title])).unwrap_or_default();
    let (persona, personas) = persona_choice(state);
    let (workspace, workspaces) = workspace_choice(state);
    let mut fields = vec![
        text("title", "_Title", &start_title),
        lines("lyrics", "_Lyrics (change them, or keep the original words)", original),
        choice("obfuscate", "Lyrics obfuscation", obfuscate::choices(), 0),
        text("change", "_How to change the lyrics (for example: make the chorus rhyme)", ""),
        text("style", "New _style", style_of(clip)),
        writing::button("_Rewrite the lyrics now", json!({ "op": "cowrite", "into": "lyrics" })),
        writing::button("Back to the ori_ginal words", json!({ "op": "original_words", "words": original })),
        check("instrumental", "_Instrumental (no singing)", was_instrumental),
        check("mumble", "M_umble: sing sounds instead of words", false),
        writing::boost_button(),
        writing::ideas_button(),
        text("exclude", "_Exclude styles", ""),
    ];
    fields.extend(slider("audio", "_Audio influence: how closely to follow the original", "Let Suno choose the audio influence"));
    fields.extend(slider("weirdness", "_Weirdness", "Let Suno choose the weirdness"));
    fields.extend(slider("influence", "Style in_fluence", "Let Suno choose the style influence"));
    fields.extend([choice("variety", "Variety (v6 and later)", create::variety_choices(), 0), choice("length", "Song length (v6 and later)", create::length_choices(), 0)]);
    fields.extend([model_choice(&models, at), persona, choice("voice", "_Voice", voices(), 0), check("max_mode", "Ma_x mode", false), workspace]);
    let intro = tf("Makes a new version of {0} in another style, keeping its melody. The lyrics start as the original words.", &[&clip.display_title()]);
    let carried = json!({ "models": keys(&models), "personas": personas, "workspaces": workspaces });
    Ok(form(tf("Cover {0}", &[&clip.display_title()]), intro, fields, "Make cover", "cover", clip, carried))
}

fn cover(sent: &Sent, clip: &SunoClip, state: &mut State) -> Result<Value, Error> {
    let no_words = sent.ticked("instrumental");
    let mumbling = !no_words && sent.ticked("mumble");
    if !no_words && !mumbling && sent.text("lyrics").is_empty() {
        return Err(Error::api(t("Add lyrics, or tick Instrumental or Mumble.")));
    }
    let model = sent.model(state)?;
    if mumbling && !model.takes_mumble() {
        return Err(Error::api(t("The model you chose can't mumble. Choose v4.5+ or newer, or untick Mumble.")));
    }
    let persona = sent.persona();
    if persona.is_some() && !model.supports("cover", &["persona", "cover"]) && !model.supports("cover", &["vox", "cover"]) {
        return Err(Error::api(tf("{0} can't make a cover with a persona. Choose No persona, or another model.", &[&model.display_name()])));
    }
    let mut request = GenerateRequest::new(&model.cover_key(), Mode::Custom);
    request.title = sent.text("title");
    request.prompt = if no_words { String::new() } else { sent.lyrics() };
    request.instrumental = no_words;
    request.tags = sent.text("style");
    request.negative_tags = sent.text("exclude");
    request.cover_clip_id = Some(clip.id.clone());
    request.task = Some("cover".into());
    request.persona_id = persona;
    request.audio_influence = sent.percent("audio");
    request.weirdness = sent.percent("weirdness");
    request.style_influence = sent.percent("influence");
    request.max_mode = sent.ticked("max_mode");
    request.vocal_gender = if no_words { None } else { create::vocal_gender(sent.chosen("voice")) };
    request.mumble = mumbling;
    request.variety = create::chosen_variety(&model, sent.chosen("variety"));
    request.length = model.variety_default().and(create::chosen_length(sent.chosen("length")));
    request.is_remix = true;
    request.workspace_id = sent.workspace();
    start(tf("Covering {0}.", &[&clip.display_title()]), request, &model, state)
}

// ── Use as inspiration ──────────────────────────────────────────────

fn inspire_form(clip: &SunoClip, state: &State) -> Result<Value, Error> {
    let (models, at) = models_for(state, "playlist_condition", "songs inspired by another", &["playlist"])?;
    let (workspace, workspaces) = workspace_choice(state);
    let mut fields = vec![
        text("title", "_Title", ""),
        lines("lyrics", "_Lyrics", ""),
        choice("obfuscate", "Lyrics obfuscation", obfuscate::choices(), 0),
        check("instrumental", "_Instrumental (no singing)", false),
        text("style", "_Style", style_of(clip)),
        writing::boost_button(),
        writing::ideas_button(),
        text("exclude", "_Exclude styles", ""),
        model_choice(&models, at),
    ];
    fields.extend(slider("weirdness", "_Weirdness", "Let Suno choose the weirdness"));
    fields.extend(slider("influence", "Style in_fluence", "Let Suno choose the style influence"));
    fields.extend([choice("voice", "_Voice", voices(), 0), check("max_mode", "Ma_x mode", false), workspace]);
    let intro = tf("Makes a new song that takes after {0}: its sound and feel, with your own lyrics and style.", &[&clip.display_title()]);
    let carried = json!({ "models": keys(&models), "workspaces": workspaces });
    Ok(form(tf("Use {0} as inspiration", &[&clip.display_title()]), intro, fields, "Make song", "inspire", clip, carried))
}

fn inspire(sent: &Sent, clip: &SunoClip, state: &mut State) -> Result<Value, Error> {
    let no_words = sent.ticked("instrumental");
    if !no_words && sent.text("lyrics").is_empty() {
        return Err(Error::api(t("Add lyrics, or tick Instrumental.")));
    }
    let model = sent.model(state)?;
    let mut request = GenerateRequest::new(&model.external_key, Mode::Custom);
    request.title = sent.text("title");
    request.prompt = if no_words { String::new() } else { sent.lyrics() };
    request.instrumental = no_words;
    request.tags = sent.text("style");
    request.negative_tags = sent.text("exclude");
    request.task = Some("playlist_condition".into());
    request.playlist_id = Some("inspiration".into());
    request.playlist_clip_ids = Some(vec![clip.id.clone()]);
    request.weirdness = sent.percent("weirdness");
    request.style_influence = sent.percent("influence");
    request.max_mode = sent.ticked("max_mode");
    request.vocal_gender = if no_words { None } else { create::vocal_gender(sent.chosen("voice")) };
    request.workspace_id = sent.workspace();
    start(tf("Making a song inspired by {0}.", &[&clip.display_title()]), request, &model, state)
}

// ── Remaster ────────────────────────────────────────────────────────

fn remaster_form(clip: &SunoClip, state: &State) -> Result<Value, Error> {
    let Some(billing) = &state.billing else { return Err(Error::api(t("Models haven't loaded yet."))) };
    if billing.is_paid() == Some(false) && billing.free_remasters_left.unwrap_or(0) <= 0 {
        return Err(Error::api(t("Remasters need Pro or Premier.")));
    }
    let models = create::remaster_models(&billing.remaster_models);
    if models.is_empty() {
        return Err(Error::api(t("Suno offers no remaster models to this account.")));
    }
    if clip.duration().is_some_and(|length| length > LONGEST_REMASTER) {
        return Err(Error::api(t("Suno only remasters songs up to 16 minutes long.")));
    }
    let words = |all: &[(&str, &str)]| all.iter().map(|(_, word)| t(word)).collect::<Vec<_>>();
    let (workspace, workspaces) = workspace_choice(state);
    let fields = vec![
        choice("model", "Remaster _model", models.iter().map(SunoModel::display_name).collect(), models.iter().position(|model| model.is_default).unwrap_or(0)),
        choice("strength", "Remaster s_trength", words(&STRENGTHS), 1),
        choice("profile", "Remaster _kind", words(&PROFILES), 1),
        text("style", "_Style (optional)", ""),
        // Each starts at Suno's own value, so leaving it as it is sends what Suno would use anyway.
        number("freedom", "_Freedom (Suno uses 0)", 0),
        number("tone", "T_one (Suno uses 50)", 50),
        number("clarity", "_Clarity (Suno uses 50)", 50),
        number("fine", "Stre_ngth (Suno uses 50)", 50),
        number("stereo", "Stereo _width (Suno uses 50)", 50),
        workspace,
    ];
    let intro = t("Makes a cleaner, newer-sounding version of the same song. Strength is how much it may change. Kind: Natural stays close to the original, Boost lifts it, Clarity sharpens it. The five numbers are Suno's fine controls.");
    let carried = json!({ "models": keys(&models), "workspaces": workspaces });
    Ok(form(tf("Remaster {0}", &[&clip.display_title()]), intro, fields, "Remaster", "remaster", clip, carried))
}

fn remaster(sent: &Sent, clip: &SunoClip, state: &mut State) -> Result<Value, Error> {
    let Some(model) = sent.carried("models", sent.chosen("model")) else { return Err(Error::api(t("Models haven't loaded yet."))) };
    let fine = |id: &str, label: &str, suno_uses: f64| sent.within(id, label, suno_uses, 0.0, 100.0).map(Some);
    let request = RemasterRequest {
        clip_id: clip.id.clone(),
        model,
        style: sent.text("style"),
        strength: STRENGTHS[sent.chosen("strength").min(STRENGTHS.len() - 1)].0.into(),
        profile: PROFILES[sent.chosen("profile").min(PROFILES.len() - 1)].0.into(),
        freedom: fine("freedom", "_Freedom (Suno uses 0)", 0.0)?,
        tone: fine("tone", "T_one (Suno uses 50)", 50.0)?,
        clarity: fine("clarity", "_Clarity (Suno uses 50)", 50.0)?,
        fine_strength: fine("fine", "Stre_ngth (Suno uses 50)", 50.0)?,
        stereo_width: fine("stereo", "Stereo _width (Suno uses 50)", 50.0)?,
    };
    state.then.push(Command::Remaster { request: Box::new(request), workspace_id: sent.workspace() });
    Ok(say(tf("Remastering {0}.", &[&clip.display_title()])))
}

// ── Speed, reverse, crop, fade ──────────────────────────────────────

fn speed_form(clip: &SunoClip) -> Value {
    let fields = vec![
        number("percent", "_Speed in percent: 100 is as it is, 50 is half speed, 200 is double", 100),
        check("keep_pitch", "_Keep the pitch (otherwise it gets higher when faster, like a tape)", true),
        text("title", "_Title", ""),
    ];
    let intro = tf("Makes a new song from {0} at another speed. Leave the title empty for one that says the speed.", &[&clip.display_title()]);
    form(tf("Change the speed of {0}", &[&clip.display_title()]), intro, fields, "Change speed", "speed", clip, json!({}))
}

fn speed(sent: &Sent, clip: &SunoClip, state: &mut State) -> Result<Value, Error> {
    let multiplier = sent.within("percent", "_Speed in percent: 100 is as it is, 50 is half speed, 200 is double", 100.0, 25.0, 400.0)?.round() / 100.0;
    if (multiplier - 1.0).abs() < f64::EPSILON {
        return Err(Error::api(t("Choose a speed other than 100.")));
    }
    let title = sent.title_or(clip, &format!("{}x", trim(multiplier)));
    Ok(start_edit(clip, tf("Changing the speed of {0}.", &[&clip.display_title()]), EditJob::Speed { multiplier, keep_pitch: sent.ticked("keep_pitch"), title }, state))
}

fn reverse_form(clip: &SunoClip) -> Value {
    let fields = vec![text("title", "_Title", &titled(clip, &t("Reversed")))];
    form(tf("Reverse {0}", &[&clip.display_title()]), tf("Makes a new song from {0} played backwards.", &[&clip.display_title()]), fields, "Reverse", "reverse", clip, json!({}))
}

fn crop_form(clip: &SunoClip) -> Value {
    let length = clip.duration().unwrap_or(0.0);
    let fields = vec![
        text("from", "_From (seconds, or minutes:seconds)", &format_time(0.0)),
        text("to", "_To (seconds, or minutes:seconds)", &if length > 0.0 { format_time(length.floor()) } else { String::new() }),
        choice("kind", "_What to do with that part", vec![t("Keep only this part"), t("Take this part out")], 0),
        text("title", "T_itle (empty says what was done)", ""),
    ];
    let intro = tf("Makes a new song from {0} ({1}): keep only the part between From and To, or take that part out.", &[&clip.display_title(), &format_time(length)]);
    form(tf("Crop {0}", &[&clip.display_title()]), intro, fields, "Crop", "crop", clip, json!({}))
}

fn crop(sent: &Sent, clip: &SunoClip, state: &mut State) -> Result<Value, Error> {
    let length = clip.duration().unwrap_or(0.0);
    let max = if length > 0.0 { length } else { 3600.0 };
    let (start, end) = (sent.time("from", "From", max)?, sent.time("to", "To", max)?);
    if end <= start {
        return Err(Error::api(t("To must be later than From.")));
    }
    let remove = sent.chosen("kind") == 1;
    let title = sent.title_or(clip, &if remove { t("Section removed") } else { t("Cropped") });
    Ok(start_edit(clip, tf("Cropping {0}.", &[&clip.display_title()]), EditJob::Crop { start, end, remove, title }, state))
}

fn fade_form(clip: &SunoClip) -> Value {
    let fields = vec![
        number("fade_in", "Fade _in over this many seconds (0 for none)", 0),
        number("fade_out", "Fade _out over this many seconds (0 for none)", 5),
        text("title", "_Title (empty says what was done)", ""),
    ];
    let intro = tf("Makes a new song from {0} that fades in at the start, out at the end, or both.", &[&clip.display_title()]);
    form(tf("Fade {0}", &[&clip.display_title()]), intro, fields, "Fade", "fade", clip, json!({}))
}

fn fade(sent: &Sent, clip: &SunoClip, state: &mut State) -> Result<Value, Error> {
    let over = |id: &str, label: &str| sent.within(id, label, 0.0, 0.0, 60.0).map(|seconds| Some(seconds.round()).filter(|seconds| *seconds > 0.0));
    let (fade_in, fade_out) = (over("fade_in", "Fade _in over this many seconds (0 for none)")?, over("fade_out", "Fade _out over this many seconds (0 for none)")?);
    let suffix = match (fade_in, fade_out) {
        (None, None) => return Err(Error::api(t("Give a fade in, a fade out, or both."))),
        (Some(_), Some(_)) => t("Fade"),
        (Some(_), None) => t("Fade in"),
        (None, Some(_)) => t("Fade out"),
    };
    let title = sent.title_or(clip, &suffix);
    Ok(start_edit(clip, tf("Fading {0}.", &[&clip.display_title()]), EditJob::Fade { fade_in, fade_out, title }, state))
}

// ── Persona ─────────────────────────────────────────────────────────

fn persona_form(clip: &SunoClip) -> Value {
    let fields = vec![
        text("name", "_Name", clip.title.as_deref().unwrap_or("")),
        text("description", "_Description (the voice and style, for example)", style_of(clip)),
        check("public", "_Public: others can use it too", false),
    ];
    let intro = t("A persona keeps this song's voice and style, so new songs, covers and extends can sound like it. Choose it in the Persona box when you make one.");
    form(tf("Make a persona from {0}", &[&clip.display_title()]), intro, fields, "Make persona", "make_persona", clip, json!({}))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use tinpan_core::billing::BillingInfo;
    use tinpan_core::create::Persona;

    use super::*;

    fn state() -> State {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        // A model Suno's older table lets cover and take a persona.
        let billing: BillingInfo = serde_json::from_value(json!({ "models": [{ "external_key": "chirp-crow", "name": "v5", "is_default_model": true, "can_use": true }] })).unwrap();
        state.billing = Some(billing);
        state.personas = vec![Persona { id: "p1".into(), name: "Ana".into() }];
        state
    }

    fn rain() -> SunoClip {
        SunoClip::from_value(&json!({ "id": "abc", "title": "Rain", "status": "complete", "metadata": { "duration": 125.0, "tags": "folk", "prompt": "La la" } })).unwrap()
    }

    /// What a form's button sends once every field holds `values`.
    fn pressed(form: &Value, values: Value) -> Value {
        let mut request = form["fields"].as_array().unwrap().iter().find(|f| f["kind"] == "button" && f["stay"] != true).unwrap()["request"].clone();
        request["values"] = values;
        request
    }

    fn ask(request: &Value, state: &mut State) -> Result<Value, Error> {
        asked(request["op"].as_str().unwrap(), request, SunoClip::from_value(&request["clip"]).unwrap(), true, state)
    }

    #[test]
    fn times_are_seconds_or_minutes_and_seconds() {
        assert_eq!(seconds("90"), Some(90.0));
        assert_eq!(seconds(" 2:05 "), Some(125.0));
        assert_eq!(seconds("1:02,5"), Some(62.5));
        assert_eq!((seconds("1:75"), seconds("x"), seconds(""), seconds("-3")), (None, None, None, None));
    }

    #[test]
    fn the_menu_offers_every_way_to_make_something_and_carries_the_song() {
        let list = asked("make_from", &json!({}), rain(), true, &mut state()).unwrap();
        let rows = list["rows"].as_array().unwrap();
        assert_eq!((list["event"].as_str(), rows.len()), (Some("list"), 21), "the desktop's Make from it, Reuse prompt among them");
        assert!(rows.iter().all(|row| row["open"]["clip"]["id"] == "abc" && row["once"] == true && !row["text"].as_str().unwrap().contains(['_', '.'])));
    }

    #[test]
    fn cover_and_remaster_say_what_the_free_plan_allows_as_the_desktop_does() {
        let mut state = state();
        let label = |state: &mut State, op: &str| {
            let list = asked("make_from", &json!({}), rain(), true, state).unwrap();
            list["rows"].as_array().unwrap().iter().find(|r| r["open"]["op"] == op).unwrap()["text"].as_str().unwrap().to_string()
        };
        state.billing = Some(serde_json::from_value(json!({ "plan": { "plan_key": "free" }, "free_cover_clips_remaining": 3, "free_remasters_remaining": 2 })).unwrap());
        assert!(label(&mut state, "remaster_form").contains('2') && label(&mut state, "cover_form").contains('3'), "the free ones left");
        assert!(asked("remaster_form", &json!({}), rain(), true, &mut state).map_or_else(|e| !e.to_string().contains("Pro"), |_| true), "a free remaster left: it isn't refused for the plan");
        state.billing = Some(serde_json::from_value(json!({ "plan": { "plan_key": "free" }, "free_remasters_remaining": 0 })).unwrap());
        assert!(label(&mut state, "remaster_form").contains("Pro"), "none left");
        state.billing = Some(serde_json::from_value(json!({ "plan": { "plan_key": "pro" } })).unwrap());
        assert!(!label(&mut state, "remaster_form").contains('('), "a paid plan: just Remaster");
    }

    #[test]
    fn an_extension_continues_the_song_from_the_time_typed() {
        let mut state = state();
        let form = asked("extend_form", &json!({}), rain(), true, &mut state).unwrap();
        let fields = form["fields"].as_array().unwrap();
        assert_eq!(fields[0]["value"], "2:05", "it starts at the song's end");
        assert!(fields.iter().all(|f| !f["label"].as_str().unwrap().contains('_')));
        assert!(ask(&pressed(&form, json!({ "from": "9:00" })), &mut state).is_err(), "past the end");
        assert!(state.then.is_empty());
        let said = ask(&pressed(&form, json!({ "from": "1:30", "persona": 1, "suno_weirdness": true, "suno_influence": true })), &mut state).unwrap();
        assert!(said["said"].as_str().unwrap().contains("Rain"));
        let Some(Command::Generate { request, job: true, .. }) = state.then.pop() else { panic!("nothing was sent") };
        assert_eq!((request.continue_clip_id.as_deref(), request.continue_at, request.task.as_deref()), (Some("abc"), Some(90.0), Some("extend")));
        assert_eq!((request.persona_id.as_deref(), request.weirdness, request.model.as_str()), (Some("p1"), None, "chirp-crow"));
    }

    #[test]
    fn a_cover_needs_words_unless_it_is_instrumental() {
        let mut state = state();
        assert_eq!(asked("cover_form", &json!({}), rain(), true, &mut state).unwrap(), json!({}));
        assert!(matches!(state.then.pop(), Some(Command::CoverLyrics { .. })), "the words are fetched first");
        let form = cover_form(&rain(), "La la", &state).unwrap();
        assert_eq!(form["fields"][1]["value"], "La la");
        assert!(ask(&pressed(&form, json!({ "lyrics": " " })), &mut state).is_err());
        ask(&pressed(&form, json!({ "lyrics": "La la", "audio": "70", "suno_weirdness": true, "suno_influence": true })), &mut state).unwrap();
        let Some(Command::Generate { request, .. }) = state.then.pop() else { panic!("nothing was sent") };
        assert_eq!((request.cover_clip_id.as_deref(), request.audio_influence, request.is_remix), (Some("abc"), Some(70.0), true));
        let silent = cover_form(&rain(), "", &state).unwrap();
        assert!(silent["fields"].as_array().unwrap().iter().any(|f| f["id"] == "instrumental" && f["value"] == true), "no words: instrumental is ticked");
    }

    #[test]
    fn a_form_that_needs_the_plan_waits_for_it() {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        let request = json!({ "op": "extend_form", "clip": rain() });
        assert_eq!(ask(&request, &mut state).unwrap(), json!({}));
        assert_eq!(state.wanted_form, Some(request));
        assert!(matches!(state.then.pop(), Some(Command::Account { say: None })));
    }

    #[test]
    fn a_song_that_is_not_finished_cannot_be_made_from() {
        let unfinished = SunoClip::from_value(&json!({ "id": "abc", "status": "streaming" })).unwrap();
        for op in ["extend_form", "cover_form", "remaster_form", "stems", "crop_form", "make_video"] {
            assert!(asked(op, &json!({}), unfinished.clone(), true, &mut state()).is_err(), "{op}");
        }
    }

    #[test]
    fn only_a_changed_title_or_lyrics_goes_to_suno() {
        let mut state = state();
        let form = asked("edit_form", &json!({}), rain(), true, &mut state).unwrap();
        assert_eq!((&form["fields"][0]["value"], &form["fields"][1]["value"]), (&json!("Rain"), &json!("La la")));
        ask(&pressed(&form, json!({ "title": "Rain", "lyrics": "La la" })), &mut state).unwrap();
        assert!(state.then.is_empty(), "nothing changed");
        ask(&pressed(&form, json!({ "title": "Snow", "lyrics": "La la" })), &mut state).unwrap();
        let Some(Command::Change { change: Change::Details { title, lyrics }, .. }) = state.then.pop() else { panic!("nothing was sent") };
        assert_eq!((title.as_deref(), lyrics), (Some("Snow"), None));
        assert!(state.changing.contains_key("abc"));
    }

    #[test]
    fn crop_and_fade_and_speed_are_checked_before_they_are_sent() {
        let mut state = state();
        let crop = asked("crop_form", &json!({}), rain(), true, &mut state).unwrap();
        assert!(ask(&pressed(&crop, json!({ "from": "1:00", "to": "0:30" })), &mut state).is_err());
        ask(&pressed(&crop, json!({ "from": "0:30", "to": "1:00", "kind": 1 })), &mut state).unwrap();
        assert!(matches!(state.then.pop(), Some(Command::Edit { job: EditJob::Crop { start, end, remove: true, title }, .. }) if start == 30.0 && end == 60.0 && title.starts_with("Rain (")));
        let fade = asked("fade_form", &json!({}), rain(), true, &mut state).unwrap();
        assert!(ask(&pressed(&fade, json!({ "fade_in": "0", "fade_out": "0" })), &mut state).is_err());
        let speed = asked("speed_form", &json!({}), rain(), true, &mut state).unwrap();
        assert!(ask(&pressed(&speed, json!({ "percent": "100" })), &mut state).is_err());
        assert!(ask(&pressed(&speed, json!({ "percent": "10" })), &mut state).is_err(), "slower than Suno goes");
        assert!(ask(&pressed(&fade, json!({ "fade_out": "90" })), &mut state).is_err());
        assert!(state.then.is_empty());
        ask(&pressed(&speed, json!({ "percent": "150", "keep_pitch": true })), &mut state).unwrap();
        assert!(matches!(state.then.pop(), Some(Command::Edit { job: EditJob::Speed { multiplier, keep_pitch: true, title }, .. }) if multiplier == 1.5 && title == "Rain (1.5x)"));
    }

    #[test]
    fn a_remaster_is_sent_with_what_was_chosen() {
        let mut state = state();
        assert!(asked("remaster_form", &json!({}), rain(), true, &mut state).is_err(), "the free plan, with no free remasters left");
        state.billing = Some(serde_json::from_value(json!({ "plan": { "plan_key": "pro" }, "remaster_model_types": [{ "external_key": "chirp-up", "name": "v5 remaster", "is_default_model": true, "can_use": true }] })).unwrap());
        let form = asked("remaster_form", &json!({}), rain(), true, &mut state).unwrap();
        ask(&pressed(&form, json!({ "strength": 2, "tone": "80" })), &mut state).unwrap();
        let Some(Command::Remaster { request, workspace_id: None }) = state.then.pop() else { panic!("nothing was sent") };
        assert_eq!((request.model.as_str(), request.strength.as_str(), request.tone, request.freedom), ("chirp-up", "high", Some(80.0), Some(0.0)));
    }
}
