//! Making songs: the models the plan allows, the body POST /api/generate/v2-web/ takes, personas, and the
//! length checks Suno's web form makes, all as Tin Pan 1 does them.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::{Error, Result};
use crate::clip::SunoClip;
use crate::i18n::{plural, t, tf};

/// Limits in UTF-16 units, as the Suno web form counts them. 0 means no limit given.
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct MaxLengths {
    pub title: usize,
    pub prompt: usize,
    pub tags: usize,
    pub negative_tags: usize,
    #[serde(rename = "gpt_description_prompt")]
    pub description: usize,
}

impl MaxLengths {
    pub const FALLBACK: Self = Self { title: 100, prompt: 5000, tags: 1000, negative_tags: 1000, description: 3000 };
}

/// A model from GET /api/billing/info/.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct SunoModel {
    /// Sent as "mv", for example chirp-fenix.
    pub external_key: String,
    pub name: String,
    #[serde(rename = "is_default_model")]
    pub is_default: bool,
    #[serde(default = "yes")]
    pub can_use: bool,
    pub max_lengths: Option<MaxLengths>,
    pub capabilities: Option<Vec<String>>,
    pub features: Option<Vec<String>>,
    pub badges: Option<Vec<String>>,
    /// A custom model's own id (rename and archive use it); Suno's models have none. A number or text.
    #[serde(deserialize_with = "opt_id")]
    pub id: Option<String>,
    /// Which sources can be combined, for example [["cover"], ["persona", "cover"]].
    pub allowed_condition_combinations: Option<Vec<Vec<String>>>,
    /// 6 for v6 and later; Suno gives custom models on those Variety. Read loosely, so an odd shape never
    /// loses the model.
    #[serde(deserialize_with = "crate::clip::lenient::opt_number")]
    pub major_version: Option<f64>,
    /// The Suno model a custom model was trained from, for example chirp-hawk.
    #[serde(deserialize_with = "crate::clip::lenient::opt_text")]
    pub custom_model_base_model: Option<String>,
    /// Someone else's custom model shared with you (GET /api/custom-model/shared), not one from your plan.
    #[serde(skip)]
    pub shared: bool,
}

fn opt_id<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) if !s.is_empty() => Some(s),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

fn yes() -> bool {
    true
}

impl SunoModel {
    /// Suno's stem model, which every stem split goes to; it isn't one of the models listed to choose from.
    pub fn for_stems() -> Self {
        Self { external_key: STEM_MODEL.into(), can_use: true, ..Self::default() }
    }

    pub fn display_name(&self) -> String {
        let name = if self.name.trim().is_empty() { self.external_key.clone() } else { self.name.trim().to_string() };
        if self.shared { tf("{0}, shared with you", &[&name]) } else { name }
    }

    /// Whether it can make songs with a voice persona: "all" or "vox" among its capabilities. None when Suno lists none.
    pub fn takes_voice_personas(&self) -> Option<bool> {
        self.capabilities.as_ref().filter(|c| !c.is_empty()).map(|c| c.iter().any(|x| x == "all" || x == "vox"))
    }

    pub fn limits(&self) -> MaxLengths {
        self.max_lengths.unwrap_or(MaxLengths::FALLBACK)
    }

    /// Whether the model does a task ("cover", "extend") with exactly these sources, as Suno's web helpers check
    /// it. A model that lists nothing is given the benefit of the doubt, with Suno's older fixed table.
    pub fn supports(&self, task: &str, conditions: &[&str]) -> bool {
        let capability = capability_of(task);
        if let Some(c) = self.capabilities.as_ref().filter(|c| !c.is_empty())
            && !c.iter().any(|x| x == "all" || x == capability)
        {
            return false;
        }
        // Suno's list of combinations never names these sources, on any model; its site goes by the capability
        // alone for them, so their absence says nothing (a plan's live list, 2026-12-17).
        if conditions.iter().any(|c| UNLISTED_CONDITIONS.contains(c)) {
            return true;
        }
        if let Some(allowed) = self.allowed_condition_combinations.as_ref().filter(|a| !a.is_empty()) {
            return allowed.iter().any(|a| a.len() == conditions.len() && conditions.iter().all(|c| a.iter().any(|x| x == c)));
        }
        legacy_supports(&self.external_key, conditions)
    }

    /// One of your own custom models: a chirp-custom key, an id, and a custom or training badge.
    pub fn is_custom(&self) -> bool {
        self.external_key.starts_with("chirp-custom")
            && self.id.as_deref().is_some_and(|i| !i.is_empty())
            && self.badges.as_ref().is_some_and(|b| b.iter().any(|x| x == "custom" || x == "training"))
    }

    /// Whether the form may send weirdness and influence numbers; None when Suno lists no features.
    pub fn takes_sliders(&self) -> Option<bool> {
        if self.badges.as_ref().is_some_and(|b| b.iter().any(|x| x == "custom")) {
            return Some(true);
        }
        self.features.as_ref().filter(|f| !f.is_empty()).map(|f| f.iter().any(|x| x == "create_control_sliders"))
    }

    /// Variety (0 to 4) where the model has it, and what Suno's web form starts it at: 0 for v6.1 and
    /// v6-wild, 1 for v6 and v6-mini, a custom model as its base model, or 1 for any other v6 or later. None
    /// when the model has no Variety. (Suno's web code, read 2026-12-15.)
    pub fn variety_default(&self) -> Option<u8> {
        fn by_key(key: &str) -> Option<u8> {
            if key.contains("hawk-wild") || key.contains("junco") {
                Some(0)
            } else if key.contains("hawk") || key.contains("goose") {
                Some(1)
            } else {
                None
            }
        }
        by_key(&self.external_key)
            .or_else(|| self.custom_model_base_model.as_deref().and_then(by_key))
            .or_else(|| self.major_version.is_some_and(|v| v >= 6.0).then_some(1))
    }

    /// Whether the model takes Mumble (sung sounds instead of words): "mumble_mode" among its features when
    /// Suno lists features (seen 2026-12-15), otherwise the models Suno's web form offers it for (v4.5+ and later,
    /// and custom models). Suno clears it on accounts without the feature.
    pub fn takes_mumble(&self) -> bool {
        if let Some(features) = self.features.as_ref().filter(|f| !f.is_empty())
            && !self.is_custom()
        {
            return features.iter().any(|f| f == "mumble_mode");
        }
        const MODELS: [&str; 11] = ["bluejay", "crow", "custom", "dodo", "eagle", "fenix", "goose", "hawk", "ibis", "junco", "kiwi"];
        MODELS.iter().any(|m| self.external_key.contains(m))
    }

    /// The key a cover is sent with: Suno's web client covers with v3.5 and v4 through their "tau" models.
    pub fn cover_key(&self) -> String {
        match self.external_key.as_str() {
            "chirp-v3-0" | "chirp-v3-5" => "chirp-v3-5-tau".into(),
            "chirp-v4" => "chirp-v4-tau".into(),
            key => key.into(),
        }
    }
}

/// The sources Suno's allowed_condition_combinations leaves out altogether.
const UNLISTED_CONDITIONS: [&str; 3] = ["mashup", "sample", "stem_condition"];

/// The capability a model lists for a task, where Suno names the two differently (its web code's own map).
fn capability_of(task: &str) -> &str {
    match task {
        "mashup_condition" => "mashup",
        "sample_condition" => "sample",
        "stem_condition" => "generate_stem",
        other => other,
    }
}

/// Suno's older fixed table, for replies without allowed_condition_combinations.
fn legacy_supports(key: &str, conditions: &[&str]) -> bool {
    const V35: [&str; 14] = ["v3-5", "v4", "auk", "bluejay", "crow", "dodo", "eagle", "fenix", "goose", "hawk", "ibis", "junco", "kiwi", "chirp-custom"];
    let is = |models: &[&str]| models.iter().any(|m| key.contains(m));
    let has = |needed: &[&str]| needed.iter().all(|n| conditions.contains(n));
    if has(&["persona", "cover"]) && !is(&V35[2..]) {
        return false;
    }
    if (has(&["cover"]) || has(&["persona"])) && !is(&V35) {
        return false;
    }
    if (has(&["playlist"]) || has(&["underpaint"]) || has(&["overpaint"])) && !is(&V35[3..]) {
        return false;
    }
    true
}

/// The models a task can use, and the one to start on; empty when none can.
pub fn models_for(usable: &[SunoModel], task: &str, conditions: &[&str]) -> Vec<SunoModel> {
    usable.iter().filter(|m| m.supports(task, conditions)).cloned().collect()
}

/// The plan's remaster models (remaster_model_types), exactly as Suno's own Remaster window offers them, the
/// default first. can_use is false on these even for subscribers; being listed is what counts. Empty when the
/// plan lists none. (On 2026-12-15 Suno listed only v6, chirp-halibut, so older ones are no longer added.)
pub fn remaster_models(listed: &[SunoModel]) -> Vec<SunoModel> {
    let mut models: Vec<SunoModel> = listed.iter().filter(|m| !m.external_key.is_empty()).cloned().collect();
    models.sort_by_key(|m| !m.is_default);
    models
}

