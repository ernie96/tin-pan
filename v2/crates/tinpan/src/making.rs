//! Making new versions of a song (the Song menu's Make from it): Extend, Cover and Remaster, each in a form
//! that stays open, as in Tin Pan 1, so you can make one, listen, change something and make another. The
//! songs they start go to the top of your songs and are followed until they're ready, like new songs.

use std::cell::Cell;
use std::rc::Rc;

use tinpan_core::clip::SunoClip;
use tinpan_core::create::{self, GenerateRequest, Mode, RemasterRequest, SunoModel};
use tinpan_core::i18n::{t, tf};
use wxdragon::prelude::*;

use crate::layout::{Fields, SunoSlider, box_lines};
use crate::net::{Command, FormId};
use crate::tool_form::{self, ToolForm, wrong};
use crate::{App, speech, with_app};

/// Suno's own values for remaster strength (variation_category) and kind (style_profile), with their words.
const STRENGTHS: [(&str, &str); 3] = [("subtle", "Subtle"), ("normal", "Normal"), ("high", "High")];
const PROFILES: [(&str, &str); 3] = [("natural", "Natural"), ("boost", "Boost"), ("clarity", "Clarity")];

/// Suno only remasters songs up to this long.
const LONGEST_REMASTER: f64 = 960.0;

/// The latest a time in a song may be when its length isn't known: an hour.
pub(crate) const LONGEST_UNKNOWN: f64 = 3600.0;

/// My Workspace first (id "default"), then your others, each with the id behind it.
pub(crate) fn workspace_lines(workspaces: &[tinpan_core::api::Workspace]) -> (Vec<String>, Vec<String>) {
    let mut items = vec![t("My Workspace")];
    let mut ids = vec!["default".to_string()];
    for w in workspaces.iter().filter(|w| w.id != "default") {
        items.push(w.name.clone());
        ids.push(w.id.clone());
    }
    (items, ids)
}

/// The chosen workspace's id; None for My Workspace, where new songs go anyway.
pub(crate) fn workspace_at(ids: &[String], choice: &Choice) -> Option<String> {
    choice.get_selection().and_then(|i| ids.get(i as usize)).filter(|id| id.as_str() != "default").cloned()
}

/// The style part of the forms that make a song from another one, under the box for the style itself.
pub(crate) struct StyleFields {
    pub exclude: TextCtrl,
    pub weirdness: SunoSlider,
    pub influence: SunoSlider,
}

impl StyleFields {
    /// Puts what's chosen in the request.
    pub(crate) fn fill(&self, request: &mut GenerateRequest) {
        request.negative_tags = self.exclude.get_value().trim().to_string();
        request.weirdness = self.weirdness.value();
        request.style_influence = self.influence.value();
    }
}

impl App {
    /// Suno only extends, covers or remasters a song once it's finished.
    pub(crate) fn finished(&self, song: &SunoClip) -> bool {
        if song.is_complete() {
            return true;
        }
        speech::say(&if song.has_failed() { t("That song failed to generate.") } else { t("That song isn't finished yet.") });
        false
    }

    /// Runs a Make from it command on the selected song, once it's finished.
    pub(crate) fn with_finished_song(&mut self, f: impl FnOnce(&mut Self, SunoClip)) {
        self.with_song(|app, song| {
            if app.finished(&song) {
                f(app, song);
            }
        });
    }

    pub(crate) fn plan_models(&self) -> Vec<SunoModel> {
        self.billing.as_ref().map(|b| create::usable(&b.models)).unwrap_or_default()
    }

    /// The models that can make `what` with these sources, as Suno's web client offers them, and the one to
    /// start on; None (said) when none can. Picking one Suno can't use was a way to get "song failed".
    pub(crate) fn models_for(&self, task: &str, what: &str, conditions: &[&str]) -> Option<(Vec<SunoModel>, usize)> {
        let plan = self.plan_models();
        if plan.is_empty() {
            speech::say(&t("Models haven't loaded yet. Press F5 in the Create window (Ctrl+N), then try again."));
            return None;
        }
        let fits = create::models_for(&plan, task, conditions);
        if fits.is_empty() {
            speech::say(&tf("None of the models on your plan can make {0}.", &[&t(what)]));
            return None;
        }
        let at = create::starting_model(&fits, &self.config.current.last_model);
        Some((fits, at))
    }

