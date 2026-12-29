//! The rest of the Song menu's Make from it, as in Tin Pan 1: Use as inspiration, Get whole song, Stems,
//! Change speed, Reverse, Crop, Fade, Make a video and Make a persona. The forms stay open (tool_form.rs),
//! except Make a persona's, which is a question to answer once.

use tinpan_core::clip::{SunoClip, format_time};
use tinpan_core::create::{GenerateRequest, Mode, SunoModel};
use tinpan_core::i18n::{t, tf};
use wxdragon::prelude::*;

use crate::form::{self, Field};
use crate::net::{Command, EditJob};
use crate::tool_form::{self, ToolForm, wrong};
use crate::{App, speech, with_app};

/// The title typed in a form, or `otherwise` when its box is empty.
fn typed_title(title: &TextCtrl, otherwise: String) -> String {
    let typed = title.get_value().trim().to_string();
    if typed.is_empty() { otherwise } else { typed }
}

impl App {
    /// Sends an edit of a finished song, saying what started.
    fn start_edit(&mut self, song: &SunoClip, starting: &str, job: EditJob) {
        speech::say(starting);
        self.net.send(Command::Edit { clip_id: song.id.clone(), job });
    }

    /// Ctrl+J: joins an extended song's parts into one.
    pub(crate) fn whole_song(&mut self) {
        self.with_finished_song(|app, song| app.start_edit(&song, &tf("Joining the parts of {0}.", &[&song.display_title()]), EditJob::WholeSong));
    }

    /// Ctrl+Shift+S: the song split into its stems.
    pub(crate) fn stems(&mut self) {
        self.with_finished_song(|app, song| app.start_edit(&song, &tf("Splitting into stems: {0}.", &[&song.display_title()]), EditJob::Stems));
    }

    /// Use as inspiration: a brand-new song that takes after this one.
    pub(crate) fn inspire(&mut self) {
        self.with_finished_song(|app, song| {
            let Some((models, at)) = app.models_for("playlist_condition", "songs inspired by another", &["playlist"]) else { return };
            let intro = tf("Makes a new song that takes after {0}: its sound and feel, with your own lyrics and style.", &[&song.display_title()]);
            let form = ToolForm::new(&app.frame, &tf("Use {0} as inspiration", &[&song.display_title()]), &intro);
            let title = form.text("_Title", "", 1);
            let words = form.group("Lyrics");
            let lyrics = words.text("_Lyrics", "", 6);
            let lyrics_obf = words.choice("Lyrics obfuscation", tinpan_core::obfuscate::choices(), 0);
            let instrumental = words.check("_Instrumental (no singing)", false);
            let sound = form.group("Style");
            let style = sound.text("_Style", song.style(), 1);
            let styling = Self::form_style(&sound, style, lyrics, Some(instrumental));
            let (left, right) = form.group("Model and voice").halves();
            let model = left.choice("_Model", models.iter().map(SunoModel::display_name).collect(), at);
            let max_mode = left.check("Ma_x mode", false);
            let voice = right.choice("_Voice", crate::create_window::voice_choices(), 0);
            let (workspace, workspace_ids) = app.form_workspace(&right);
            form.show(&t("Make song"), move || {
                with_app(|app| {
                    let no_words = instrumental.get_value();
                    let words = lyrics.get_value().trim().to_string();
                    if !no_words && words.is_empty() {
                        return wrong(&lyrics, &t("Add lyrics, or tick Instrumental."));
                    }
                    let chosen = models[model.get_selection().unwrap_or(0) as usize].clone();
                    let mut request = GenerateRequest::new(&chosen.external_key, Mode::Custom);
                    request.title = title.get_value().trim().to_string();
                    request.prompt = if no_words { String::new() } else { tool_form::obfuscated(&words, &lyrics_obf) };
                    request.instrumental = no_words;
                    request.tags = style.get_value().trim().to_string();
                    styling.fill(&mut request);
                    request.task = Some("playlist_condition".into());
                    request.playlist_id = Some("inspiration".into());
                    request.playlist_clip_ids = Some(vec![song.id.clone()]);
                    request.max_mode = max_mode.get_value();
                    request.vocal_gender = if no_words { None } else { tinpan_core::create::vocal_gender(voice.get_selection().unwrap_or(0) as usize) };
                    request.workspace_id = crate::making::workspace_at(&workspace_ids, &workspace);
                    if Self::sliders_fit(&chosen, &request) {
                        app.start_job(&tf("Making a song inspired by {0}.", &[&song.display_title()]), request, &chosen);
                    }
                });
            });
        });
    }

    pub(crate) fn change_speed(&mut self) {
        self.with_finished_song(|app, song| {
            let intro = tf("Makes a new song from {0} at another speed. Leave the title empty for one that says the speed.", &[&song.display_title()]);
            let form = ToolForm::new(&app.frame, &tf("Change the speed of {0}", &[&song.display_title()]), &intro);
            let percent = form.number("_Speed in percent: 100 is as it is, 50 is half speed, 200 is double", 100, 25, 400);
            let keep_pitch = form.check("_Keep the pitch (otherwise it gets higher when faster, like a tape)", true);
            let title = form.text("_Title", "", 1);
            form.show(&t("Change speed"), move || {
                let multiplier = (f64::from(percent.value()) / 100.0 * 10_000.0).round() / 10_000.0;
                if (multiplier - 1.0).abs() < f64::EPSILON {
                    return wrong(&percent, &t("Choose a speed other than 100."));
                }
                let name = typed_title(&title, song.titled(&format!("{}x", tinpan_core::times::trim_number(multiplier))));
                with_app(|app| app.start_edit(&song, &tf("Changing the speed of {0}.", &[&song.display_title()]), EditJob::Speed { multiplier, keep_pitch: keep_pitch.get_value(), title: name }));
            });
        });
    }