/// Remaster's body, as Suno's web Remaster builds it: defaults are left out, the numbers are 0 to 100 here.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RemasterRequest {
    pub clip_id: String,
    pub model: String,
    pub style: String,
    /// subtle, normal or high.
    pub strength: String,
    /// natural, boost or clarity.
    pub profile: String,
    pub freedom: Option<f64>,
    pub tone: Option<f64>,
    pub clarity: Option<f64>,
    pub fine_strength: Option<f64>,
    pub stereo_width: Option<f64>,
}

impl RemasterRequest {
    pub fn body(&self) -> Value {
        let mut body = json!({ "clip_id": self.clip_id });
        if !self.model.is_empty() {
            body["model_name"] = json!(self.model);
        }
        if !self.style.trim().is_empty() {
            body["tags"] = json!(self.style.trim());
        }
        if !self.strength.is_empty() {
            body["variation_category"] = json!(self.strength);
        }
        if !self.profile.is_empty() {
            body["style_profile"] = json!(self.profile);
        }
        for (name, value, fallback) in [("freedom", self.freedom, 0.0), ("tone", self.tone, 0.5), ("clarity", self.clarity, 0.5), ("strength", self.fine_strength, 0.5), ("stereo_width", self.stereo_width, 0.5)] {
            if let Some(v) = value {
                let v = (v / 100.0).clamp(0.0, 1.0);
                if (v - fallback).abs() > 1e-9 {
                    body[name] = json!(v);
                }
            }
        }
        body
    }
}

/// The models a billing reply lists, skipping any Suno sends in a shape not understood.
pub fn read_models(value: &Value) -> Vec<SunoModel> {
    value.as_array().into_iter().flatten().filter_map(|m| serde_json::from_value::<SunoModel>(m.clone()).ok()).collect()
}

/// GET /api/custom-model/shared: the models shared with you, and what Suno's current generation of models
/// can do (`generation_config`: its capabilities and which sources may be combined).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SharedModels {
    pub models: Vec<SunoModel>,
    pub capabilities: Vec<String>,
    pub combinations: Vec<Vec<String>>,
}

pub fn read_shared_models(root: &Value) -> SharedModels {
    let config = root.get("generation_config");
    let strings = |v: &Value| v.as_array().map(|l| l.iter().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>()).unwrap_or_default();
    SharedModels {
        models: root.get("items").map(read_models).unwrap_or_default(),
        capabilities: config.and_then(|c| c.get("capabilities")).map(strings).unwrap_or_default(),
        combinations: config.and_then(|c| c.get("allowed_condition_combinations")).and_then(Value::as_array).map(|l| l.iter().map(strings).filter(|c| !c.is_empty()).collect()).unwrap_or_default(),
    }
}

/// Adds the shared models to the plan's: one the plan already lists only fills in what the plan left out;
/// a custom model (one with its own id) it doesn't is added, marked as shared; Suno's own models the plan
/// leaves out stay out, since the plan may not use them. A shared model that says nothing of what it can do takes the
/// current generation's capabilities and combinations.
pub fn add_shared_models(models: &mut Vec<SunoModel>, shared: SharedModels) {
    for mut model in shared.models.into_iter().filter(|m| !m.external_key.is_empty()) {
        match models.iter_mut().find(|m| m.external_key == model.external_key) {
            Some(known) => {
                known.capabilities = known.capabilities.take().or(model.capabilities);
                known.allowed_condition_combinations = known.allowed_condition_combinations.take().or(model.allowed_condition_combinations);
                known.max_lengths = known.max_lengths.or(model.max_lengths);
            }
            None if model.id.is_some() => {
                if model.capabilities.as_ref().is_none_or(Vec::is_empty) && !shared.capabilities.is_empty() {
                    model.capabilities = Some(shared.capabilities.clone());
                }
                if model.allowed_condition_combinations.as_ref().is_none_or(Vec::is_empty) && !shared.combinations.is_empty() {
                    model.allowed_condition_combinations = Some(shared.combinations.clone());
                }
                model.shared = true;
                models.push(model);
            }
            None => {}
        }
    }
}

/// The models this plan may use, and the one to start on: the last one used, else Suno's default.
pub fn usable(models: &[SunoModel]) -> Vec<SunoModel> {
    models.iter().filter(|m| m.can_use && !m.external_key.is_empty()).cloned().collect()
}

pub fn starting_model(usable: &[SunoModel], last: &str) -> usize {
    usable.iter().position(|m| m.external_key == last).or_else(|| usable.iter().position(|m| m.is_default)).unwrap_or(0)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Persona {
    pub id: String,
    pub name: String,
}

/// What a persona needs from get-persona: its source song and whether it's a voice persona.
#[derive(Debug, Clone, PartialEq)]
pub struct PersonaInfo {
    pub root_clip_id: Option<String>,
    pub is_voice: bool,
    pub is_trashed: bool,
    pub is_hidden: bool,
    pub root_duration: Option<f64>,
}

const EMPTY_CLIP_ID: &str = "00000000-0000-0000-0000-000000000000";

impl PersonaInfo {
    /// An empty or all-zero root is no source song; "vox" in any case, or is_vox_persona, is a voice persona; the
    /// root's length comes from the persona's own clip when it is the root.
    pub fn read(root: &Value) -> Self {
        let text = |name: &str| root.get(name).and_then(Value::as_str).map(str::trim).unwrap_or("").to_string();
        let flag = |name: &str| root.get(name).and_then(Value::as_bool) == Some(true);
        let clip_root = Some(text("root_clip_id")).filter(|r| !r.is_empty() && r != EMPTY_CLIP_ID);
        let duration = clip_root.as_ref().and_then(|r| {
            let clip = root.get("clip")?;
            (clip.get("id")?.as_str()? == r).then(|| clip.get("metadata")?.get("duration")?.as_f64()).flatten().filter(|d| d.is_finite() && *d >= 0.0)
        });
        Self {
            root_clip_id: clip_root,
            is_voice: text("persona_type").eq_ignore_ascii_case("vox") || flag("is_vox_persona"),
            is_trashed: flag("is_trashed"),
            is_hidden: flag("is_hidden"),
            root_duration: duration,
        }
    }
}

/// How the song is described: by a description Suno writes from (its Create form calls that Simple), or by
/// your own lyrics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Simple,
    Custom,
}

/// Suno's stem model, which every gen_stem request goes to whatever model the form shows.
pub const STEM_MODEL: &str = "chirp-v3-5-b";
/// The FX stem type, which Suno's Studio sends for whole-song splits.
pub const STEM_TYPE_FX: i64 = 91;

/// A section of a song to make again, as Suno's Replace section sends it: the section, and the music around it
/// Suno listens to (context), in seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Infill {
    pub clip_id: String,
    pub start: f64,
    pub end: f64,
    pub context_start: f64,
    pub context_end: f64,
}

impl Infill {
    /// The section from `start` to `end`, with up to 15 seconds around it as context, as Suno's form starts it.
    pub fn new(clip_id: &str, start: f64, end: f64, song_length: f64) -> Self {
        Self { clip_id: clip_id.into(), start, end, context_start: (start - 15.0).max(0.0), context_end: (end + 15.0).min(song_length.max(end)) }
    }
}

/// A stem to build a song around, as Suno sends it: the stem, what to add ("add bass, piano"), and its part.
#[derive(Debug, Clone, PartialEq)]
pub struct StemCondition {
    pub clip_id: String,
    pub add: String,
    pub start: Option<f64>,
    pub end: Option<f64>,
}

impl StemCondition {
    /// `what` as typed: "bass, piano" goes as "add bass, piano", and what already starts with "add" as it is.
    pub fn new(clip_id: &str, what: &str, start: Option<f64>, end: Option<f64>) -> Self {
        let add = if what.to_lowercase().starts_with("add ") { what.to_string() } else { format!("add {what}") };
        Self { clip_id: clip_id.into(), add, start, end }
    }
}

/// A part of another song to build on.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub clip_id: String,
    pub start: Option<f64>,
    pub end: Option<f64>,
}

/// Suno's times go in steps of 0.04 seconds, a section's start rounded down and its end up.
fn step_down(seconds: f64) -> f64 {
    ((seconds / 0.04).floor() * 0.04 * 1000.0).round() / 1000.0
}

fn step_up(seconds: f64) -> f64 {
    ((seconds / 0.04).ceil() * 0.04 * 1000.0).round() / 1000.0
}

/// A length Suno's form would send: 10 to 360 seconds, in steps of 5.
pub fn song_length(seconds: u32) -> u32 {
    ((seconds.clamp(10, 360) + 2) / 5 * 5).clamp(10, 360)
}

/// Song length's list: Let Suno choose, then 0:10 to 6:00 in steps of 5 seconds, as Suno's form offers it.
pub fn length_choices() -> Vec<String> {
    let mut items = vec![t("Let Suno choose")];
    items.extend((10..=360).step_by(5).map(|s| format!("{}:{:02}", s / 60, s % 60)));
    items
}

/// The length chosen, in seconds; None for Let Suno choose.
pub fn chosen_length(selection: usize) -> Option<u32> {
    selection.checked_sub(1).map(|i| (10 + 5 * i as u32).min(360))
}

/// Where a length (as a song's details say it) is in Song length's list; 0, Let Suno choose, for none.
pub fn length_position(seconds: Option<f64>) -> usize {
    seconds.filter(|d| *d >= 10.0).map_or(0, |d| (song_length(d.round() as u32) as usize - 10) / 5 + 1)
}