    /// The Persona list's lines, and the persona id behind each line after "No persona", taken when the form
    /// opens, so personas loading again meanwhile can't swap one for another.
    pub(crate) fn persona_items(&self) -> (Vec<String>, Vec<String>) {
        let mut items = vec![t("No persona")];
        items.extend(self.personas.iter().map(|p| p.name.clone()));
        (items, self.personas.iter().map(|p| p.id.clone()).collect())
    }

    /// The id behind the persona chosen; None for "No persona".
    pub(crate) fn persona_at(ids: &[String], choice: &Choice) -> Option<String> {
        choice.get_selection().and_then(|i| (i as usize).checked_sub(1)).and_then(|i| ids.get(i)).cloned()
    }

    /// The Workspace list's lines, My Workspace first, and the workspace id behind each, taken when the form
    /// opens, so workspaces loading again meanwhile can't swap one for another.
    pub(crate) fn workspace_items(&self) -> (Vec<String>, Vec<String>) {
        workspace_lines(&self.workspaces)
    }

    /// The Workspace choice the making forms share, starting on My Workspace, and the ids behind its lines.
    pub(crate) fn form_workspace(&self, form: &Fields) -> (Choice, Vec<String>) {
        let (items, ids) = self.workspace_items();
        // No access key: the forms already use most letters (Remaster's K is Kind).
        (form.choice("Workspace", items, 0), ids)
    }

    /// Says so and returns false when numbers were given for sliders the model doesn't take.
    pub(crate) fn sliders_fit(model: &SunoModel, request: &GenerateRequest) -> bool {
        let Some(problem) = request.sliders_problem(model) else { return true };
        speech::say_error(&problem);
        false
    }

    /// What goes under a form's Style box: Style boost and Style ideas, which put their result in that box, the
    /// styles to leave out, and how closely to follow it all.
    pub(crate) fn form_style(form: &Fields, style: TextCtrl, lyrics: TextCtrl, instrumental: Option<CheckBox>) -> StyleFields {
        let row = form.row();
        row.button("Style _boost", move || {
            with_app(|app| {
                let text = style.get_value().trim().to_string();
                if text.is_empty() {
                    wrong(&style, &t("Type a style first, even a word or two."));
                    return;
                }
                let no_words = instrumental.is_some_and(|i| i.get_value());
                let words = (!no_words).then(|| lyrics.get_value()).filter(|l| !l.trim().is_empty());
                let form = app.box_for_answer(style);
                speech::say(&t("Boosting the style."));
                app.net.send(Command::BoostStyle { style: text, lyrics: words, instrumental: no_words, form });
            });
        });
        row.button("Style i_deas...", move || {
            with_app(|app| {
                let form = app.box_for_answer(style);
                app.net.send(Command::StyleIdeas { form });
            });
        });
        let exclude = form.text("_Exclude styles", "", 1);
        let (left, right) = form.halves();
        let weirdness = left.slider("_Weirdness", "Let Suno choose the weirdness", 50);
        let influence = right.slider("Style in_fluence", "Let Suno choose the style influence", 50);
        StyleFields { exclude, weirdness, influence }
    }

    // ── Extend ──────────────────────────────────────────────────────────

