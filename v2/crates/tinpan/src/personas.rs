//! Create menu: Personas (yours, loved or followed: their songs, source song, love, rename, public or private,
//! trash), Custom models (train one from a playlist of 6 to 100 of your songs, rename, archive) and Lyrics
//! mashup, as Tin Pan 1 has them. Lists are chosen with Enter; a song list opens in the Discover tab.

use tinpan_core::create::SunoModel;
use tinpan_core::i18n::{plural, t, tf};
use tinpan_core::personas::{ModelBase, PendingModel, PersonaDetails, PersonaList};
use tinpan_core::playlist::Playlist;

use crate::form::{self, Field};
use crate::net::{Command, FormId};
use crate::tool_form::{ToolForm, wrong};
use crate::{App, dialogs, speech, with_app};

/// Suno's limit on a custom model's name.
const MODEL_NAME_MAX: usize = 16;

const LISTS: [(PersonaList, &str); 3] = [(PersonaList::Mine, "My personas"), (PersonaList::Loved, "Personas I love"), (PersonaList::Followed, "Personas I follow")];

/// What to do with a persona, said and run.
#[derive(Clone, Copy)]
enum PersonaAction {
    Songs,
    SourceSong,
    Love,
    Edit,
    Visibility,
    Trash,
}

impl App {
    /// Create menu, Personas: which list, then its personas.
    pub(crate) fn personas(&mut self) {
        if !self.signed_in_or_say() {
            return;
        }
        let names: Vec<String> = LISTS.iter().map(|(_, n)| t(n)).collect();
        if let Some(i) = dialogs::pick(&self.frame, &t("Personas"), &t("Which personas"), &t("Open"), &names) {
            self.net.send(Command::PersonaList { list: LISTS[i].0 });
        }
    }

    pub(crate) fn persona_list_loaded(&mut self, list: PersonaList, personas: Vec<PersonaDetails>) {
        if personas.is_empty() {
            speech::say(&if list == PersonaList::Mine { t("You have no personas yet.") } else { t("None yet.") });
            return;
        }
        let name = LISTS.iter().find(|(l, _)| *l == list).map(|(_, n)| t(n)).unwrap_or_default();
        let lines: Vec<String> = personas.iter().map(PersonaDetails::spoken_text).collect();
        // Escape in what can be done with a persona goes back to the list of them.
        while let Some(i) = dialogs::pick(&self.frame, &name, &t("Personas"), &t("Choose"), &lines) {
            if self.persona_actions(personas[i].clone()) {
                return;
            }
        }
    }

    /// What can be done with a persona, and doing it; false when nothing was chosen.
    fn persona_actions(&mut self, p: PersonaDetails) -> bool {
        let mut actions = vec![(t("Songs made with it"), PersonaAction::Songs)];
        if p.root_clip_id.is_some() {
            actions.push((t("Its source song"), PersonaAction::SourceSong));
        }
        actions.push((if p.is_loved { t("Stop loving it") } else { t("Love it") }, PersonaAction::Love));
        if p.is_owned {
            actions.push((t("Rename and describe..."), PersonaAction::Edit));
            actions.push((if p.is_public { t("Make private") } else { t("Make public") }, PersonaAction::Visibility));
            actions.push((if p.is_trashed { t("Restore from the trash") } else { t("Move to trash") }, PersonaAction::Trash));
        }
        let lines: Vec<String> = actions.iter().map(|(l, _)| l.clone()).collect();
        let Some(i) = dialogs::pick(&self.frame, &p.display_name(), &t("What to do with it"), &t("Choose"), &lines) else { return false };
        let name = p.display_name();
        match actions[i].1 {
            PersonaAction::Songs => self.net.send(Command::PersonaSongs { id: p.id, name }),
            PersonaAction::SourceSong => {
                if let Some(root) = p.root_clip_id {
                    self.net.send(Command::PersonaSource { clip_id: root, name });
                }
            }
            PersonaAction::Love => self.net.send(Command::LovePersona { id: p.id, name }),
            PersonaAction::Edit => {
                let fields = vec![Field::line("_Name", &p.name, 80), Field::line("_Description (the voice and style, for example)", &p.description, 0)];
                let named = form::needs(0, t("Give the persona a name."));
                if let Some(fields) = form::show(&self.frame, &tf("Rename and describe {0}", &[&name]), "", &t("Save"), fields, named) {
                    let new_name = fields[0].text();
                    self.net.send(Command::EditPersona { id: p.id, name: new_name.clone(), description: fields[1].text(), public: p.is_public, said: tf("Saved {0}.", &[&new_name]) });
                }
            }
            PersonaAction::Visibility => {
                let said = if p.is_public { tf("{0} is private.", &[&name]) } else { tf("{0} is public.", &[&name]) };
                self.net.send(Command::EditPersona { id: p.id, name: p.name, description: p.description, public: !p.is_public, said });
            }
            PersonaAction::Trash => {
                if !p.is_trashed && !dialogs::confirm(&self.frame, &tf("Move the persona \"{0}\" to the trash?", &[&name]), &t("Move to trash")) {
                    return false;
                }
                let said = if p.is_trashed { tf("Restored {0} from the trash.", &[&name]) } else { tf("Moved {0} to trash.", &[&name]) };
                self.net.send(Command::TrashPersona { id: p.id, undo: p.is_trashed, said });
            }
        }
        true
    }

    // ── Custom models ───────────────────────────────────────────────────

    fn custom_models_now(&self) -> Vec<SunoModel> {
        self.billing.as_ref().map(|b| b.models.iter().filter(|m| m.is_custom()).cloned().collect()).unwrap_or_default()
    }