/// Variety's list: Let Suno choose (the model's own starting point), then 0 to 4.
pub fn variety_choices() -> Vec<String> {
    vec![t("Let Suno choose"), t("0, closest to what you asked"), "1".into(), "2".into(), "3".into(), t("4, the most varied")]
}

/// The Variety to send: the chosen number, or the model's starting point for Let Suno choose. None for a model
/// without Variety, which Suno's own form leaves out too.
pub fn chosen_variety(model: &SunoModel, selection: usize) -> Option<u8> {
    let default = model.variety_default()?;
    Some(selection.checked_sub(1).map_or(default, |n| n.min(4) as u8))
}

/// Split from Mix's parts: Suno's group key, the stem name it sends with it, and the English label.
pub const STEM_GROUPS: [(&str, &str, &str); 12] = [
    ("Vocals", "Lead Vocal", "Vocals"),
    ("Backing_Vocals", "Backing Vocals", "Backing vocals"),
    ("Drums", "Drum Kit", "Drums"),
    ("Bass", "Bass", "Bass"),
    ("Guitar", "Guitar", "Guitar"),
    ("Keyboard", "Keyboards", "Keyboards"),
    ("Percussion", "Percussion", "Percussion"),
    ("Strings", "String Section", "Strings"),
    ("Synth", "Synth", "Synth"),
    ("FX", "Sound Effects", "Sound effects"),
    ("Brass", "Brass Section", "Brass"),
    ("Woodwinds", "Woodwinds", "Woodwinds"),
];

/// Advanced Split's instruments, as Suno's Stems window lists them (read 2026-12-15). Suno's own names, which it
/// takes as they are.
pub const STEM_INSTRUMENTS: [&str; 240] = [
    "12-String Guitar", "808", "Accordion", "Acoustic Bass", "Acoustic Drum Kit", "Acoustic Guitar", "Agogo", "Ajaeng", "Alto Flute",
    "Alto Saxophone", "Arpeggiated Synth", "Arpeggiator", "Backing Vocals", "Baglama", "Bagpipes", "Bajo Quinto", "Banjo", "Bansuri",
    "Baritone Guitar", "Baritone Saxophone", "Bass", "Bass Drum", "Bass Guitar", "Bassoon", "Bells", "Berimbau", "Body Percussion", "Bongos",
    "Bouzouki", "Bowed Bass", "Braams", "Brass Section", "Cabasa", "Castanets", "Celesta", "Cello", "Charango", "Chimes", "Choir", "Cimbalom",
    "Clap", "Clarinet", "Classical Guitar", "Clavinet", "Clean Guitar", "Clock", "Congas", "Cornet", "Cowbell", "Cumbus", "Cymbals", "Daegeum",
    "Didgeridoo", "Digital Piano", "Distorted Electric Guitar", "Djembe", "Dobro", "Dolceola", "Double Bass", "Drone", "Drum Fills", "Drum Kit",
    "Duduk", "Dulcimer", "Dulcitone", "E-Bow", "Electric Bass", "Electric Guitar", "Electric Piano", "Electronic Drum Kit",
    "Electronic Percussion", "English Horn", "Ethnic Percussion", "Fiddle", "Finger Cymbal", "Finger Snap", "Flugelhorn", "Flute", "Frame Drum",
    "French Horn", "Fretless Bass", "Fue", "Fula Flute", "Gayageum", "Glockenspiel", "Gong", "Grand Piano", "Guitar", "Guitar Synth",
    "Guitarron", "Haegeum", "Hammered Dulcimer", "Hand Clap", "Harmonica", "Harmonium", "Harp", "Harpsichord", "Hi-Hat", "Horns", "Impacts",
    "Janggu", "Jew's Harp", "Kazoo", "Keyboards", "Kick", "Koto", "Lap Steel Guitar", "Latin Percussion", "Lead Acoustic Guitar",
    "Lead Electric Guitar", "Lead Guitar", "Lead Vocal", "Legato Strings", "Lokole", "Low Brass", "Low Strings", "Lute", "Mallets", "Mandolin",
    "Maracas", "Marimba", "Melodica", "Metal Bars", "Metals", "Moog", "Music Box", "Muted Trumpet", "Ney", "Nyatiti", "Nylon Guitar", "Oboe",
    "Ocarina", "Ohayashi", "Orchestra", "Orchestra Hit", "Orchestral Percussion", "Organ", "Orutu", "Ostinato", "Oud", "Pan Flute",
    "Pedal Steel Guitar", "Percussion", "Piano", "Piccolo", "Piri", "Pitched Percussion", "Pizzicato Strings", "Pluck", "Plucked Strings",
    "Prepared Piano", "Pump Organ", "Qanun", "Rain Stick", "Recorder", "Reverb", "Reverse", "Reverse Guitar", "Rhodes", "Rhythm Acoustic Guitar",
    "Rhythm Acoustic Guitar (Arpeggio)", "Rhythm Electric Guitar", "Rhythm Electric Guitar (Arpeggio)", "Rhythm Guitar", "Risers", "Ronroco",
    "Salterio", "Santur", "Sarod", "Saw", "Saxophone", "Shaker", "Shakuhachi", "Shamisen", "Sitar", "Snare", "Solo Cello", "Solo Guitar",
    "Solo Violin", "Soprano Saxophone", "Soprano Voice", "Sound Design", "Sound Effects", "Sousaphone", "Stabs", "Staccato Strings",
    "Steel Drums", "Sticks", "Sting", "String Section", "Sub Bass", "Sub Hits", "Synth", "Synth Ambient", "Synth Arp", "Synth Bass",
    "Synth Brass", "Synth Drone", "Synth Flute", "Synth Keys", "Synth Lead", "Synth Pad", "Synth Pluck", "Synth Pulses", "Synth Sequence",
    "Synth Stabs", "Synth Strings", "Synth Voice", "Tabla", "Taiko", "Talking Drum", "Tambourine", "Tenor Saxophone", "Theremin", "Timbales",
    "Timpani", "Toy Piano", "Transitions", "Triangle", "Trombone", "Trumpet", "Tuba", "Tubular Bells", "Ukulele", "Upright Bass", "Vibraphone",
    "Viola", "Violin", "Vocal Ad-Libs", "Vocal Chop", "Vocal Effects", "Wah Guitar", "Whistle", "Wind Chimes", "Woodwinds", "Wurlitzer",
    "Xylophone", "Yangqin", "Zither", "Zurna",
];

/// A stem split's fields: stem_type_id, stem_type_group_name, stem_task (two, twelve, extract, remove, add, dry
/// or wet in Suno's code) and, for one instrument, stem_name.
#[derive(Debug, Clone, PartialEq)]
pub struct StemSplit {
    pub type_id: i64,
    pub group: String,
    pub task: String,
    pub name: Option<String>,
}

/// What the Create window sends. `token` and `token_provider` come from the captcha when Suno asks for one.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GenerateRequest {
    pub model: String,
    pub simple: bool,
    /// Your lyrics. Empty in Simple mode: Suno sings whatever is here.
    pub prompt: String,
    /// Simple mode's description, which Suno writes the lyrics from. Sent as gpt_description_prompt.
    pub description: Option<String>,
    pub title: String,
    pub tags: String,
    pub negative_tags: String,
    pub instrumental: bool,
    pub max_mode: bool,
    /// 0 to 100; None lets Suno choose.
    pub weirdness: Option<f64>,
    pub style_influence: Option<f64>,
    /// How closely a cover follows the original, 0 to 100.
    pub audio_influence: Option<f64>,
    /// Variety, 0 to 4, sent as control_sliders.aug_creativity; only for models that have it.
    pub variety: Option<u8>,
    /// Mumble: sung sounds instead of words, with your own lyrics only. Nothing is sung from the lyrics.
    pub mumble: bool,
    /// The song's length in seconds, with your own lyrics on v6 and later; None lets Suno choose. Sent as
    /// "duration", 10 to 360 in steps of 5, as Suno's form sends it.
    pub length: Option<u32>,
    pub persona_id: Option<String>,
    pub task: Option<String>,
    /// Covers: the song covered. Extensions: the song continued and the second it's continued from.
    pub cover_clip_id: Option<String>,
    pub continue_clip_id: Option<String>,
    pub continue_at: Option<f64>,
    /// Made from another song (cover, extend), as Suno's web client sends it.
    pub is_remix: bool,
    /// Use as inspiration: task playlist_condition with playlist_id "inspiration" and the songs it takes after.
    pub playlist_id: Option<String>,
    pub playlist_clip_ids: Option<Vec<String>>,
    pub artist_clip_id: Option<String>,
    pub artist_start: Option<f64>,
    pub artist_end: Option<f64>,
    pub token: Option<String>,
    pub token_provider: Option<i32>,
    /// Make speech: the words are spoken, with or without music under them, as Suno's Speech page sends it.
    pub is_speech: bool,
    pub backing_music: Option<bool>,
    /// "m" or "f".
    pub vocal_gender: Option<String>,
    /// Make sounds (task "sound"): user_tempo, user_key and user_loop.
    pub sound_configs: Option<Value>,
    /// Splitting into stems through generate (task gen_stem), as Suno's Studio does it.
    pub stem: Option<StemSplit>,
    /// Add instrumental: music made under this song's singing (task underpainting).
    pub underpainting_clip_id: Option<String>,
    /// Add vocals: singing made over this song's music (task overpainting).
    pub overpainting_clip_id: Option<String>,
    /// A MIDI file Suno follows as the melody, from upload_midi. Goes with a description, as Suno's Create form
    /// sends it: task agentic_thinking and lyrics_model "default".
    pub midi_upload_id: Option<String>,
    /// Replace a section (task infill).
    pub infill: Option<Infill>,
    /// Mashup: two songs made into one (task mashup_condition).
    pub mashup_clip_ids: Option<Vec<String>>,
    /// Sample: a new song built on a part of another (task sample_condition).
    pub sample: Option<Sample>,
    /// A song built around a stem (task stem_condition): the stem, what to add, and its part.
    pub stem_condition: Option<StemCondition>,
    /// My taste: Suno shapes the song by what you make and like (use_personalization).
    pub use_personalization: bool,
    /// With My taste, the lyrics too (do_personalize_lyrics).
    pub personalize_lyrics: bool,
    /// Suno's newer description mode (task agentic_thinking), which its Create page uses for every description.
    pub newer_description: bool,
    /// The workspace the songs go in; None for My Workspace. Not part of the body: once the songs have started
    /// they're added to it, as Suno's own web client does.
    pub workspace_id: Option<String>,
}