    /// Ctrl+E: continues the song from a point you choose.
    pub(crate) fn extend(&mut self) {
        self.with_finished_song(|app, song| {
            // Uploaded audio is extended with its own task.
            let task = if song.metadata.as_ref().and_then(|m| m.kind.as_deref()) == Some("upload") { "upload_extend" } else { "extend" };
            let Some((models, at)) = app.models_for(task, "extensions", &["extend"]) else { return };
            let length = song.duration().unwrap_or(0.0);
            let intro = tf("Continues {0} from a point you choose. Leave lyrics empty to let Suno carry on. Use Get whole song afterwards to join the parts.", &[&song.display_title()]);
            let form = ToolForm::new(&app.frame, &tf("Extend {0}", &[&song.display_title()]), &intro);
            let from = form.time("Extend f_rom (seconds, or minutes:seconds)", (length > 0.0).then_some(length));
            let title = form.text("_Title", song.own_title(), 1);
            let words = form.group("Lyrics");
            let lyrics = words.text("_Lyrics for the new part", "", 6);
            let lyrics_obf = words.choice("Lyrics obfuscation", tinpan_core::obfuscate::choices(), 0);
            let sound = form.group("Style");
            let style = sound.text("_Style", song.style(), 1);
            let styling = Self::form_style(&sound, style, lyrics, None);
            let (left, right) = form.group("Model and voice").halves();
            let model = left.choice("_Model", models.iter().map(SunoModel::display_name).collect(), at);
            let (workspace, workspace_ids) = app.form_workspace(&left);
            let max_mode = left.check("Ma_x mode", false);
            let (persona_names, persona_ids) = app.persona_items();
            let persona = right.choice("_Persona", persona_names, 0);
            let voice = right.choice("_Voice", crate::create_window::voice_choices(), 0);
            let max = if length > 0.0 { length } else { LONGEST_UNKNOWN };
            form.show(&t("Extend"), move || {
                with_app(|app| {
                    let Some(at) = tool_form::seconds_within(&from, max) else {
                        wrong(&from, &tf("{0} must be between {1} and {2}.", &[&t("Extend from"), &tinpan_core::clip::format_time(0.0), &tinpan_core::clip::format_time(max)]));
                        return;
                    };
                    let chosen = models[model.get_selection().unwrap_or(0) as usize].clone();
                    let mut request = GenerateRequest::new(&chosen.external_key, Mode::Custom);
                    let words = lyrics.get_value().trim().to_string();
                    request.title = title.get_value().trim().to_string();
                    request.prompt = tool_form::obfuscated(&words, &lyrics_obf);
                    request.tags = style.get_value().trim().to_string();
                    styling.fill(&mut request);
                    request.continue_clip_id = Some(song.id.clone());
                    request.continue_at = Some(at);
                    request.task = Some(task.to_string());
                    request.persona_id = Self::persona_at(&persona_ids, &persona);
                    request.max_mode = max_mode.get_value();
                    request.vocal_gender = create::vocal_gender(voice.get_selection().unwrap_or(0) as usize);
                    request.is_remix = true;
                    request.workspace_id = workspace_at(&workspace_ids, &workspace);
                    if Self::sliders_fit(&chosen, &request) {
                        app.start_job(&tf("Extending {0}.", &[&song.display_title()]), request, &chosen);
                    }
                });
            });
        });
    }

    // ── Cover ───────────────────────────────────────────────────────────

    /// Ctrl+Shift+C: the song's words come first (stored, or its timed lyrics), then the form opens.
    pub(crate) fn cover(&mut self) {
        self.with_finished_song(|app, song| {
            if app.models_for("cover", "covers", &["cover"]).is_some() {
                app.net.send(Command::CoverLyrics { clip: Box::new(song) });
            }
        });
    }

