//! More of Suno's ways of making a song from songs, in the Song menu's Make from it: Replace a section (make
//! part of a song again, with new words), Mashup (two songs made into one) and Sample (a new song built on a
//! part of another), as Suno's Create page sends them.

use tinpan_core::clip::SunoClip;
use tinpan_core::create::{GenerateRequest, Infill, Mode, Sample, StemCondition, SunoModel};
use tinpan_core::i18n::{t, tf};

use crate::tool_form::{self, ToolForm};
use crate::net::Command;
use crate::{App, speech, with_app};

/// Suno makes a section of up to two minutes, as its Studio checks it.
const LONGEST_SECTION: f64 = 120.0;

fn style_of(song: &SunoClip) -> &str {
    song.metadata.as_ref().and_then(|m| m.tags.as_deref()).unwrap_or("")
}

fn plain_title(song: &SunoClip) -> String {
    song.title.as_deref().map(str::trim).unwrap_or("").to_string()
}

impl App {
    /// Replace a section: Suno makes the part from Start to End again, with the new words if you give some,
    /// fitting it to the music around it. The rest of the song stays as it is.
    pub(crate) fn replace_section(&mut self) {
        self.with_finished_song(|app, song| {
            let Some((models, at)) = app.models_for("infill", "replaced sections", &["infill"]) else { return };
            let length = song.duration().unwrap_or(0.0);
            let middle = length / 2.0;
            let intro = tf("Makes the part of {0} from Start to End again, fitting it to the music around it. Suno sends back the new part with up to 15 seconds of the song either side, as a song of its own. Type the words for that part, or leave Words empty for music only. Up to two minutes.", &[&song.display_title()]);
            let form = ToolForm::new(&app.frame, &tf("Replace a section of {0}", &[&song.display_title()]), &intro);
            let from = form.time("St_art (seconds, or minutes:seconds)", Some((middle - 15.0).max(0.0)));
            let to = form.time("_End (seconds, or minutes:seconds)", Some((middle + 15.0).min(length)));
            let words = form.text("_Words for the section", "", 4);
            let style = form.text("_Style", style_of(&song), 1);
            let model = form.choice("_Model", models.iter().map(SunoModel::display_name).collect(), at);
            let (workspace, workspace_ids) = app.form_workspace(&form);
            form.show(&t("Replace section"), move || {
                let (Some(start), Some(end)) = (tool_form::seconds(&from), tool_form::seconds(&to)) else {
                    speech::say(&t("Type the start and end as seconds, or minutes:seconds."));
                    return;
                };
                if end <= start || (length > 0.0 && end > length + 0.5) {
                    speech::say(&t("The end has to come after the start, inside the song."));
                    return;
                }
                if end - start > LONGEST_SECTION {
                    speech::say(&t("Suno replaces up to two minutes at a time."));
                    return;
                }
                let chosen = models[model.get_selection().unwrap_or(0) as usize].clone();
                // v4.5 replaces sections with its own infill model, as Suno's form does.
                let key = if chosen.external_key == "chirp-auk" { "chirp-auk-infill".to_string() } else { chosen.external_key.clone() };
                let mut request = GenerateRequest::new(&key, Mode::Custom);
                let title = plain_title(&song);
                request.title = if title.is_empty() { t("Section") } else { tf("{0} (Section)", &[&title]) };
                request.tags = style.get_value().trim().to_string();
                request.prompt = words.get_value().trim().to_string();
                request.task = Some("infill".into());
                request.is_remix = true;
                request.infill = Some(Infill::new(&song.id, start, end, length));
                request.workspace_id = crate::making::workspace_at(&workspace_ids, &workspace);
                with_app(|app| app.start_job(&tf("Replacing a section of {0}.", &[&song.display_title()]), request, &chosen));
            });
        });
    }

