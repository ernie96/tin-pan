//! More of what Suno does with a song's parts, in the Song menu's Make from it: splitting into up to 12 stems,
//! and adding vocals or an instrumental to a song, as Suno's own Studio and Create pages send them.

use tinpan_core::clip::SunoClip;
use tinpan_core::create::{self, GenerateRequest, Mode, SunoModel};
use tinpan_core::i18n::{t, tf};
use wxdragon::prelude::*;

use crate::tool_form::{self, ToolForm};
use crate::{App, speech, with_app};

impl App {
    /// Split into 12 stems: Suno's Auto Split, which makes up to 12 stems (vocals, drums, bass, guitar and so
    /// on) as new songs in the library. Suno charges for it and keeps it to paid plans; it says so if not.
    pub(crate) fn twelve_stems(&mut self) {
        self.with_finished_song(|app, song| {
            let request = GenerateRequest::stem_split(&song.id, song.title.as_deref().unwrap_or("").trim(), true);
            let model = SunoModel { external_key: create::STEM_MODEL.into(), can_use: true, ..SunoModel::default() };
            app.start_job(&tf("Splitting {0} into up to 12 stems. Its stems, under Related songs, lists them once they're ready.", &[&song.display_title()]), request, &model);
        });
    }

    /// Pull out one part: Suno's Split from Mix (a group such as Drums, Pro and Premier) or Advanced Split (one
    /// of about 240 instruments, Premier). Suno sends back the part and the song without it, two versions of
    /// each. The form stays open, so you can pull out another part.
    pub(crate) fn pull_out_part(&mut self) {
        self.with_finished_song(|app, song| {
            let intro = tf("Pulls one part out of {0}. Suno sends back the part and the song without it, each in two versions, under Its stems. The first 12 parts are Split from Mix (Pro and Premier plans); the instruments after them are Advanced Split (Premier). Each costs credits.", &[&song.display_title()]);
            let form = ToolForm::new(&app.frame, &tf("Pull out one part of {0}", &[&song.display_title()]), &intro);
            let mut parts: Vec<String> = create::STEM_GROUPS.iter().map(|g| t(g.2)).collect();
            parts.extend(create::STEM_INSTRUMENTS.iter().map(|i| (*i).to_string()));
            let part = form.choice("_Part", parts, 0);
            form.show(&t("Pull out"), move || {
                let at = part.get_selection().unwrap_or(0) as usize;
                let key = create::STEM_GROUPS.get(at).map(|g| g.0).or_else(|| create::STEM_INSTRUMENTS.get(at - create::STEM_GROUPS.len()).copied());
                let Some(key) = key else { return };
                let request = GenerateRequest::stem_extract(&song.id, song.title.as_deref().unwrap_or("").trim(), key);
                let model = SunoModel { external_key: create::STEM_MODEL.into(), can_use: true, ..SunoModel::default() };
                let name = part.get_string_selection().unwrap_or_default();
                with_app(|app| app.start_job(&tf("Pulling {0} out of {1}. Its stems, under Related songs, lists it once it's ready.", &[&name, &song.display_title()]), request, &model));
            });
        });
    }