    /// `original`: the song's words; None when they didn't load, which doesn't make it an instrumental.
    pub(crate) fn cover_form(&mut self, song: SunoClip, original: Option<String>) {
        let Some((models, at)) = self.models_for("cover", "covers", &["cover"]) else { return };
        let was_instrumental = song.metadata.as_ref().and_then(|m| m.make_instrumental) == Some(true) || original.as_deref() == Some("");
        let intro = tf("Makes a new version of {0} in another style, keeping its melody. The lyrics start as the original words.", &[&song.display_title()]);
        let form = ToolForm::new(&self.frame, &tf("Cover {0}", &[&song.display_title()]), &intro);
        let start_title = Some(song.own_title()).filter(|t| !t.is_empty()).map(|t| tf("{0} (Cover)", &[&t])).unwrap_or_default();
        let title = form.text("_Title", &start_title, 1);
        let words = form.group("Lyrics");
        let lyrics = words.text("_Lyrics (change them, or keep the original words)", original.as_deref().unwrap_or(""), 8);
        let change = words.text("_How to change the lyrics (for example: make the chorus rhyme)", "", 1);
        let row = words.row();
        // The Style box is made further down, where Tab reaches it; Rewrite tells Suno the style too.
        let style_box: Rc<Cell<Option<TextCtrl>>> = Rc::default();
        let style_now = style_box.clone();
        row.button("_Rewrite the lyrics now", move || {
            with_app(|app| {
                if lyrics.get_value().trim().is_empty() {
                    wrong(&lyrics, &t("Put lyrics in the Lyrics box first."));
                    return;
                }
                let how = change.get_value().trim().to_string();
                if how.is_empty() {
                    wrong(&change, &t("Say how to change them in the How to change box first."));
                    return;
                }
                let form = app.box_for_answer(lyrics);
                speech::say(&t("Rewriting the lyrics."));
                let style = style_now.get().map(|style| style.get_value()).unwrap_or_default();
                app.net.send(Command::Cowrite { lyrics: lyrics.get_value(), instruction: how, title: title.get_value(), style, form });
            });
        });
        row.button("Back to the ori_ginal words", move || {
            let Some(words) = &original else {
                speech::say(&t("The original words didn't load."));
                return;
            };
            lyrics.set_value(&box_lines(words));
            speech::say(&t("The original words are back in the Lyrics box."));
        });
        let lyrics_obf = words.choice("Lyrics obfuscation", tinpan_core::obfuscate::choices(), 0);
        let instrumental = words.check("_Instrumental (no singing)", was_instrumental);
        let mumble = words.check("M_umble: sing sounds instead of words", false);
        let sound = form.group("Style");
        let style = sound.text("New _style", song.style(), 1);
        style_box.set(Some(style));
        let styling = Self::form_style(&sound, style, lyrics, Some(instrumental));
        let audio = sound.slider("_Audio influence: how closely to follow the original", "Let Suno choose the audio influence", 50);
        let (left, right) = form.group("Model and voice").halves();
        let model = left.choice("_Model", models.iter().map(SunoModel::display_name).collect(), at);
        let (persona_names, persona_ids) = self.persona_items();
        let persona = left.choice("_Persona", persona_names, 0);
        let voice = left.choice("_Voice", crate::create_window::voice_choices(), 0);
        let max_mode = left.check("Ma_x mode", false);
        let variety = right.choice("Variety (v6 and later)", crate::create_window::variety_choices(), 0);
        let length = right.choice("Song length (v6 and later)", crate::create_window::length_choices(), 0);
        let (workspace, workspace_ids) = self.form_workspace(&right);
        form.show(&t("Make cover"), move || {
            with_app(|app| {
                let no_words = instrumental.get_value();
                let mumbling = !no_words && mumble.get_value();
                let words = lyrics.get_value().trim().to_string();
                if !no_words && !mumbling && words.is_empty() {
                    wrong(&lyrics, &t("Add lyrics, or tick Instrumental or Mumble."));
                    return;
                }
                let chosen = models[model.get_selection().unwrap_or(0) as usize].clone();
                if mumbling && !chosen.takes_mumble() {
                    wrong(&model, &t("The model you chose can't mumble. Choose v4.5+ or newer, or untick Mumble."));
                    return;
                }
                let persona_id = Self::persona_at(&persona_ids, &persona);
                if persona_id.is_some() && !chosen.supports("cover", &["persona", "cover"]) && !chosen.supports("cover", &["vox", "cover"]) {
                    wrong(&persona, &tf("{0} can't make a cover with a persona. Choose No persona, or another model.", &[&chosen.display_name()]));
                    return;
                }
                let mut request = GenerateRequest::new(&chosen.cover_key(), Mode::Custom);
                request.title = title.get_value().trim().to_string();
                request.prompt = if no_words { String::new() } else { tool_form::obfuscated(&words, &lyrics_obf) };
                request.instrumental = no_words;
                request.tags = style.get_value().trim().to_string();
                styling.fill(&mut request);
                request.cover_clip_id = Some(song.id.clone());
                request.task = Some("cover".into());
                request.persona_id = persona_id;
                request.audio_influence = audio.value();
                request.max_mode = max_mode.get_value();
                request.vocal_gender = if no_words { None } else { create::vocal_gender(voice.get_selection().unwrap_or(0) as usize) };
                request.mumble = mumbling;
                request.variety = crate::create_window::chosen_variety(&chosen, variety.get_selection().unwrap_or(0) as usize);
                request.length = chosen.variety_default().and(crate::create_window::chosen_length(length.get_selection().unwrap_or(0) as usize));
                request.is_remix = true;
                request.workspace_id = workspace_at(&workspace_ids, &workspace);
                if Self::sliders_fit(&chosen, &request) {
                    app.start_job(&tf("Covering {0}.", &[&song.display_title()]), request, &chosen);
                }
            });
        });
    }

    // ── Remaster ────────────────────────────────────────────────────────