    /// Create menu, Custom models: train a new one, or your trained ones and those still training.
    pub(crate) fn custom_models(&mut self) {
        if !self.signed_in_or_say() {
            return;
        }
        self.net.send(Command::PendingModels);
    }

    pub(crate) fn custom_models_loaded(&mut self, pending: Vec<PendingModel>) {
        let ready = self.custom_models_now();
        let mut lines = vec![t("Train a new custom model from a playlist...")];
        lines.extend(ready.iter().map(SunoModel::display_name));
        lines.extend(pending.iter().map(|m| tf("{0}, still training", &[&m.name])));
        // Escape in what can be done with a model goes back to the list of them.
        while let Some(i) = dialogs::pick(&self.frame, &t("Custom models"), &t("Models"), &t("Choose"), &lines) {
            if i == 0 {
                self.net.send(Command::ModelBases);
                return;
            }
            let Some(model) = ready.get(i - 1).cloned() else {
                speech::say_error(&t("Suno is still training it; it shows up in the model list when it's ready."));
                continue;
            };
            if self.custom_model_actions(model) {
                return;
            }
        }
    }

    /// What can be done with a custom model, and doing it; false when nothing was chosen.
    fn custom_model_actions(&mut self, model: SunoModel) -> bool {
        let Some(id) = model.id.clone() else { return false };
        let name = model.display_name();
        match dialogs::pick(&self.frame, &name, &t("What to do with it"), &t("Choose"), &[t("Rename..."), t("Archive it")]) {
            Some(0) => {
                let fields = vec![Field::line("_Name, up to 16 characters", &model.name, MODEL_NAME_MAX)];
                if let Some(fields) = form::show(&self.frame, &tf("Rename {0}", &[&name]), "", &t("Save"), fields, form::needs(0, t("Give the model a name."))) {
                    let new_name = fields[0].text();
                    self.net.send(Command::RenameModel { id, name: new_name.clone(), said: tf("Saved {0}.", &[&new_name]) });
                }
            }
            Some(1) if dialogs::confirm(&self.frame, &tf("Archive the custom model \"{0}\"? It leaves your model list.", &[&name]), &t("Archive")) => {
                self.net.send(Command::ArchiveModel { id, said: tf("Archived {0}.", &[&name]) });
            }
            _ => return false,
        }
        true
    }

    /// Train a custom model: a playlist of your songs, a name and the model it starts from.
    pub(crate) fn train_model_form(&mut self, bases: Vec<ModelBase>) {
        let playlists: Vec<Playlist> = self.sections[crate::views::LIBRARY].views.iter().filter_map(|v| v.playlist.clone()).collect();
        if playlists.is_empty() {
            speech::say(&t("Put 6 to 100 of your songs in a playlist first; the model learns from them."));
            return;
        }
        let mut fields = vec![
            Field::choice("_Playlist with the songs to learn from", playlists.iter().map(Playlist::spoken_text).collect(), 0),
            Field::line("_Name, up to 16 characters", "", MODEL_NAME_MAX),
        ];
        if !bases.is_empty() {
            fields.push(Field::choice("_Base model", bases.iter().map(|b| b.name.clone()).collect(), bases.iter().position(|b| b.is_default).unwrap_or(0)));
        }
        let intro = t("Suno learns your sound from the finished songs you made in a playlist (6 to 100 of them), and the new model joins your model list when it's trained. Your plan has to include custom models.");
        let named = form::needs(1, t("Give the model a name."));
        let Some(fields) = form::show(&self.frame, &t("Train a custom model"), &intro, &t("Train"), fields, named) else { return };
        let name = fields[1].text();
        let base = fields.get(2).and_then(|f| bases.get(f.selected())).map(|b| b.key.clone());
        let playlist = playlists[fields[0].selected()].id.clone();
        self.net.send(Command::TrainModel { playlist_id: playlist, name, base });
    }

    /// How many finished songs of yours the playlist gave; fewer than 6 isn't enough.
    pub(crate) fn too_few_songs(&self, count: usize) {
        speech::say(&plural(count as i64, "That playlist has {0} finished song of yours; the model needs at least 6.", "That playlist has {0} finished songs of yours; the model needs at least 6."));
    }

    // ── Lyrics mashup ───────────────────────────────────────────────────

    /// Suno writes one set of lyrics from two, in a form that stays open.
    pub(crate) fn lyrics_mashup(&mut self) {
        let form = ToolForm::new(&self.frame, &t("Lyrics mashup"), &t("Suno writes one set of lyrics from two. Paste or type both, then Mash up; the result appears in the Mashup box."));
        let (left, right) = form.halves();
        let first = left.text("_First lyrics", "", 9);
        let second = right.text("_Second lyrics", "", 9);
        let result = form.text("_Mashup (copy it from here)", "", 9);
        form.show(&t("Mash up"), move || {
            let (a, b) = (first.get_value().trim().to_string(), second.get_value().trim().to_string());
            if a.is_empty() || b.is_empty() {
                return wrong(if a.is_empty() { &first } else { &second }, &t("Put lyrics in both boxes first."));
            }
            with_app(|app| {
                let form = app.box_for_answer(result);
                speech::say(&t("Mashing up the lyrics."));
                app.net.send(Command::Mashup { first: a, second: b, form });
            });
        });
    }

    pub(crate) fn mashup_done(&mut self, text: &str, form: FormId) {
        if let Some(target) = self.form_box(form) {
            target.set_value(&crate::layout::box_lines(text));
            speech::say(&t("The mashup is in the Mashup box."));
        }
    }
}