    /// Add vocals: Suno sings your lyrics over this song's music.
    pub(crate) fn add_vocals(&mut self) {
        self.with_finished_song(|app, song| {
            let Some((models, at)) = app.models_for("overpainting", "songs with vocals added", &["overpaint"]) else { return };
            let intro = tf("Makes a new song with singing over the music of {0}. Type the words to sing.", &[&song.display_title()]);
            let form = ToolForm::new(&app.frame, &tf("Add vocals to {0}", &[&song.display_title()]), &intro);
            let title = form.text("_Title", song.title.as_deref().unwrap_or("").trim(), 1);
            let lyrics = form.text("_Lyrics", "", 6);
            let lyrics_obf = form.choice("Lyrics obfuscation", tinpan_core::obfuscate::choices(), 0);
            let style = form.text("_Style", style_of(&song), 1);
            let exclude = form.text("_Exclude styles", "", 1);
            let voice = form.choice("_Voice", crate::create_window::voice_choices(), 0);
            let model = form.choice("_Model", models.iter().map(SunoModel::display_name).collect(), at);
            let (workspace, workspace_ids) = app.form_workspace(&form);
            form.show(&t("Add vocals"), move || {
                with_app(|app| {
                    let words = lyrics.get_value().trim().to_string();
                    if words.is_empty() {
                        speech::say(&t("Type the lyrics to sing first."));
                        lyrics.set_focus();
                        return;
                    }
                    let chosen = models[model.get_selection().unwrap_or(0) as usize].clone();
                    let mut request = part_request(&chosen, &title, &style, &exclude, &workspace_ids, &workspace);
                    request.prompt = tool_form::obfuscated(&words, &lyrics_obf);
                    request.vocal_gender = create::vocal_gender(voice.get_selection().unwrap_or(0) as usize);
                    request.task = Some("overpainting".into());
                    request.overpainting_clip_id = Some(song.id.clone());
                    app.start_job(&tf("Adding vocals to {0}.", &[&song.display_title()]), request, &chosen);
                });
            });
        });
    }

    /// Add instrumental: Suno makes music under this song's singing. The lyrics start as the song's own, which
    /// Suno uses to follow the singing.
    pub(crate) fn add_instrumental(&mut self) {
        self.with_finished_song(|app, song| {
            let Some((models, at)) = app.models_for("underpainting", "songs with music added", &["underpaint"]) else { return };
            let intro = tf("Makes a new song with music under the singing of {0}. Describe the music in Style.", &[&song.display_title()]);
            let form = ToolForm::new(&app.frame, &tf("Add an instrumental to {0}", &[&song.display_title()]), &intro);
            let title = form.text("_Title", song.title.as_deref().unwrap_or("").trim(), 1);
            let style = form.text("_Style", style_of(&song), 1);
            let exclude = form.text("_Exclude styles", "", 1);
            let lyrics = form.text("Lyrics of the sin_ging", song.lyrics().unwrap_or(""), 6);
            let model = form.choice("_Model", models.iter().map(SunoModel::display_name).collect(), at);
            let (workspace, workspace_ids) = app.form_workspace(&form);
            form.show(&t("Add instrumental"), move || {
                with_app(|app| {
                    if style.get_value().trim().is_empty() {
                        speech::say(&t("Describe the music in Style first."));
                        style.set_focus();
                        return;
                    }
                    let chosen = models[model.get_selection().unwrap_or(0) as usize].clone();
                    let mut request = part_request(&chosen, &title, &style, &exclude, &workspace_ids, &workspace);
                    request.prompt = lyrics.get_value().trim().to_string();
                    request.task = Some("underpainting".into());
                    request.underpainting_clip_id = Some(song.id.clone());
                    app.start_job(&tf("Adding an instrumental to {0}.", &[&song.display_title()]), request, &chosen);
                });
            });
        });
    }
}

fn style_of(song: &SunoClip) -> &str {
    song.metadata.as_ref().and_then(|m| m.tags.as_deref()).unwrap_or("")
}

/// What Add vocals and Add instrumental share: the model, title, style, styles left out and workspace.
fn part_request(model: &SunoModel, title: &TextCtrl, style: &TextCtrl, exclude: &TextCtrl, workspace_ids: &[String], workspace: &Choice) -> GenerateRequest {
    let mut request = GenerateRequest::new(&model.external_key, Mode::Custom);
    request.title = title.get_value().trim().to_string();
    request.tags = style.get_value().trim().to_string();
    request.negative_tags = exclude.get_value().trim().to_string();
    request.is_remix = true;
    request.workspace_id = crate::making::workspace_at(workspace_ids, workspace);
    request
}