impl GenerateRequest {
    pub fn new(model: &str, mode: Mode) -> Self {
        Self { model: model.to_string(), simple: mode == Mode::Simple, ..Self::default() }
    }

    /// Whether weirdness or influence numbers are set, for models that don't take them.
    fn has_sliders(&self) -> bool {
        self.weirdness.is_some() || self.style_influence.is_some() || self.audio_influence.is_some()
    }

    /// Mumble only goes with your own lyrics.
    fn mumbling(&self) -> bool {
        self.mumble && !self.simple
    }

    /// The body, with every field present, even as null: the server wants them all.
    pub fn body(&self) -> Value {
        let mut metadata = json!({
            "web_client_pathname": "/create",
            "is_max_mode": self.max_mode,
            "is_mumble": self.mumbling(),
            "create_mode": if self.simple { "simple" } else if self.cover_clip_id.is_some() { "cover" } else { "custom" },
            "user_tier": "",
            "create_session_token": uuid::Uuid::new_v4().to_string(),
            "disable_volume_normalization": false,
        });
        let mut sliders = serde_json::Map::new();
        for (name, value) in [("weirdness_constraint", self.weirdness), ("style_weight", self.style_influence), ("audio_weight", self.audio_influence)] {
            if let Some(v) = value {
                sliders.insert(name.into(), json!(v / 100.0));
            }
        }
        // Suno turns down a fraction here, so it's always a whole number from 0 to 4.
        if let Some(variety) = self.variety {
            sliders.insert("aug_creativity".into(), json!(variety.min(4)));
        }
        if !sliders.is_empty() {
            metadata["control_sliders"] = Value::Object(sliders);
        }
        if self.is_remix {
            metadata["is_remix"] = json!(true);
        }
        if let Some(gender) = &self.vocal_gender {
            metadata["vocal_gender"] = json!(gender);
        }
        if self.is_speech {
            metadata["is_speech"] = json!(true);
            metadata["backing_music"] = json!(self.backing_music);
        }
        if let Some(sound) = &self.sound_configs {
            metadata["sound_configs"] = sound.clone();
        }
        let mut body = json!({
            "token": self.token,
            "generation_type": "TEXT",
            "title": self.title,
            "tags": self.tags,
            "negative_tags": self.negative_tags,
            "mv": self.model,
            "prompt": if self.mumbling() { "" } else { self.prompt.as_str() },
            "make_instrumental": self.instrumental && !self.mumbling(),
            "user_uploaded_images_b64": null,
            "metadata": metadata,
            "override_fields": [],
            "cover_clip_id": self.cover_clip_id,
            "cover_start_s": null,
            "cover_end_s": null,
            "persona_id": self.persona_id,
            "artist_clip_id": self.artist_clip_id,
            "artist_start_s": self.artist_start,
            "artist_end_s": self.artist_end,
            "continue_clip_id": self.continue_clip_id,
            "continued_aligned_prompt": null,
            "continue_at": self.continue_at,
            "transaction_uuid": uuid::Uuid::new_v4().to_string(),
        });
        if let Some(description) = &self.description {
            body["gpt_description_prompt"] = json!(description);
        }
        if let Some(task) = &self.task {
            body["task"] = json!(task);
        }
        if let Some(provider) = self.token_provider {
            body["token_provider"] = json!(provider);
        }
        if let Some(playlist) = &self.playlist_id {
            body["playlist_id"] = json!(playlist);
        }
        if let Some(ids) = &self.playlist_clip_ids {
            body["playlist_clip_ids"] = json!(ids);
        }
        if let Some(seconds) = self.length.filter(|_| !self.simple) {
            body["duration"] = json!(song_length(seconds));
        }
        if let Some(stem) = &self.stem {
            body["stem_type_id"] = json!(stem.type_id);
            body["stem_type_group_name"] = json!(stem.group);
            body["stem_task"] = json!(stem.task);
            if let Some(name) = &stem.name {
                body["stem_name"] = json!(name);
            }
        }
        if let Some(id) = &self.underpainting_clip_id {
            body["underpainting_clip_id"] = json!(id);
        }
        if let Some(id) = &self.overpainting_clip_id {
            body["overpainting_clip_id"] = json!(id);
        }
        if let Some(id) = &self.midi_upload_id {
            body["user_uploaded_midi_id"] = json!(id);
        }
        if self.simple {
            self.description_fields(&mut body);
        }
        if self.use_personalization {
            body["use_personalization"] = json!(true);
            body["do_personalize_lyrics"] = json!(self.personalize_lyrics);
        }
        if let Some(stem) = &self.stem_condition {
            body["stem_condition_clip_id"] = json!(stem.clip_id);
            body["stem_control_tags"] = json!(stem.add);
            body["stem_condition_start_s"] = json!(stem.start);
            body["stem_condition_end_s"] = json!(stem.end);
            body["batch_size"] = json!(2);
        }
        if let Some(ids) = &self.mashup_clip_ids {
            body["mashup_clip_ids"] = json!(ids);
        }
        if let Some(sample) = &self.sample {
            body["sample_clip_ids"] = json!([sample.clip_id]);
            body["sample_clip_starts"] = json!([sample.start]);
            body["sample_clip_ends"] = json!([sample.end]);
            body["sample_is_stem"] = json!([false]);
            body["sample_is_permuted"] = json!([true]);
        }
        if let Some(infill) = &self.infill {
            self.infill_fields(&mut body, infill);
        }
        body
    }

    /// How a description goes with a style, as Suno's Create page sends it. The newer mode takes the style as
    /// attached_styles and has no place for excluded styles, so those use the older one, as on Suno's page; the
    /// older one only keeps your style when it goes as your own (create_mode custom, tags overridden). A style
    /// left in plain tags is ignored either way (tried against Suno 2026-12-17).
    fn description_fields(&self, body: &mut Value) {
        let (styled, excluding) = (!self.tags.trim().is_empty(), !self.negative_tags.trim().is_empty());
        // A MIDI melody only goes with the newer mode.
        let newer = self.task.is_none() && (self.midi_upload_id.is_some() || (self.newer_description && !excluding));
        if newer {
            body["task"] = json!("agentic_thinking");
            body["metadata"]["lyrics_model"] = json!("default");
            if styled {
                body["attached_styles"] = json!(self.tags);
                body["tags"] = json!("");
            }
        } else if styled || excluding {
            body["metadata"]["create_mode"] = json!("custom");
            body["metadata"]["lyrics_model"] = json!("default");
            if styled {
                body["override_fields"] = json!(["tags"]);
            }
        }
    }

    /// Replace section's fields, as Suno's form sends them when it has the new words only for the section: the
    /// words as both the prompt and the section's lyrics, the section rounded to Suno's steps, and the context
    /// Suno listens to either side. No make_instrumental or duration, which Suno leaves out here too.
    fn infill_fields(&self, body: &mut Value, infill: &Infill) {
        let (start, end) = (step_down(infill.start), step_up(infill.end));
        let context_start = step_down(infill.context_start).min(start);
        let context_end = step_up(infill.context_end).max(end);
        let words = self.prompt.clone();
        body["continue_clip_id"] = json!(infill.clip_id);
        body["continued_aligned_prompt"] = json!(words);
        body["prompt"] = json!(words);
        body["metadata"]["infill_lyrics"] = json!(words);
        body["metadata"]["lyrics_updated"] = json!(!words.trim().is_empty());
        body["infill_start_s"] = json!(start);
        body["infill_end_s"] = json!(end);
        body["infill_dur_s"] = json!(step_up(end - start));
        body["infill_context_start_s"] = json!(context_start);
        body["infill_context_end_s"] = json!(context_end);
        body["include_history_s"] = json!(step_down(start - context_start));
        body["include_future_s"] = json!(step_down(context_end - end));
        if let Some(object) = body.as_object_mut() {
            object.remove("make_instrumental");
            object.remove("duration");
        }
    }