    pub(crate) fn reverse(&mut self) {
        self.with_finished_song(|app, song| {
            let form = ToolForm::new(&app.frame, &tf("Reverse {0}", &[&song.display_title()]), &tf("Makes a new song from {0} played backwards.", &[&song.display_title()]));
            let title = form.text("_Title", &song.titled(&t("Reversed")), 1);
            form.show(&t("Reverse"), move || {
                let name = typed_title(&title, song.titled(&t("Reversed")));
                with_app(|app| app.start_edit(&song, &tf("Reversing {0}.", &[&song.display_title()]), EditJob::Reverse { title: name }));
            });
        });
    }

    pub(crate) fn crop(&mut self) {
        self.with_finished_song(|app, song| {
            let length = song.duration().unwrap_or(0.0);
            let max = if length > 0.0 { length } else { crate::making::LONGEST_UNKNOWN };
            let intro = tf("Makes a new song from {0} ({1}): keep only the part between From and To, or take that part out.", &[&song.display_title(), &format_time(length)]);
            let form = ToolForm::new(&app.frame, &tf("Crop {0}", &[&song.display_title()]), &intro);
            let (left, right) = form.halves();
            let from = left.time("_From (seconds, or minutes:seconds)", Some(0.0));
            let to = right.time("_To (seconds, or minutes:seconds)", (length > 0.0).then_some(length));
            let kind = form.choice("_What to do with that part", vec![t("Keep only this part"), t("Take this part out")], 0);
            let title = form.text("T_itle (empty says what was done)", "", 1);
            form.show(&t("Crop"), move || {
                let within = |text: &TextCtrl, name: &str| match tool_form::seconds_within(text, max) {
                    Some(s) => Some(s),
                    None => {
                        wrong(text, &tf("{0} must be between {1} and {2}.", &[&name, &format_time(0.0), &format_time(max)]));
                        None
                    }
                };
                let (Some(start), Some(end)) = (within(&from, &t("From")), within(&to, &t("To"))) else { return };
                if end <= start {
                    return wrong(&to, &t("To must be later than From."));
                }
                let remove = kind.get_selection() == Some(1);
                let name = typed_title(&title, song.titled(&if remove { t("Section removed") } else { t("Cropped") }));
                with_app(|app| app.start_edit(&song, &tf("Cropping {0}.", &[&song.display_title()]), EditJob::Crop { start, end, remove, title: name }));
            });
        });
    }

    pub(crate) fn fade(&mut self) {
        self.with_finished_song(|app, song| {
            let intro = tf("Makes a new song from {0} that fades in at the start, out at the end, or both.", &[&song.display_title()]);
            let form = ToolForm::new(&app.frame, &tf("Fade {0}", &[&song.display_title()]), &intro);
            let fade_in = form.number("Fade _in over this many seconds (0 for none)", 0, 0, 60);
            let fade_out = form.number("Fade _out over this many seconds (0 for none)", 5, 0, 60);
            let title = form.text("_Title (empty says what was done)", "", 1);
            form.show(&t("Fade"), move || {
                let seconds = |number: &SpinCtrl| Some(f64::from(number.value())).filter(|v| *v > 0.0);
                let (seconds_in, seconds_out) = (seconds(&fade_in), seconds(&fade_out));
                let suffix = match (seconds_in, seconds_out) {
                    (None, None) => return wrong(&fade_in, &t("Give a fade in, a fade out, or both.")),
                    (Some(_), Some(_)) => t("Fade"),
                    (Some(_), None) => t("Fade in"),
                    (None, Some(_)) => t("Fade out"),
                };
                let name = typed_title(&title, song.titled(&suffix));
                with_app(|app| app.start_edit(&song, &tf("Fading {0}.", &[&song.display_title()]), EditJob::Fade { fade_in: seconds_in, fade_out: seconds_out, title: name }));
            });
        });
    }

    /// Make a video: Suno makes it while you carry on; Tin Pan says when it's ready.
    pub(crate) fn make_video(&mut self) {
        self.with_finished_song(|app, song| {
            speech::say(&tf("Making the video for {0}. You'll hear when it's ready.", &[&song.display_title()]));
            app.net.send(Command::MakeVideo { clip: Box::new(song) });
        });
    }

    pub(crate) fn video_ready(&mut self, clip_id: &str, url: String) {
        let Some(song) = self.find_song(clip_id) else { return };
        self.each_copy(clip_id, |s| s.video_url = Some(url.clone()));
        speech::say_quietly(&tf("The video for {0} is ready. Download video saves it.", &[&song.display_title()]));
    }

    pub(crate) fn make_persona(&mut self) {
        self.with_finished_song(|app, song| {
            let fields = vec![
                Field::line("_Name", song.title.as_deref().unwrap_or_default(), 80),
                Field::line("_Description (the voice and style, for example)", song.metadata.as_ref().and_then(|m| m.tags.as_deref()).unwrap_or_default(), 0),
                Field::check("_Public: others can use it too", false),
            ];
            let intro = t("A persona keeps this song's voice and style, so new songs, covers and extends can sound like it. Choose it in the Persona box when you make one.");
            let title = tf("Make a persona from {0}", &[&song.display_title()]);
            let Some(fields) = form::show(&app.frame, &title, &intro, &t("Make persona"), fields, form::needs(0, t("Give the persona a name."))) else { return };
            app.net.send(Command::MakePersona { clip_id: song.id, name: fields[0].text(), description: fields[1].text(), public: fields[2].checked() });
        });
    }
}