    /// Ctrl+Shift+M: a cleaner, newer-sounding version of the same song.
    pub(crate) fn remaster(&mut self) {
        self.with_finished_song(|app, song| {
            let Some(billing) = &app.billing else {
                speech::say(&t("Plan details haven't loaded yet. Press F5 in the Create window (Ctrl+N), then try again."));
                return;
            };
            if billing.is_paid() == Some(false) && billing.free_remasters_left.unwrap_or(0) <= 0 {
                speech::say(&t("Remasters need Pro or Premier."));
                return;
            }
            let models = create::remaster_models(&billing.remaster_models);
            if models.is_empty() {
                speech::say(&t("Suno offers no remaster models to this account."));
                return;
            }
            if song.duration().is_some_and(|d| d > LONGEST_REMASTER) {
                speech::say(&t("Suno only remasters songs up to 16 minutes long."));
                return;
            }
            let intro = t("Makes a cleaner, newer-sounding version of the same song. Strength is how much it may change. Kind: Natural stays close to the original, Boost lifts it, Clarity sharpens it. The five numbers under Fine controls start at what Suno uses.");
            let form = ToolForm::new(&app.frame, &tf("Remaster {0}", &[&song.display_title()]), &intro);
            let at = models.iter().position(|m| m.is_default).unwrap_or(0);
            let model = form.choice("Remaster _model", models.iter().map(SunoModel::display_name).collect(), at);
            let strength = form.choice("Remaster s_trength", STRENGTHS.iter().map(|(_, l)| t(l)).collect(), 1);
            let profile = form.choice("Remaster _kind", PROFILES.iter().map(|(_, l)| t(l)).collect(), 1);
            let style = form.text("_Style (optional)", "", 1);
            // Each starts at Suno's own value, so leaving it as it is sends what Suno would use anyway.
            let controls = form.group("Fine controls");
            let freedom = controls.plain_slider("_Freedom (Suno uses 0)", 0);
            let tone = controls.plain_slider("T_one (Suno uses 50)", 50);
            let clarity = controls.plain_slider("_Clarity (Suno uses 50)", 50);
            let fine = controls.plain_slider("Fine stre_ngth (Suno uses 50)", 50);
            let stereo = controls.plain_slider("Stereo _width (Suno uses 50)", 50);
            let (workspace, workspace_ids) = app.form_workspace(&form);
            form.show(&t("Remaster"), move || {
                let request = RemasterRequest {
                    clip_id: song.id.clone(),
                    model: models[model.get_selection().unwrap_or(0) as usize].external_key.clone(),
                    style: style.get_value(),
                    strength: STRENGTHS[strength.get_selection().unwrap_or(1) as usize].0.into(),
                    profile: PROFILES[profile.get_selection().unwrap_or(1) as usize].0.into(),
                    freedom: Some(f64::from(freedom.value())),
                    tone: Some(f64::from(tone.value())),
                    clarity: Some(f64::from(clarity.value())),
                    fine_strength: Some(f64::from(fine.value())),
                    stereo_width: Some(f64::from(stereo.value())),
                };
                let starting = tf("Remastering {0}.", &[&song.display_title()]);
                with_app(|app| {
                    speech::say(&starting);
                    app.net.send(Command::Remaster { request: Box::new(request), workspace_id: workspace_at(&workspace_ids, &workspace) });
                });
            });
        });
    }

    /// Sends a made-from-a-song request (extend, cover), saying what started.
    pub(crate) fn start_job(&mut self, starting: &str, request: GenerateRequest, model: &SunoModel) {
        if let Some(problem) = request.check_lengths(model.limits()) {
            speech::say_error(&problem);
            return;
        }
        speech::say(starting);
        self.net.send(Command::Generate { request: Box::new(request), model_takes_voice: model.takes_voice_personas(), job: true });
    }

    /// A number to send with a request whose answer goes into this box of an open form.
    pub(crate) fn box_for_answer(&mut self, target: TextCtrl) -> FormId {
        // Forms closed since then are forgotten.
        self.form_boxes.retain(|_, b| b.is_valid());
        self.last_form_box += 1;
        self.form_boxes.insert(self.last_form_box, target);
        self.last_form_box
    }

    /// The box an answer goes into; None once its form has closed.
    pub(crate) fn form_box(&mut self, form: FormId) -> Option<TextCtrl> {
        self.form_boxes.remove(&form).filter(|b| b.is_valid())
    }
}

#[cfg(test)]
mod tests {
    use super::workspace_lines;
    use tinpan_core::api::Workspace;

    #[test]
    fn my_workspace_comes_first_once_with_the_others_after() {
        let list = vec![
            Workspace { id: "default".into(), name: "Mine".into(), songs: Some(3) },
            Workspace { id: "p1".into(), name: "Demos".into(), songs: None },
        ];
        let (items, ids) = workspace_lines(&list);
        assert_eq!(ids, ["default", "p1"]);
        assert_eq!(items[1], "Demos");
        assert_eq!(items.len(), 2);
        assert_eq!(workspace_lines(&[]).1, ["default"]);
    }
}