    /// Splits a song into its stems as Suno's Studio does: a generate with task gen_stem on Suno's stem model,
    /// the song as continue_clip_id, and the FX stem type with group and task "Two"/"two" (vocals and
    /// instrumental) or "Twelve"/"twelve" (up to 12 stems). Suno's web code, read 2026-12-15.
    pub fn stem_split(clip_id: &str, title: &str, twelve: bool) -> Self {
        let mut request = Self::new(STEM_MODEL, Mode::Custom);
        request.title = title.to_string();
        request.instrumental = true;
        request.is_remix = true;
        request.task = Some("gen_stem".into());
        request.continue_clip_id = Some(clip_id.to_string());
        let (group, task) = if twelve { ("Twelve", "twelve") } else { ("Two", "two") };
        request.stem = Some(StemSplit { type_id: STEM_TYPE_FX, group: group.into(), task: task.into(), name: None });
        request
    }

    /// Pulls one part out of a song, as Suno's Stems window does: task "extract", and Suno sends back the part
    /// and everything but it. A group (Drums) is Split from Mix and goes with the group's own stem name (Drum
    /// Kit); one instrument (Saxophone) is Advanced Split and goes as itself.
    pub fn stem_extract(clip_id: &str, title: &str, part: &str) -> Self {
        let mut request = Self::stem_split(clip_id, title, false);
        let name = STEM_GROUPS.iter().find(|g| g.0 == part).map_or(part, |g| g.1);
        request.stem = Some(StemSplit { type_id: STEM_TYPE_FX, group: part.into(), task: "extract".into(), name: Some(name.into()) });
        request
    }

    /// Makes the part of `song` from `start` to `end` again; the form adds its words (none for music only), style
    /// and workspace. v4.5 replaces sections with a model of its own, as in Suno's form.
    pub fn replace_section(song: &SunoClip, model: &SunoModel, start: f64, end: f64) -> Self {
        let key = if model.external_key == "chirp-auk" { "chirp-auk-infill" } else { model.external_key.as_str() };
        let mut request = Self::new(key, Mode::Custom);
        request.title = match song.own_title() {
            "" => t("Section"),
            title => tf("{0} (Section)", &[&title]),
        };
        request.task = Some("infill".into());
        request.is_remix = true;
        request.infill = Some(Infill::new(&song.id, start, end, song.duration().unwrap_or(0.0)));
        request
    }

    /// What to say when numbers were given for sliders the model doesn't take.
    pub fn sliders_problem(&self, model: &SunoModel) -> Option<String> {
        (self.has_sliders() && model.takes_sliders() == Some(false))
            .then(|| tf("{0} doesn't take weirdness or influence numbers. Tick Let Suno choose for each, or choose another model.", &[&model.display_name()]))
    }

    /// The takes a Create form sends: this song as many times as its Takes choice says, with the weirdness
    /// (`vary` 1) or the style influence (2) moving from 15 to 85 across them. Or what to say when the model takes
    /// neither.
    pub fn takes(self, choice: usize, vary: usize, model: &SunoModel) -> std::result::Result<Vec<Self>, String> {
        if let Some(problem) = self.sliders_problem(model) {
            return Err(problem);
        }
        let count = [1, 2, 3, 5].get(choice).copied().unwrap_or(1);
        if count == 1 {
            return Ok(vec![self]);
        }
        if matches!(vary, 1 | 2) && model.takes_sliders() == Some(false) {
            return Err(tf("{0} doesn't take weirdness or influence numbers. Set Vary across takes to None, or choose another model.", &[&model.display_name()]));
        }
        Ok((0..count)
            .map(|take| {
                let mut one = self.clone();
                let along = Some((15.0 + f64::from(take) / f64::from(count - 1) * 70.0).round());
                match vary {
                    1 => one.weirdness = along,
                    2 => one.style_influence = along,
                    _ => {}
                }
                one
            })
            .collect())
    }

    /// The same limits the Suno web form applies, counted the same way (UTF-16 units).
    pub fn check_lengths(&self, limits: MaxLengths) -> Option<String> {
        let (prompt_name, prompt_text, prompt_limit) = if self.simple {
            (t("Description"), self.description.as_deref().unwrap_or(""), limits.description)
        } else {
            (t("Lyrics"), self.prompt.as_str(), limits.prompt)
        };
        let checks = [
            (t("Title"), self.title.as_str(), limits.title),
            (t("Style"), self.tags.as_str(), limits.tags),
            (t("Exclude styles"), self.negative_tags.as_str(), limits.negative_tags),
            (prompt_name, prompt_text, prompt_limit),
        ];
        checks.into_iter().find_map(|(name, value, limit)| {
            let length = value.encode_utf16().count();
            (limit > 0 && length > limit).then(|| tf("{0} is {1} characters. The limit is {2}.", &[&name, &length, &limit]))
        })
    }

    /// A persona only takes effect with its task and its source song, as Suno's Create page sends them: task
    /// "artist_consistency" ("vox" for a voice persona) with artist_clip_id and the song's range, 0 to its length.
    pub fn apply_persona(&mut self, persona: &PersonaInfo, model_takes_voice: Option<bool>) -> Result<()> {
        if persona.is_trashed || persona.is_hidden {
            return Err(Error::api(t("That persona is in the trash or hidden, so Suno can't use it. Choose another persona.")));
        }
        let mut voice = persona.is_voice;
        if voice && model_takes_voice == Some(false) {
            // An older model can't do voice personas; one with a source song still works as an ordinary persona.
            if persona.root_clip_id.is_none() {
                return Err(Error::api(t("The model you chose can't use voice personas. Choose a newer model.")));
            }
            voice = false;
        }
        if !voice && persona.root_clip_id.is_none() {
            return Err(Error::api(t("That persona has no source song, so Suno can't use it. Choose another persona.")));
        }
        self.artist_clip_id = persona.root_clip_id.clone();
        self.artist_start = Some(0.0);
        self.artist_end = persona.root_clip_id.as_ref().and(persona.root_duration);
        self.task = Some(
            match self.task.as_deref() {
                Some("cover") => if voice { "vox_cover" } else { "artist_cover" },
                Some("extend") => if voice { "vox_extend" } else { "artist_extend" },
                None | Some("") => if voice { "vox" } else { "artist_consistency" },
                Some(other) => other,
            }
            .to_string(),
        );
        Ok(())
    }
}

/// The musical keys Suno's Sounds page offers, as it sends them.
pub const SOUND_KEYS: [&str; 24] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B", "Cm", "C#m", "Dm", "D#m", "Em", "Fm", "F#m", "Gm", "G#m", "Am", "A#m", "Bm",
];

/// The model Suno's Speech page uses.
pub const SPEECH_MODEL: &str = "chirp-goose";

/// The models that can make sounds: those whose capabilities say "sound" or "all". Suno's Sounds page picks
/// the plan's default among them.
pub fn sound_models(usable: &[SunoModel]) -> Vec<SunoModel> {
    usable.iter().filter(|m| m.capabilities.as_ref().is_some_and(|c| c.iter().any(|x| x == "sound" || x == "all"))).cloned().collect()
}

/// A sound's request, as Suno's Sounds page builds it: the description is the style, the title is the
/// description with each word capitalised, and there are no lyrics. `tempo` is in beats a minute; `key` is
/// one of SOUND_KEYS.
pub fn sound_request(model: &str, description: &str, looped: bool, tempo: Option<u32>, key: Option<&str>) -> GenerateRequest {
    let description = description.trim();
    let title: String = description
        .to_lowercase()
        .split(' ')
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ");
    let mut configs = json!({ "user_loop": looped });
    if let Some(tempo) = tempo.filter(|t| (1..=300).contains(t)) {
        configs["user_tempo"] = json!(tempo);
    }
    if let Some(key) = key.filter(|k| SOUND_KEYS.contains(k)) {
        configs["user_key"] = json!(key);
    }
    GenerateRequest {
        task: Some("sound".into()),
        tags: description.to_string(),
        title: title.chars().take(80).collect(),
        sound_configs: Some(configs),
        ..GenerateRequest::new(model, Mode::Custom)
    }
}

/// Speech, as Suno's Speech page sends a script: the words as lyrics, the tone as the style.
pub fn speech_request(script: &str, tone: &str, music: bool, gender: Option<&str>) -> GenerateRequest {
    GenerateRequest {
        prompt: script.trim().to_string(),
        tags: tone.trim().to_string(),
        is_speech: true,
        backing_music: Some(music),
        vocal_gender: gender.map(str::to_string),
        ..GenerateRequest::new(SPEECH_MODEL, Mode::Custom)
    }
}

/// The voice choice as Suno's Create page sends it with your own lyrics: metadata.vocal_gender, "m" or "f".
pub fn vocal_gender(choice: usize) -> Option<String> {
    match choice {
        1 => Some("m".into()),
        2 => Some("f".into()),
        _ => None,
    }
}

/// How a filled-in Create form makes its song: from your own words (or from none: Mumble, or Instrumental with no
/// description), or from the description, which Suno writes the words from. An instrumental sings nothing, so its
/// description counts even when the Lyrics box has words. None when there's nothing to make a song from.
pub fn create_mode(words: bool, described: bool, instrumental: bool, mumble: bool) -> Option<Mode> {
    let own_words = if instrumental { !described } else { words || mumble };
    if own_words { Some(Mode::Custom) } else { described.then_some(Mode::Simple) }
}