    /// Mashup: the selected song and one marked song made into a new one, in the style you describe.
    pub(crate) fn mashup(&mut self) {
        self.with_finished_song(|app, song| {
            let other = app.shown().marked_songs().into_iter().find(|s| s.id != song.id && s.is_complete());
            let Some(other) = other else {
                speech::say(&t("Mark the other song first (Ctrl+Space), then choose Mashup on this one."));
                return;
            };
            let Some((models, at)) = app.models_for("mashup_condition", "mashups", &["mashup"]) else { return };
            let intro = tf("Makes a new song from {0} and {1} together. Leave Lyrics empty for an instrumental, or type the words to sing.", &[&song.display_title(), &other.display_title()]);
            let form = ToolForm::new(&app.frame, &tf("Mashup of {0} and {1}", &[&song.display_title(), &other.display_title()]), &intro);
            let title = form.text("_Title", &tf("{0} x {1}", &[&plain_title(&song), &plain_title(&other)]), 1);
            let lyrics = form.text("_Lyrics", "", 6);
            let style = form.text("_Style", style_of(&song), 1);
            let exclude = form.text("_Exclude styles", "", 1);
            let model = form.choice("_Model", models.iter().map(SunoModel::display_name).collect(), at);
            let (workspace, workspace_ids) = app.form_workspace(&form);
            form.show(&t("Make mashup"), move || {
                let chosen = models[model.get_selection().unwrap_or(0) as usize].clone();
                let mut request = GenerateRequest::new(&chosen.external_key, Mode::Custom);
                request.title = title.get_value().trim().to_string();
                request.prompt = lyrics.get_value().trim().to_string();
                request.instrumental = request.prompt.is_empty();
                request.tags = style.get_value().trim().to_string();
                request.negative_tags = exclude.get_value().trim().to_string();
                request.task = Some("mashup_condition".into());
                request.is_remix = true;
                request.mashup_clip_ids = Some(vec![song.id.clone(), other.id.clone()]);
                request.workspace_id = crate::making::workspace_at(&workspace_ids, &workspace);
                with_app(|app| app.start_job(&tf("Making a mashup of {0} and {1}.", &[&song.display_title(), &other.display_title()]), request, &chosen));
            });
        });
    }

    /// Build a song around it: Suno keeps this song (a stem, such as a drum or vocal part, works best) and
    /// makes the rest around it, adding what you name.
    pub(crate) fn song_around_stem(&mut self) {
        self.with_finished_song(|app, song| {
            let Some((models, at)) = app.models_for("stem_condition", "songs built around a stem", &["stem_condition"]) else { return };
            let length = song.duration().unwrap_or(0.0);
            let intro = tf("Keeps {0} and makes a song around it. Works best on a stem, such as a drum or vocal part. Say what to add, for example: add bass, piano. Suno makes two songs.", &[&song.display_title()]);
            let form = ToolForm::new(&app.frame, &tf("Build a song around {0}", &[&song.display_title()]), &intro);
            let add = form.text("What to a_dd (for example: add bass, piano)", "", 1);
            let style = form.text("_Style", "", 1);
            let title = form.text("_Title", "", 1);
            let lyrics = form.text("_Lyrics (empty for an instrumental)", "", 4);
            let from = form.time("St_art (seconds, or minutes:seconds)", Some(0.0));
            let to = form.time("_End (seconds, or minutes:seconds)", (length > 0.0).then_some(length));
            let model = form.choice("_Model", models.iter().map(SunoModel::display_name).collect(), at);
            let (workspace, workspace_ids) = app.form_workspace(&form);
            form.show(&t("Build song"), move || {
                let what = add.get_value().trim().to_string();
                if what.is_empty() {
                    speech::say(&t("Say what to add first, for example: add bass, piano."));
                    return;
                }
                let (start, end) = (tool_form::seconds(&from), tool_form::seconds(&to));
                if let (Some(s), Some(e)) = (start, end)
                    && e <= s
                {
                    speech::say(&t("The end has to come after the start, inside the song."));
                    return;
                }
                let chosen = models[model.get_selection().unwrap_or(0) as usize].clone();
                let mut request = GenerateRequest::new(&chosen.external_key, Mode::Custom);
                request.title = title.get_value().trim().to_string();
                request.prompt = lyrics.get_value().trim().to_string();
                request.instrumental = request.prompt.is_empty();
                request.tags = style.get_value().trim().to_string();
                request.task = Some("stem_condition".into());
                request.is_remix = true;
                let add = if what.to_lowercase().starts_with("add ") { what } else { format!("add {what}") };
                request.stem_condition = Some(StemCondition { clip_id: song.id.clone(), add, start, end });
                request.workspace_id = crate::making::workspace_at(&workspace_ids, &workspace);
                with_app(|app| app.start_job(&tf("Building a song around {0}.", &[&song.display_title()]), request, &chosen));
            });
        });
    }