/// The style a Create form sends. A described song has no voice setting of its own, so the voice chosen goes with
/// it as style words, unless nobody sings.
pub fn created_style(style: &str, voice: usize, mode: Mode, instrumental: bool) -> String {
    let voice = match voice {
        1 if mode == Mode::Simple && !instrumental => "male vocals",
        2 if mode == Mode::Simple && !instrumental => "female vocals",
        _ => "",
    };
    [style.trim(), voice].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")
}

/// The written lyrics from POST /api/generate/lyrics/ and its polling.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct LyricsResult {
    pub id: Option<String>,
    pub status: Option<String>,
    pub title: Option<String>,
    pub text: Option<String>,
    pub error_message: Option<String>,
}

/// GET /api/prompts/suggestions: style ideas, as strings or objects with the text in a field; each once.
pub fn read_style_ideas(root: &Value) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut add = |list: &Vec<Value>| {
        for item in list {
            let text = match item {
                Value::String(s) => Some(s.trim().to_string()),
                Value::Object(_) => ["prompt", "text", "tags", "tag", "name", "label", "value"].iter().find_map(|n| item.get(*n).and_then(Value::as_str)).map(|s| s.trim().to_string()),
                _ => None,
            };
            if let Some(text) = text.filter(|t| !t.is_empty())
                && !found.iter().any(|f| f.eq_ignore_ascii_case(&text))
            {
                found.push(text);
            }
        }
    };
    match root {
        Value::Array(list) => add(list),
        _ => {
            for name in ["prompts", "suggestions", "tags", "styles"] {
                if let Some(list) = root.get(name).and_then(Value::as_array) {
                    add(list);
                }
            }
        }
    }
    found
}

/// A lyrics draft from Suno's lyrics editor.
#[derive(Debug, Clone, PartialEq)]
pub struct LyricsDraft {
    pub id: String,
    pub title: String,
    pub updated: Option<chrono::DateTime<chrono::Utc>>,
}

impl LyricsDraft {
    pub fn name(&self) -> String {
        if self.title.trim().is_empty() { t("Untitled") } else { self.title.trim().to_string() }
    }

    pub fn spoken_text(&self) -> String {
        match self.updated {
            Some(when) => {
                let local = when.with_timezone(&chrono::Local);
                let at = format!("{} {}", crate::i18n::long_date(local.date_naive()), local.format("%H:%M"));
                format!("{}, {}", self.name(), tf("changed {0}", &[&at]))
            }
            None => self.name(),
        }
    }
}

/// GET /api/lyrics-projects: {projects: [{id, title, updated_at}], next_cursor}.
pub fn read_lyrics_drafts(root: &Value) -> (Vec<LyricsDraft>, Option<String>) {
    let list = ["projects", "results", "items"].iter().find_map(|n| root.get(*n).and_then(Value::as_array));
    let drafts = list
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let id = ["id", "project_id"].iter().find_map(|n| p.get(*n).and_then(Value::as_str)).filter(|s| !s.is_empty())?.to_string();
            let title = ["title", "name"].iter().find_map(|n| p.get(*n).and_then(Value::as_str)).unwrap_or("").to_string();
            let updated = ["updated_at", "created_at"].iter().find_map(|n| p.get(*n).and_then(Value::as_str)).and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok()).map(|d| d.with_timezone(&chrono::Utc));
            Some(LyricsDraft { id, title, updated })
        })
        .collect();
    (drafts, root.get("next_cursor").and_then(Value::as_str).filter(|c| !c.is_empty()).map(str::to_string))
}

/// The words of one draft: the project's own "lyrics" field; failing that, the longest lyrics, content, text,
/// body or prompt at any depth.
pub fn read_lyrics_draft_text(root: &Value) -> Option<String> {
    if let Some(own) = root.get("lyrics").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
        return Some(own.trim().to_string());
    }
    fn look<'a>(value: &'a Value, depth: u8, best: &mut Option<&'a str>) {
        if depth > 6 {
            return;
        }
        match value {
            Value::Object(obj) => {
                for (name, v) in obj {
                    match v {
                        Value::String(s) if matches!(name.as_str(), "lyrics" | "content" | "text" | "body" | "prompt") => {
                            if !s.trim().is_empty() && s.len() > best.map_or(0, str::len) {
                                *best = Some(s);
                            }
                        }
                        _ => look(v, depth + 1, best),
                    }
                }
            }
            Value::Array(list) => list.iter().for_each(|v| look(v, depth + 1, best)),
            _ => {}
        }
    }
    let mut best = None;
    look(root, 0, &mut best);
    best.map(|s| s.trim().to_string())
}

/// A draft's title as Suno's lyrics editor sends it: trimmed and cut to 200 characters.
pub fn draft_title(title: &str) -> String {
    title.trim().chars().take(200).collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_say_what_they_support_and_remasters_leave_defaults_out() {
        let mut m = SunoModel { external_key: "chirp-v3-0".into(), ..SunoModel::default() };
        assert!(!m.supports("cover", &["persona", "cover"]) && m.cover_key() == "chirp-v3-5-tau");
        m.allowed_condition_combinations = Some(vec![vec!["cover".into()]]);
        assert!(m.supports("cover", &["cover"]) && !m.supports("cover", &["persona", "cover"]));
        m.capabilities = Some(vec!["extend".into()]);
        assert!(!m.supports("cover", &["cover"]));
        let r = RemasterRequest { clip_id: "c".into(), tone: Some(50.0), clarity: Some(80.0), ..RemasterRequest::default() };
        let body = r.body();
        assert!(body.get("tone").is_none() && (body["clarity"].as_f64().unwrap() - 0.8).abs() < 1e-9);
        let listed = [SunoModel { external_key: "old".into(), ..SunoModel::default() }, SunoModel { external_key: "chirp-halibut".into(), is_default: true, ..SunoModel::default() }];
        let offered: Vec<String> = remaster_models(&listed).into_iter().map(|m| m.external_key).collect();
        assert_eq!(offered, ["chirp-halibut", "old"], "only what the plan lists, its default first");
        assert!(remaster_models(&[]).is_empty());
    }

    #[test]
    fn style_ideas_and_drafts_read() {
        let ideas = read_style_ideas(&serde_json::json!({ "prompts": ["Lo-fi", { "text": "lo-fi" }, { "tag": "Jazz" }] }));
        assert_eq!(ideas, vec!["Lo-fi", "Jazz"]);
        let (drafts, next) = read_lyrics_drafts(&serde_json::json!({ "projects": [{ "id": "d1", "title": "" }, { "title": "no id" }], "next_cursor": "c" }));
        assert_eq!((drafts.len(), drafts[0].name(), next.as_deref()), (1, "Untitled".to_string(), Some("c")));
        let text = read_lyrics_draft_text(&serde_json::json!({ "doc": { "blocks": [{ "text": "short" }, { "content": "the longer words" }] } }));
        assert_eq!(text.as_deref(), Some("the longer words"));
    }

    #[test]
    fn the_body_has_every_field_and_sliders_only_when_set() {
        let mut r = GenerateRequest::new("chirp-fenix", Mode::Custom);
        r.prompt = "La la".into();
        let body = r.body();
        assert_eq!((body["mv"].as_str(), body["metadata"]["create_mode"].as_str()), (Some("chirp-fenix"), Some("custom")));
        assert!(body.get("cover_clip_id").is_some() && body.get("task").is_none() && body["metadata"].get("control_sliders").is_none());
        assert!(body.get("gpt_description_prompt").is_none(), "only Simple mode sends a description");
        r.weirdness = Some(40.0);
        r.token = Some("t".into());
        r.token_provider = Some(2);
        let body = r.body();
        assert_eq!((body["metadata"]["control_sliders"]["weirdness_constraint"].as_f64(), body["token_provider"].as_i64()), (Some(0.4), Some(2)));
    }

    #[test]
    fn variety_is_a_whole_number_and_mumble_sends_no_words() {
        let model = |key: &str| SunoModel { external_key: key.into(), ..SunoModel::default() };
        assert_eq!([model("chirp-junco").variety_default(), model("chirp-junco-wild").variety_default(), model("chirp-hawk").variety_default()], [Some(0), Some(0), Some(1)]);
        assert_eq!((model("chirp-fenix").variety_default(), model("chirp-goose").variety_default()), (None, Some(1)));
        let custom = SunoModel { custom_model_base_model: Some("chirp-junco".into()), ..model("chirp-custom-x") };
        assert_eq!(custom.variety_default(), Some(0));
        assert_eq!(SunoModel { major_version: Some(7.0), ..model("chirp-lark") }.variety_default(), Some(1));
        assert!(model("chirp-junco").takes_mumble() && !model("chirp-v3-5").takes_mumble());
        let parsed = read_models(&json!([{ "external_key": "chirp-junco", "major_version": "6", "custom_model_base_model": null }]));
        assert_eq!(parsed[0].major_version, Some(6.0), "an odd shape doesn't lose the model");

        let mut r = GenerateRequest::new("chirp-junco", Mode::Custom);
        r.variety = Some(9);
        r.mumble = true;
        r.prompt = "words".into();
        r.instrumental = true;
        let body = r.body();
        assert_eq!(body["metadata"]["control_sliders"]["aug_creativity"], json!(4));
        assert_eq!((body["metadata"]["is_mumble"].as_bool(), body["prompt"].as_str(), body["make_instrumental"].as_bool()), (Some(true), Some(""), Some(false)));
        let mut simple = GenerateRequest::new("chirp-junco", Mode::Simple);
        simple.mumble = true;
        assert_eq!(simple.body()["metadata"]["is_mumble"].as_bool(), Some(false), "mumble is for your own lyrics only");
    }

    #[test]
    fn stem_splits_and_added_parts_send_what_sunos_studio_sends() {
        let body = GenerateRequest::stem_split("song", "Rain", true).body();
        assert_eq!((body["mv"].as_str(), body["task"].as_str(), body["continue_clip_id"].as_str()), (Some(STEM_MODEL), Some("gen_stem"), Some("song")));
        assert_eq!((body["stem_type_id"].as_i64(), body["stem_type_group_name"].as_str(), body["stem_task"].as_str()), (Some(91), Some("Twelve"), Some("twelve")));
        assert!(body.get("stem_name").is_none() && body["metadata"]["is_remix"].as_bool() == Some(true) && body["title"] == json!("Rain"));
        assert_eq!(GenerateRequest::stem_split("song", "", false).body()["stem_task"], json!("two"));
        let drums = GenerateRequest::stem_extract("song", "Rain", "Drums").body();
        assert_eq!((drums["stem_task"].as_str(), drums["stem_type_group_name"].as_str(), drums["stem_name"].as_str()), (Some("extract"), Some("Drums"), Some("Drum Kit")));
        let sax = GenerateRequest::stem_extract("song", "Rain", "Saxophone").body();
        assert_eq!((sax["stem_type_group_name"].as_str(), sax["stem_name"].as_str()), (Some("Saxophone"), Some("Saxophone")));
        assert!(STEM_INSTRUMENTS.windows(2).all(|w| w[0] < w[1]), "the instruments stay in order with no repeats");
        assert_eq!([song_length(3), song_length(92), song_length(93), song_length(999)], [10, 90, 95, 360]);
        let mut sized = GenerateRequest::new("chirp-junco", Mode::Custom);
        sized.length = Some(120);
        assert_eq!(sized.body()["duration"], json!(120));
        sized.simple = true;
        assert!(sized.body().get("duration").is_none(), "Suno ignores length in description mode, so it isn't sent");
    }

    #[test]
    fn a_plans_models_do_what_the_list_of_combinations_never_names() {
        // A v6 model and a custom one, as GET /api/billing/info/ listed them on 2026-12-17.
        let listed = read_models(&json!([
            { "external_key": "chirp-hawk", "capabilities": ["underpainting", "all"], "allowed_condition_combinations": [["extend"], ["cover"], ["infill"], ["persona"], ["playlist"], ["underpaint"], ["overpaint"]] },
            { "external_key": "chirp-custom:x", "capabilities": ["generate", "cover", "sample", "mashup", "generate_stem"], "allowed_condition_combinations": [["extend"], ["cover"]] },
            { "external_key": "chirp-old", "capabilities": ["generate", "cover"], "allowed_condition_combinations": [["cover"]] }
        ]));
        for (task, condition) in [("mashup_condition", "mashup"), ("sample_condition", "sample"), ("stem_condition", "stem_condition")] {
            let fits: Vec<String> = models_for(&listed, task, &[condition]).into_iter().map(|m| m.external_key).collect();
            assert_eq!(fits, ["chirp-hawk", "chirp-custom:x"], "{task}");
        }
        assert!(listed[0].supports("infill", &["infill"]) && !listed[1].supports("infill", &["infill"]));
    }

    #[test]
    fn a_description_keeps_its_style_title_and_excluded_styles() {
        let mut r = GenerateRequest::new("chirp-junco", Mode::Simple);
        (r.description, r.newer_description) = (Some("a walk".into()), true);
        (r.title, r.tags) = ("Walk".into(), "death metal".into());
        let body = r.body();
        assert_eq!((body["task"].as_str(), body["attached_styles"].as_str(), body["tags"].as_str(), body["title"].as_str()), (Some("agentic_thinking"), Some("death metal"), Some(""), Some("Walk")));
        r.negative_tags = "guitar".into();
        let body = r.body();
        assert!(body.get("task").is_none() && body.get("attached_styles").is_none());
        assert_eq!((body["tags"].as_str(), body["override_fields"].clone(), body["metadata"]["create_mode"].as_str()), (Some("death metal"), json!(["tags"]), Some("custom")));
        assert_eq!((body["negative_tags"].as_str(), body["gpt_description_prompt"].as_str()), (Some("guitar"), Some("a walk")));
        (r.tags, r.negative_tags, r.newer_description) = (String::new(), String::new(), false);
        assert_eq!(r.body()["metadata"]["create_mode"], json!("simple"), "nothing to keep, so the plain older mode");
    }

    #[test]
    fn midi_sections_mashups_and_samples_send_sunos_fields() {
        let mut midi = GenerateRequest::new("chirp-junco", Mode::Simple);
        midi.description = Some("piano".into());
        midi.midi_upload_id = Some("m1".into());
        let body = midi.body();
        assert_eq!((body["user_uploaded_midi_id"].as_str(), body["task"].as_str(), body["metadata"]["lyrics_model"].as_str()), (Some("m1"), Some("agentic_thinking"), Some("default")));

        let song = |title: &str| SunoClip::from_value(&json!({ "id": "song", "title": title, "metadata": { "duration": 50.0 } })).unwrap();
        let model = |key: &str| SunoModel { external_key: key.into(), ..SunoModel::default() };
        let mut section = GenerateRequest::replace_section(&song("Rain"), &model("chirp-hawk"), 30.01, 45.0);
        section.prompt = "new words".into();
        section.length = Some(60);
        let body = section.body();
        assert_eq!((body["mv"].as_str(), body["task"].as_str(), body["title"].as_str()), (Some("chirp-hawk"), Some("infill"), Some("Rain (Section)")));
        let older = GenerateRequest::replace_section(&song(""), &model("chirp-auk"), 0.0, 20.0);
        assert_eq!((older.model.as_str(), older.title.as_str()), ("chirp-auk-infill", "Section"));
        assert_eq!((body["infill_start_s"].as_f64(), body["infill_end_s"].as_f64(), body["infill_dur_s"].as_f64()), (Some(30.0), Some(45.0), Some(15.0)));
        assert_eq!((body["infill_context_start_s"].as_f64(), body["infill_context_end_s"].as_f64()), (Some(15.0), Some(50.0)));
        assert_eq!((body["include_history_s"].as_f64(), body["include_future_s"].as_f64()), (Some(15.0), Some(5.0)));
        assert_eq!((body["continue_clip_id"].as_str(), body["metadata"]["infill_lyrics"].as_str()), (Some("song"), Some("new words")));
        assert!(body.get("make_instrumental").is_none() && body.get("duration").is_none());

        let mut newer = GenerateRequest::new("chirp-junco", Mode::Simple);
        newer.newer_description = true;
        newer.use_personalization = true;
        let body = newer.body();
        assert_eq!((body["task"].as_str(), body["use_personalization"].as_bool(), body["do_personalize_lyrics"].as_bool()), (Some("agentic_thinking"), Some(true), Some(false)));
        let mut around = GenerateRequest::new("chirp-hawk", Mode::Custom);
        assert_eq!(StemCondition::new("drums", "Add bass", None, None).add, "Add bass");
        around.stem_condition = Some(StemCondition::new("drums", "bass", Some(0.0), None));
        let body = around.body();
        assert_eq!((body["stem_condition_clip_id"].as_str(), body["stem_control_tags"].as_str(), body["batch_size"].as_i64()), (Some("drums"), Some("add bass"), Some(2)));
        assert!(body.get("use_personalization").is_none() && body.get("task").is_none());

        let mut mix = GenerateRequest::new("chirp-hawk", Mode::Custom);
        mix.mashup_clip_ids = Some(vec!["a".into(), "b".into()]);
        mix.sample = Some(Sample { clip_id: "c".into(), start: Some(10.0), end: None });
        let body = mix.body();
        assert_eq!((body["mashup_clip_ids"].clone(), body["sample_clip_ids"].clone(), body["sample_clip_starts"].clone()), (json!(["a", "b"]), json!(["c"]), json!([10.0])));
        let mut add = GenerateRequest::new("chirp-crow", Mode::Custom);
        add.underpainting_clip_id = Some("voice".into());
        let body = add.body();
        assert!(body["underpainting_clip_id"] == json!("voice") && body.get("overpainting_clip_id").is_none() && body.get("stem_task").is_none());
    }

    #[test]
    fn the_voice_goes_as_sunos_own_setting_with_lyrics() {
        assert_eq!((vocal_gender(0), vocal_gender(1).as_deref(), vocal_gender(2).as_deref()), (None, Some("m"), Some("f")));
        let mut request = GenerateRequest::new("chirp-crow", Mode::Custom);
        request.vocal_gender = vocal_gender(1);
        assert_eq!(request.body()["metadata"]["vocal_gender"].as_str(), Some("m"));
        assert!(GenerateRequest::new("chirp-crow", Mode::Custom).body()["metadata"].get("vocal_gender").is_none());
    }

    #[test]
    fn speech_and_sounds_send_what_sunos_pages_send() {
        let body = speech_request(" Hello there ", "calm", false, Some("f")).body();
        let m = &body["metadata"];
        assert_eq!((body["mv"].as_str(), body["prompt"].as_str(), body["tags"].as_str()), (Some(SPEECH_MODEL), Some("Hello there"), Some("calm")));
        assert_eq!((m["is_speech"].as_bool(), m["backing_music"].as_bool(), m["vocal_gender"].as_str()), (Some(true), Some(false), Some("f")));
        assert!(body.get("task").is_none() && m.get("sound_configs").is_none());

        let body = sound_request("chirp-hawk", "warm VINYL crackle", true, Some(90), Some("F#m")).body();
        let c = &body["metadata"]["sound_configs"];
        assert_eq!((body["task"].as_str(), body["title"].as_str(), body["tags"].as_str()), (Some("sound"), Some("Warm Vinyl Crackle"), Some("warm VINYL crackle")));
        assert_eq!((c["user_loop"].as_bool(), c["user_tempo"].as_i64(), c["user_key"].as_str()), (Some(true), Some(90), Some("F#m")));
        assert!(body["metadata"].get("is_speech").is_none());
        let c = sound_request("m", "x", false, Some(0), Some("H")).body()["metadata"]["sound_configs"].clone();
        assert!(c.get("user_tempo").is_none() && c.get("user_key").is_none());
    }

    #[test]
    fn only_sound_models_make_sounds() {
        let model = |key: &str, caps: Option<Vec<&str>>| SunoModel { external_key: key.into(), capabilities: caps.map(|c| c.into_iter().map(String::from).collect()), ..SunoModel::default() };
        let all = [model("a", Some(vec!["sound"])), model("b", Some(vec!["all"])), model("c", Some(vec!["cover"])), model("d", None)];
        let keys: Vec<String> = sound_models(&all).into_iter().map(|m| m.external_key).collect();
        assert_eq!(keys, ["a", "b"]);
    }

    #[test]
    fn a_description_is_not_sent_as_lyrics() {
        let mut r = GenerateRequest::new("chirp-fenix", Mode::Simple);
        r.description = Some("a sea shanty".into());
        let body = r.body();
        assert_eq!((body["prompt"].as_str(), body["gpt_description_prompt"].as_str()), (Some(""), Some("a sea shanty")));
        assert_eq!(body["metadata"]["create_mode"].as_str(), Some("simple"));
        r.prompt = "the description was put here".into();
        assert_eq!(r.body()["prompt"].as_str(), Some("the description was put here"));
    }

    #[test]
    fn lengths_count_utf16_and_percent_reads_numbers() {
        let mut r = GenerateRequest::new("m", Mode::Simple);
        r.description = Some("a".repeat(11));
        let limits = MaxLengths { description: 10, ..MaxLengths::default() };
        assert_eq!(r.check_lengths(limits).as_deref(), Some("Description is 11 characters. The limit is 10."));
    }

    #[test]
    fn the_create_form_makes_the_song_from_what_was_filled_in() {
        // Words, description, Instrumental, Mumble.
        assert_eq!(create_mode(false, false, false, false), None);
        assert_eq!(create_mode(true, true, false, false), Some(Mode::Custom));
        assert_eq!(create_mode(false, true, false, false), Some(Mode::Simple));
        assert_eq!(create_mode(false, false, false, true), Some(Mode::Custom));
        assert_eq!(create_mode(false, false, true, false), Some(Mode::Custom));
        assert_eq!(create_mode(false, true, true, true), Some(Mode::Simple), "Mumble means nothing in an instrumental, so the description isn't dropped");
        assert_eq!(create_mode(true, true, true, false), Some(Mode::Simple), "the words can't be sung, so the description isn't dropped");
    }

    #[test]
    fn takes_move_one_number_across_them() {
        let song = GenerateRequest::new("m", Mode::Custom);
        let takes = |choice, vary| song.clone().takes(choice, vary, &SunoModel::default()).unwrap();
        assert_eq!(takes(0, 1).iter().map(|s| s.weirdness).collect::<Vec<_>>(), [None], "one take isn't varied");
        assert_eq!(takes(2, 1).iter().map(|s| s.weirdness).collect::<Vec<_>>(), [Some(15.0), Some(50.0), Some(85.0)]);
        assert_eq!(takes(1, 2).iter().map(|s| (s.weirdness, s.style_influence)).collect::<Vec<_>>(), [(None, Some(15.0)), (None, Some(85.0))]);
        assert_eq!(takes(3, 0).iter().filter(|s| s.weirdness.is_none() && s.style_influence.is_none()).count(), 5);
    }

    #[test]
    fn a_model_without_sliders_says_which_choice_to_change() {
        let without = SunoModel { features: Some(vec!["other".into()]), ..SunoModel::default() };
        let mut song = GenerateRequest::new("m", Mode::Custom);
        assert_eq!(song.clone().takes(1, 0, &without).map(|t| t.len()), Ok(2));
        assert_eq!(song.clone().takes(0, 1, &without).map(|t| t.len()), Ok(1), "one take isn't varied");
        assert!(song.clone().takes(1, 1, &without).unwrap_err().contains("Set Vary across takes to None"));
        song.weirdness = Some(60.0);
        assert!(song.takes(1, 1, &without).unwrap_err().contains("Tick Let Suno choose"));
    }

    #[test]
    fn numbers_are_turned_down_for_a_model_without_sliders() {
        let without = SunoModel { features: Some(vec!["other".into()]), ..SunoModel::default() };
        let with = SunoModel { features: Some(vec!["create_control_sliders".into()]), ..SunoModel::default() };
        let mut song = GenerateRequest::new("m", Mode::Custom);
        assert!(song.sliders_problem(&without).is_none(), "Suno chooses");
        song.weirdness = Some(60.0);
        assert!(song.sliders_problem(&without).is_some());
        assert!(song.sliders_problem(&with).is_none());
        assert!(song.sliders_problem(&SunoModel::default()).is_none(), "Suno lists no features");
    }

    #[test]
    fn a_described_song_takes_its_voice_as_style_words() {
        assert_eq!(created_style(" waltz ", 1, Mode::Simple, false), "waltz, male vocals");
        assert_eq!(created_style("", 2, Mode::Simple, false), "female vocals");
        assert_eq!(created_style("waltz", 2, Mode::Simple, true), "waltz", "an instrumental asks for no voice");
        assert_eq!(created_style("waltz", 2, Mode::Custom, false), "waltz", "it goes as vocal_gender instead");
    }

    #[test]
    fn personas_set_their_task_and_source_song() {
        let info = PersonaInfo::read(&serde_json::json!({ "root_clip_id": "r", "persona_type": "VOX", "clip": { "id": "r", "metadata": { "duration": 90.5 } } }));
        assert_eq!((info.is_voice, info.root_duration), (true, Some(90.5)));
        let mut r = GenerateRequest::new("m", Mode::Custom);
        r.apply_persona(&info, Some(false)).unwrap();
        assert_eq!((r.task.as_deref(), r.artist_clip_id.as_deref(), r.artist_end), (Some("artist_consistency"), Some("r"), Some(90.5)));
        let none = PersonaInfo::read(&serde_json::json!({ "root_clip_id": EMPTY_CLIP_ID }));
        assert!(GenerateRequest::new("m", Mode::Custom).apply_persona(&none, None).is_err());
    }

    #[test]
    fn shared_models_join_the_plan_without_replacing_it() {
        let mut models = read_models(&json!([{ "external_key": "chirp-v5", "name": "v5", "is_default_model": true }]));
        let shared = read_shared_models(&json!({
            "generation_config": { "capabilities": ["generate", "cover"], "allowed_condition_combinations": [["cover"], [], ["persona", "cover"]] },
            "items": [ { "external_key": "chirp-v5", "name": "Renamed", "capabilities": ["generate", "vox"] }, { "external_key": "ana-model", "id": 7, "name": "Ana's model" }, { "external_key": "chirp-v9", "name": "Not in the plan" }, { "name": "no key" } ]
        }));
        assert_eq!(shared.combinations, vec![vec!["cover".to_string()], vec!["persona".to_string(), "cover".to_string()]]);
        add_shared_models(&mut models, shared);
        assert_eq!(models.len(), 2);
        assert_eq!((models[0].name.as_str(), models[0].takes_voice_personas()), ("v5", Some(true)));
        assert!(models[1].shared && models[1].can_use);
        assert_eq!(models[1].capabilities.as_deref(), Some(&["generate".to_string(), "cover".to_string()][..]));
        assert_eq!(models[1].display_name(), "Ana's model, shared with you");
    }

    #[test]
    fn models_skip_odd_entries_and_start_on_the_last_one_used() {
        let models = read_models(&serde_json::json!([{ "external_key": "a", "name": "A" }, { "external_key": "b", "is_default_model": true }, 5, { "external_key": "c", "can_use": false }]));
        let usable = usable(&models);
        assert_eq!(usable.len(), 2);
        assert_eq!((starting_model(&usable, "a"), starting_model(&usable, "zzz")), (0, 1));
    }
}