    /// Join the marked songs in Studio: Suno Studio places them one after another and exports them as one
    /// song. The first step of Studio in Tin Pan.
    pub(crate) fn join_in_studio(&mut self) {
        let songs: Vec<SunoClip> = self.shown().marked_songs().into_iter().filter(SunoClip::is_complete).collect();
        if songs.len() < 2 {
            speech::say(&t("Mark at least two finished songs (Ctrl+Space), in the order to join them, then choose this again."));
            return;
        }
        let parts: Vec<(String, f64)> = songs.iter().map(|s| (s.id.clone(), s.duration().unwrap_or(0.0))).collect();
        if parts.iter().any(|(_, d)| *d <= 0.0) {
            speech::say(&t("Suno hasn't said how long one of the marked songs is. Refresh the list, then try again."));
            return;
        }
        let first = plain_title(&songs[0]);
        let mut fields = [crate::form::Field { label: "_Title", value: crate::form::Value::Text { value: tf("{0} (Joined)", &[&first]), multiline: false, max_len: 200 } }];
        let intro = tf("Joins {0} songs one after another, in the list's order, in a Suno Studio project, and exports them as one new song.", &[&songs.len()]);
        if !crate::form::show(&self.frame, &t("Join the marked songs in Studio"), &intro, &t("Join"), &mut fields) {
            return;
        }
        let title = fields[0].text();
        speech::say(&tf("Joining {0} songs in Suno Studio. This can take a minute or two.", &[&songs.len()]));
        self.net.send(Command::JoinInStudio { title, parts });
    }

    /// Account menu, My taste: Suno's own summary of what you make and like.
    pub(crate) fn my_taste(&mut self) {
        if self.signed_in_or_say() {
            self.net.send(Command::MyTaste);
        }
    }

    pub(crate) fn my_taste_loaded(&mut self, summary: Option<String>) {
        let text = summary.unwrap_or_else(|| t("Suno has no summary of your taste yet. It writes one once you've made and liked more songs."));
        crate::dialogs::show_document(&self.frame, &t("My taste, as Suno sums it up"), &text);
    }

    /// Sample: a new song built on a part of this one, in the style you describe.
    pub(crate) fn sample(&mut self) {
        self.with_finished_song(|app, song| {
            let Some((models, at)) = app.models_for("sample_condition", "songs built on a sample", &["sample"]) else { return };
            let length = song.duration().unwrap_or(0.0);
            let intro = tf("Makes a new song built on the part of {0} from Start to End. Leave Lyrics empty for an instrumental.", &[&song.display_title()]);
            let form = ToolForm::new(&app.frame, &tf("Sample {0}", &[&song.display_title()]), &intro);
            let from = form.time("St_art (seconds, or minutes:seconds)", Some(0.0));
            let to = form.time("_End (seconds, or minutes:seconds)", Some(length.min(30.0)));
            let title = form.text("_Title", "", 1);
            let lyrics = form.text("_Lyrics", "", 6);
            let style = form.text("_Style", "", 1);
            let exclude = form.text("E_xclude styles", "", 1);
            let model = form.choice("_Model", models.iter().map(SunoModel::display_name).collect(), at);
            let (workspace, workspace_ids) = app.form_workspace(&form);
            form.show(&t("Make song"), move || {
                let (start, end) = (tool_form::seconds(&from), tool_form::seconds(&to));
                if let (Some(s), Some(e)) = (start, end)
                    && e <= s
                {
                    speech::say(&t("The end has to come after the start, inside the song."));
                    return;
                }
                if style.get_value().trim().is_empty() {
                    speech::say(&t("Describe the new song in Style first."));
                    return;
                }
                let chosen = models[model.get_selection().unwrap_or(0) as usize].clone();
                let mut request = GenerateRequest::new(&chosen.external_key, Mode::Custom);
                request.title = title.get_value().trim().to_string();
                request.prompt = lyrics.get_value().trim().to_string();
                request.instrumental = request.prompt.is_empty();
                request.tags = style.get_value().trim().to_string();
                request.negative_tags = exclude.get_value().trim().to_string();
                request.task = Some("sample_condition".into());
                request.is_remix = true;
                request.sample = Some(Sample { clip_id: song.id.clone(), start, end });
                request.workspace_id = crate::making::workspace_at(&workspace_ids, &workspace);
                with_app(|app| app.start_job(&tf("Making a song built on {0}.", &[&song.display_title()]), request, &chosen));
            });
        });
    }
}
