//! Making a song, in a window of its own (Ctrl+N), as in Tin Pan 1: it stays open beside the Library, so you
//! can make a song, listen to it, change the style and make another. Escape or Close hides it; the fields keep
//! what you typed until Tin Pan closes. Starting songs, the captcha and following them until they're ready
//! are App methods at the end.

use tinpan_core::clip::SunoClip;
use tinpan_core::create::{self, GenerateRequest, LyricsDraft, Mode, Persona, SunoModel};
use tinpan_core::i18n::{plural, t, tf};
use wxdragon::prelude::*;

use crate::form::{self, Field, wx_label};
use crate::layout::{Sheet, SunoSlider, box_lines};
use crate::net::{Command, FormId};
use crate::tool_form::wrong;
use crate::{App, dialogs, speech, with_app};

/// The Create window's own number among the forms; the others count from 1 (App::box_for_answer).
const CREATE: FormId = 0;

#[derive(Clone, Copy)]
pub struct CreateWindow {
    pub(crate) dialog: Dialog,
    pub(crate) description: TextCtrl,
    midi: TextCtrl,
    title: TextCtrl,
    lyrics: TextCtrl,
    lyrics_obfuscate: Choice,
    topic: TextCtrl,
    cowrite: TextCtrl,
    instrumental: CheckBox,
    mumble: CheckBox,
    style: TextCtrl,
    exclude: TextCtrl,
    weirdness: SunoSlider,
    influence: SunoSlider,
    variety: Choice,
    my_taste: CheckBox,
    taste_lyrics: CheckBox,
    newer_mode: CheckBox,
    length: Choice,
    model: Choice,
    persona: Choice,
    persona_id: TextCtrl,
    voice: Choice,
    max_mode: CheckBox,
    takes: Choice,
    vary_takes: Choice,
    workspace: Choice,
}

// Variety and Song length's lists, shared with the phone apps.
pub use tinpan_core::create::{chosen_length, chosen_variety, length_choices, variety_choices};

pub fn voice_choices() -> Vec<String> {
    vec![t("Any voice"), t("Male vocals"), t("Female vocals")]
}

impl CreateWindow {
    /// What the song is about first, then its words, its sound, and the rest, in groups; Create and Close stay in
    /// sight under them. Whether the song is made from your words or from the description, `create::create_mode` says.
    fn build(parent: &Frame) -> Self {
        let sheet = Sheet::new(parent, &t("Create a song"));
        let (dialog, form) = (sheet.dialog, &sheet.column);
        let run = |job: fn(&mut App)| move || with_app(job);

        let description = form.text("_Description: Suno writes the words from it (leave empty to use your own lyrics)", "", 3);
        let title = form.text("_Title", "", 1);

        let words = form.group("Lyrics");
        let lyrics = words.text("_Lyrics: your own words (leave empty for Suno's)", "", 8);
        let instrumental = words.check("_Instrumental (no singing)", false);
        let mumble = words.check("M_umble: sing sounds instead of words", false);
        let (topic, write) = words.text_and_button("_Generate lyrics about (a topic)", "", "Write l_yrics");
        write.on_click(move |_| with_app(App::write_lyrics));
        let (cowrite, rewrite) = words.text_and_button("What to c_hange in the lyrics (for example: make the chorus rhyme)", "", "Rewrite my lyrics _now");
        rewrite.on_click(move |_| with_app(App::cowrite));
        let more_words = words.row();
        more_words.button("Back to my w_ords", run(App::lyrics_back));
        more_words.button("Lyrics drafts...", run(App::lyrics_drafts));
        let lyrics_obfuscate = words.choice("Lyrics obfuscation", tinpan_core::obfuscate::choices(), 0);

        let sound = form.group("Style");
        let style = sound.text("_Style", "", 1);
        let more_styles = sound.row();
        more_styles.button("Style _boost", run(App::boost_style));
        more_styles.button("Style ideas...", run(App::style_ideas));
        let exclude = sound.text("_Exclude styles", "", 1);
        let (left, right) = sound.halves();
        let weirdness = left.slider("_Weirdness", "Let Suno choose the weirdness", 50);
        let influence = right.slider("Style in_fluence", "Let Suno choose the style influence", 50);
        let variety = sound.choice("Variety (v6 and later)", variety_choices(), 0);
        let my_taste = sound.check("Use my taste (Suno shapes the song by what you make and like)", false);
        let taste_lyrics = sound.check("Use my taste for the lyrics too", false);

        let (left, right) = form.group("Model and voice").halves();
        let model = left.choice("_Model", vec![t("Models haven't loaded yet.")], 0);
        let max_mode = left.check("Ma_x mode (Suno's highest quality)", false);
        let voice = left.choice("_Voice", voice_choices(), 0);
        let persona = right.choice("_Persona", vec![t("No persona")], 0);
        let persona_id = right.text("Or type _a persona ID", "", 1);

        let more = form.group("More options");
        let (left, right) = more.halves();
        let takes = left.choice("Takes", vec![t("1 take (2 songs)"), t("2 takes (4 songs)"), t("3 takes (6 songs)"), t("5 takes (10 songs)")], 0);
        let vary_takes = left.choice("Vary across takes", vec![t("None"), t("Weirdness"), t("Style influence")], 0);
        let length = right.choice("Song length, with your own lyrics (v6 and later)", length_choices(), 0);
        let workspace = right.choice("Workspace", vec![t("My Workspace")], 0);
        let newer_mode = more.check("Suno's newer description mode, as on its Create page (off for the older one)", true);
        let midi = more.text("Melody from a MIDI file, with a description (optional)", "", 1);
        let midi_buttons = more.row();
        midi_buttons.button("Choose a MIDI file fo_r the melody...", run(App::choose_midi));
        midi_buttons.button("No MIDI file", run(App::clear_midi));

        // Create isn't the button Enter presses: songs cost credits, and Enter in a box is easily pressed by mistake.
        let create = Button::builder(&dialog).with_label(&wx_label("_Create")).build();
        create.on_click(move |_| with_app(App::start_create));
        let close = Button::builder(&dialog).with_id(ID_CANCEL).with_label(&t("Close")).build();
        dialog.set_escape_id(ID_CANCEL);
        sheet.fit(&[&create, &close]);
        crate::windows::track_active(&dialog, Some(dialog));
        // Closing only hides it, so what you typed is still there next time.
        close.on_click(move |_| dialog.show(false));
        dialog.on_close(move |event| {
            dialog.show(false);
            event.skip(false);
        });
        // F5 reloads the models and personas here, as on Tin Pan 1's Create tab; F6 goes to the main window.
        let window_handle = dialog.get_handle();
        dialog.on_char_hook(move |event| {
            let WindowEventData::Keyboard(ref key) = event else { return };
            let Some(code) = key.get_key_code() else { return event.skip(true) };
            match (code, key.control_down() || key.alt_down()) {
                (WXK_F1, false) => speech::say_error(&t("Create a song. Describe it and Suno writes the words, or put your own words in the Lyrics box, then set the style and model and press Create. Tab moves between fields. F5 reloads the models. F8 plays or pauses from here. The window stays open until you press Escape.")),
                (WXK_F5, false) => with_app(App::refresh_create_choices),
                (WXK_F6, false) => with_app(|app| app.next_window_from(Some(window_handle), key.shift_down())),
                _ => match crate::commands::playback_key(code, key.control_down(), key.shift_down(), key.alt_down())
                    .or_else(|| crate::commands::main_key(code, key.control_down(), key.shift_down(), key.alt_down()))
                {
                    // The playback keys work here too, so you can listen to what you made, and the main window's
                    // other keys that Tin Pan 1 took here.
                    Some(action) => with_app(|app| app.run_from_button(action)),
                    None => {
                        event.skip(true);
                        return;
                    }
                },
            }
            event.skip(false);
        });
        Self {
            dialog,
            description,
            midi,
            title,
            lyrics,
            lyrics_obfuscate,
            topic,
            cowrite,
            instrumental,
            mumble,
            style,
            exclude,
            weirdness,
            influence,
            variety,
            my_taste,
            taste_lyrics,
            newer_mode,
            length,
            model,
            persona,
            persona_id,
            voice,
            max_mode,
            takes,
            vary_takes,
            workspace,
        }
    }

    fn set_items(choice: &Choice, items: &[String], selected: usize) {
        choice.clear();
        for item in items {
            choice.append(item);
        }
        if !items.is_empty() {
            choice.set_selection(selected.min(items.len() - 1) as u32);
        }
    }
}

/// What each line of the Create window's Model, Persona and Workspace lists stands for, as they were last filled:
/// the plan, your personas and your workspaces can load again while it's open. Persona starts with No persona,
/// which has no id here.
#[derive(Default)]
pub struct CreateChoices {
    models: Vec<SunoModel>,
    personas: Vec<String>,
    workspaces: Vec<String>,
}

impl App {
    /// Ctrl+N: the Create window, opened where it was left.
    pub(crate) fn open_create(&mut self) {
        if !self.signed_in_or_say() {
            return;
        }
        let window = *self.create.get_or_insert_with(|| CreateWindow::build(&self.frame));
        self.fill_create_choices();
        window.dialog.show(true);
        window.dialog.raise();
        // Focus starts on the description, the quickest way to a song, unless you were in lyrics.
        if window.lyrics.get_value().trim().is_empty() {
            window.description.set_focus();
        } else {
            window.lyrics.set_focus();
        }
    }

    pub(crate) fn refresh_create_choices(&mut self) {
        self.net.send(Command::Account { say: None });
        self.net.send(Command::Personas);
        self.net.send(Command::Workspaces { for_filters: false });
        speech::say_quietly(&t("Refreshing."));
    }

    /// The model, persona and workspace lists, from the plan and your personas and workspaces as last loaded. What
    /// you chose stays chosen, wherever it is in the new list; one that's gone goes back to the first line.
    pub(crate) fn fill_create_choices(&mut self) {
        let Some(window) = self.create else { return };
        let old = std::mem::take(&mut self.create_choices);
        let models = self.plan_models();
        let chosen_model = window.model.get_selection().and_then(|i| old.models.get(i as usize));
        let model_at = create::starting_model(&models, chosen_model.map_or(&self.config.current.last_model, |m| &m.external_key));
        let mut model_names: Vec<String> = models.iter().map(SunoModel::display_name).collect();
        if model_names.is_empty() {
            model_names.push(t("Models haven't loaded yet."));
        }
        CreateWindow::set_items(&window.model, &model_names, model_at);

        let (persona_names, personas) = self.persona_items();
        let persona_at = Self::persona_at(&old.personas, &window.persona).and_then(|id| personas.iter().position(|p| *p == id)).map_or(0, |i| i + 1);
        CreateWindow::set_items(&window.persona, &persona_names, persona_at);

        let (workspace_names, workspaces) = self.workspace_items();
        let workspace_at = crate::making::workspace_at(&old.workspaces, &window.workspace).and_then(|id| workspaces.iter().position(|w| *w == id)).unwrap_or(0);
        CreateWindow::set_items(&window.workspace, &workspace_names, workspace_at);
        self.create_choices = CreateChoices { models, personas, workspaces };
    }

    pub(crate) fn personas_loaded(&mut self, personas: Vec<Persona>) {
        self.personas = personas;
        self.fill_create_choices();
    }

    /// Builds the request from the window; None (having said why) when something's off.
    fn build_request(&mut self, window: &CreateWindow, mode: Mode) -> Option<(GenerateRequest, SunoModel)> {
        let Some(model) = window.model.get_selection().and_then(|i| self.create_choices.models.get(i as usize)).cloned() else {
            wrong(&window.model, &t("Models haven't loaded yet. Press F5 to refresh, then try again."));
            return None;
        };
        let simple = mode == Mode::Simple;
        let instrumental = window.instrumental.get_value();
        // With your own lyrics the voice goes as Suno's own setting; a described song takes it as style words.
        let voice_choice = window.voice.get_selection().unwrap_or(0) as usize;
        let mut request = GenerateRequest::new(&model.external_key, mode);
        // Suno sings whatever `prompt` holds, so a description goes in gpt_description_prompt instead, as Suno's
        // own Create form sends it; a description left in prompt comes back as lyrics.
        request.prompt = if simple || instrumental {
            String::new()
        } else {
            crate::tool_form::obfuscated(window.lyrics.get_value().trim(), &window.lyrics_obfuscate)
        };
        request.description = simple.then(|| window.description.get_value().trim().to_string());
        request.title = window.title.get_value().trim().to_string();
        request.tags = create::created_style(&window.style.get_value(), voice_choice, mode, instrumental);
        request.negative_tags = window.exclude.get_value().trim().to_string();
        request.instrumental = instrumental;
        request.vocal_gender = if simple || instrumental { None } else { create::vocal_gender(voice_choice) };
        request.max_mode = window.max_mode.get_value();
        request.weirdness = window.weirdness.value();
        request.style_influence = window.influence.value();
        request.variety = chosen_variety(&model, window.variety.get_selection().unwrap_or(0) as usize);
        request.mumble = !simple && !instrumental && window.mumble.get_value();
        request.use_personalization = window.my_taste.get_value();
        request.personalize_lyrics = request.use_personalization && window.taste_lyrics.get_value();
        request.newer_description = simple && window.newer_mode.get_value();
        // Length goes with your own lyrics, on the models with Variety (v6 and later), as Suno's form offers it.
        request.length = if simple || model.variety_default().is_none() { None } else { chosen_length(window.length.get_selection().unwrap_or(0) as usize) };
        if request.mumble && !model.takes_mumble() {
            wrong(&window.mumble, &t("The model you chose can't mumble. Choose v4.5+ or newer, or untick Mumble."));
            return None;
        }
        let typed = window.persona_id.get_value().trim().to_string();
        request.persona_id = if typed.is_empty() { Self::persona_at(&self.create_choices.personas, &window.persona) } else { Some(typed) };
        request.workspace_id = crate::making::workspace_at(&self.create_choices.workspaces, &window.workspace);
        if let Some(problem) = request.check_lengths(model.limits()) {
            speech::say_error(&problem);
            return None;
        }
        if self.config.current.last_model != model.external_key {
            self.config.current.last_model = model.external_key.clone();
            self.save_settings();
        }
        Some((request, model))
    }

    /// The Create button: from your own lyrics or from the description, as `create::create_mode` tells them apart.
    pub(crate) fn start_create(&mut self) {
        let Some(window) = self.create else { return };
        let has = |b: &TextCtrl| !b.get_value().trim().is_empty();
        let Some(mode) = create::create_mode(has(&window.lyrics), has(&window.description), window.instrumental.get_value(), window.mumble.get_value()) else {
            return wrong(&window.description, &t("Describe the song, or put your own words in the Lyrics box."));
        };
        let midi = window.midi.get_value().trim().to_string();
        if !midi.is_empty() && mode == Mode::Custom {
            return wrong(&window.midi, &t("A MIDI melody goes with a description. Empty the Lyrics box, or choose No MIDI file."));
        }
        self.start_songs(mode, (!midi.is_empty()).then(|| std::path::PathBuf::from(midi)));
    }

    /// Sends the songs: one take, or several with weirdness or style influence moving across them.
    fn start_songs(&mut self, mode: Mode, midi: Option<std::path::PathBuf>) {
        let Some(window) = self.create else { return };
        if !self.signed_in_or_say() {
            return;
        }
        if let Some(path) = midi.as_ref().filter(|p| !p.is_file()) {
            return wrong(&window.midi, &tf("There's no MIDI file at {0}.", &[&path.display()]));
        }
        let Some((request, model)) = self.build_request(&window, mode) else { return };
        let chosen = |choice: &Choice| choice.get_selection().unwrap_or(0) as usize;
        let takes = match request.takes(chosen(&window.takes), chosen(&window.vary_takes), &model) {
            Ok(takes) => takes,
            Err(problem) => return wrong(&window.vary_takes, &problem),
        };
        let count = takes.len() as i64;
        speech::say(&match count {
            1 if midi.is_some() => t("Sending the MIDI file and the song to Suno."),
            1 => t("Sending to Suno."),
            _ => tf("Starting {0} ({1}).", &[&plural(count, "{0} take", "{0} takes"), &plural(count * 2, "{0} song", "{0} songs")]),
        });
        let takes_voice = model.takes_voice_personas();
        for take in takes {
            self.net.send(match &midi {
                Some(path) => Command::GenerateWithMidi { request: Box::new(take), midi: path.clone(), model_takes_voice: takes_voice },
                None => Command::Generate { request: Box::new(take), model_takes_voice: takes_voice, job: false },
            });
        }
    }

    /// Choose a MIDI file for the melody: a .mid file Suno follows, with a description.
    pub(crate) fn choose_midi(&mut self) {
        let Some(window) = self.create else { return };
        let wildcard = format!("{} (*.mid;*.midi)|*.mid;*.midi", t("MIDI files"));
        let picker = FileDialog::builder(&window.dialog).with_message(&t("Choose a MIDI file for the melody")).with_wildcard(&wildcard).with_style(FileDialogStyle::Open | FileDialogStyle::FileMustExist).build();
        if picker.show_modal() == ID_OK
            && let Some(path) = picker.get_path()
        {
            window.midi.set_value(&path);
            speech::say(&t("The MIDI file is chosen. Describe the song, then Create."));
            window.description.set_focus();
        }
    }

    pub(crate) fn clear_midi(&mut self) {
        let Some(window) = self.create else { return };
        window.midi.set_value("");
        speech::say(&t("No MIDI file."));
    }

    pub(crate) fn write_lyrics(&mut self) {
        let Some(window) = self.create else { return };
        let topic = window.topic.get_value().trim().to_string();
        if topic.is_empty() {
            return wrong(&window.topic, &t("Type a topic first."));
        }
        speech::say(&t("Writing lyrics."));
        self.net.send(Command::WriteLyrics { topic, form: CREATE });
    }

    /// New words go straight into the Lyrics box; Back to my words puts back what was there.
    fn replace_lyrics(&mut self, window: &CreateWindow, text: &str) {
        let before = window.lyrics.get_value();
        if !before.trim().is_empty() {
            self.create_words_before = Some(before);
        }
        window.lyrics.set_value(&box_lines(text));
    }

    pub(crate) fn lyrics_written(&mut self, title: Option<String>, text: String) {
        let Some(window) = self.create else { return };
        self.replace_lyrics(&window, &text);
        if window.title.get_value().trim().is_empty()
            && let Some(title) = title.filter(|t| !t.trim().is_empty())
        {
            window.title.set_value(&title);
        }
        speech::say(&t("New lyrics are in the Lyrics box. Back to my words undoes it."));
    }

    /// Back to my words: the Lyrics box as it was before the last Write lyrics or Rewrite.
    pub(crate) fn lyrics_back(&mut self) {
        let Some(window) = self.create else { return };
        match self.create_words_before.take() {
            Some(words) => {
                window.lyrics.set_value(&words);
                speech::say(&t("Your words are back in the Lyrics box."));
            }
            None => speech::say_error(&t("There are no earlier words to go back to.")),
        }
    }
}

impl App {
    pub(crate) fn boost_style(&mut self) {
        let Some(window) = self.shown_create() else { return };
        let style = window.style.get_value().trim().to_string();
        if style.is_empty() {
            return wrong(&window.style, &t("Type a style first, even a word or two."));
        }
        let instrumental = window.instrumental.get_value();
        let lyrics = (!instrumental).then(|| window.lyrics.get_value()).filter(|l| !l.trim().is_empty());
        speech::say(&t("Boosting the style."));
        self.net.send(Command::BoostStyle { style, lyrics, instrumental, form: CREATE });
    }

    /// The Style box a boost or an idea goes into: the Create window's, or the form's that asked.
    fn style_box(&mut self, form: FormId) -> Option<TextCtrl> {
        if form == CREATE { self.create.map(|w| w.style) } else { self.form_box(form) }
    }

    pub(crate) fn style_boosted(&mut self, style: String, form: FormId) {
        let Some(target) = self.style_box(form) else { return };
        target.set_value(&style);
        speech::say(&tf("Style boosted: {0}", &[&style]));
    }

    pub(crate) fn style_ideas(&mut self) {
        self.net.send(Command::StyleIdeas { form: CREATE });
    }

    /// Style ideas from Suno; the one chosen goes in the Style box.
    pub(crate) fn style_ideas_loaded(&mut self, ideas: Vec<String>, form: FormId) {
        let Some(target) = self.style_box(form) else { return };
        if ideas.is_empty() {
            speech::say(&t("Suno has no style ideas right now."));
            return;
        }
        let (title, label, ok_text) = (t("Style ideas"), t("Styles"), t("Use this style"));
        let chosen = match self.create.filter(|_| form == CREATE) {
            Some(window) => dialogs::pick(&window.dialog, &title, &label, &ok_text, &ideas),
            None => dialogs::pick(&self.frame, &title, &label, &ok_text, &ideas),
        };
        if let Some(i) = chosen {
            target.set_value(&ideas[i]);
            speech::say(&tf("Style: {0}", &[&ideas[i]]));
        }
        target.set_focus();
    }

    /// Change my lyrics: Suno changes the Lyrics the way you ask; the result replaces them.
    pub(crate) fn cowrite(&mut self) {
        let Some(window) = self.shown_create() else { return };
        let lyrics = window.lyrics.get_value();
        if lyrics.trim().is_empty() {
            return wrong(&window.lyrics, &t("Put lyrics in the Lyrics box first. Write lyrics makes some from a topic."));
        }
        let instruction = window.cowrite.get_value().trim().to_string();
        if instruction.is_empty() {
            return wrong(&window.cowrite, &t("Say what to change, for example: make the chorus rhyme."));
        }
        speech::say(&t("Rewriting the lyrics."));
        self.net.send(Command::Cowrite { lyrics, instruction, title: window.title.get_value(), style: window.style.get_value(), form: CREATE });
    }

    /// Changed lyrics: into the Lyrics box of the Cover form that asked, or of the Create window.
    pub(crate) fn cowritten(&mut self, text: String, form: FormId) {
        if form != CREATE {
            if let Some(lyrics) = self.form_box(form) {
                lyrics.set_value(&box_lines(&text));
                speech::say(&t("New lyrics are in the Lyrics box. Back to the original words undoes it."));
            }
            return;
        }
        let Some(window) = self.create else { return };
        self.replace_lyrics(&window, &text);
        speech::say(&t("New lyrics are in the Lyrics box. Back to my words undoes it."));
    }

    pub(crate) fn lyrics_drafts(&mut self) {
        self.net.send(Command::LyricsDrafts { form: CREATE });
    }

    /// Drafts from Suno's lyrics editor. The first line saves the Lyrics box as a new draft; choosing a draft offers
    /// putting it in the Lyrics box, saving the Lyrics box into it, renaming and deleting. Escape there goes back to
    /// the list of drafts.
    pub(crate) fn lyrics_drafts_loaded(&mut self, drafts: Vec<LyricsDraft>) {
        let Some(window) = self.create else { return };
        let mut lines = vec![t("Save the Lyrics box as a new draft...")];
        lines.extend(drafts.iter().map(LyricsDraft::spoken_text));
        let label = if drafts.is_empty() { t("You have no drafts on Suno yet.") } else { plural(drafts.len() as i64, "{0} draft", "{0} drafts") };
        while let Some(chosen) = dialogs::pick(&window.dialog, &t("Lyrics drafts"), &label, &t("Choose"), &lines) {
            let Some(draft) = chosen.checked_sub(1).and_then(|i| drafts.get(i)) else { return self.new_lyrics_draft(&window) };
            if self.lyrics_draft_actions(&window, draft.clone()) {
                return;
            }
        }
    }

    /// What can be done with a draft, and doing it; false when nothing was chosen.
    fn lyrics_draft_actions(&mut self, window: &CreateWindow, draft: LyricsDraft) -> bool {
        let actions = [t("Put it in the Lyrics box"), t("Save the Lyrics box into it"), t("Rename..."), t("Delete...")];
        match dialogs::pick(&window.dialog, &draft.spoken_text(), &t("What to do with it"), &t("Choose"), &actions) {
            Some(0) => self.net.send(Command::DraftText { draft, form: CREATE }),
            Some(1) => {
                if !self.lyrics_to_save(window) || !dialogs::confirm(&window.dialog, &tf("Replace the words in the draft {0} with the Lyrics box?", &[&draft.name()]), &t("Lyrics drafts")) {
                    return false;
                }
                self.net.send(Command::SaveDraft { draft, lyrics: window.lyrics.get_value() });
            }
            Some(2) => {
                let fields = vec![Field::line("_Name", &draft.title, 200)];
                let named = form::needs(0, t("Give the draft a name."));
                let Some(fields) = form::show(&window.dialog, &tf("Rename {0}", &[&draft.name()]), "", &t("Rename"), fields, named) else { return false };
                self.net.send(Command::RenameDraft { draft, title: fields[0].text() });
            }
            Some(3) => {
                if !dialogs::confirm(&window.dialog, &tf("Delete the draft {0} from Suno? This can't be undone.", &[&draft.name()]), &t("Delete draft")) {
                    return false;
                }
                self.net.send(Command::DeleteDraft { draft });
            }
            _ => return false,
        }
        true
    }

    fn lyrics_to_save(&self, window: &CreateWindow) -> bool {
        if window.lyrics.get_value().trim().is_empty() {
            speech::say_error(&t("The Lyrics box is empty, so there's nothing to save."));
            return false;
        }
        true
    }

    fn new_lyrics_draft(&mut self, window: &CreateWindow) {
        if !self.lyrics_to_save(window) {
            return;
        }
        let fields = vec![Field::line("_Draft name", window.title.get_value().trim(), 200)];
        if let Some(fields) = form::show(&window.dialog, &t("Save as a new draft"), &t("Saves the Lyrics box to Suno as a lyrics draft."), &t("Save"), fields, form::fine) {
            self.net.send(Command::NewDraft { title: fields[0].text(), lyrics: window.lyrics.get_value() });
        }
    }

    /// Song menu, Make from it, Reuse prompt: the Create window, filled with the song's title, lyrics or
    /// description, style, styles to leave out, instrumental, sliders, persona and model where it has them, as
    /// Suno's own Reuse prompt does. Nothing is made until you start it, so you can change anything first.
    pub(crate) fn reuse_prompt(&mut self) {
        self.with_song(|app, song| {
            app.open_create();
            let Some(window) = app.create else { return };
            let typed = [window.description.get_value(), window.lyrics.get_value(), window.style.get_value()];
            if typed.iter().any(|v| !v.trim().is_empty())
                && !dialogs::confirm(&window.dialog, &t("Replace what's in the Create window with this song's prompt?"), &t("Reuse prompt"))
            {
                return;
            }
            app.fill_from_song(&window, &song);
        });
    }

    fn fill_from_song(&mut self, window: &CreateWindow, song: &SunoClip) {
        let meta = song.metadata.clone().unwrap_or_default();
        let text = |v: &Option<String>| v.as_deref().map(str::trim).unwrap_or("").to_string();
        let description = text(&meta.gpt_description_prompt);
        window.description.set_value(&description);
        window.lyrics.set_value(&text(&meta.prompt));
        window.title.set_value(song.own_title());
        window.style.set_value(&text(&meta.tags));
        window.exclude.set_value(&text(&meta.negative_tags));
        window.instrumental.set_value(meta.make_instrumental == Some(true));
        window.mumble.set_value(meta.is_mumble == Some(true));
        window.variety.set_selection(meta.variety().map_or(0, |v| u32::from(v) + 1));
        window.length.set_selection(create::length_position(meta.gen_duration) as u32);
        // A slider the song doesn't say goes back to Let Suno choose.
        let [weirdness, influence, _] = meta.sliders();
        window.weirdness.show(weirdness);
        window.influence.show(influence);
        // The persona list starts with No persona, so a persona's place is one more than its index. A persona ID
        // typed before would go first, so it's cleared.
        let persona = text(&meta.persona_id);
        let persona_at = self.create_choices.personas.iter().position(|id| *id == persona).map_or(0, |i| i + 1);
        window.persona.set_selection(persona_at as u32);
        window.persona_id.set_value("");
        // The song's model, when it's one your plan offers; otherwise the window keeps its own.
        let model = song.model_name.as_deref().map(str::trim).unwrap_or("").to_lowercase();
        if let Some(at) = self.create_choices.models.iter().position(|m| !model.is_empty() && (m.external_key.to_lowercase() == model || m.name.trim().to_lowercase() == model)) {
            window.model.set_selection(at as u32);
        }
        if description.is_empty() {
            window.lyrics.set_focus();
        } else {
            window.description.set_focus();
        }
        speech::say(&tf("The prompt of {0} is in the Create window.", &[&song.display_title()]));
    }

    pub(crate) fn draft_text_loaded(&mut self, draft: LyricsDraft, text: Option<String>) {
        let Some(window) = self.create else { return };
        let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
            speech::say(&t("That draft has no lyrics yet."));
            return;
        };
        if !window.lyrics.get_value().trim().is_empty() && !dialogs::confirm(&window.dialog, &t("Replace the lyrics in the Lyrics box?"), &t("Lyrics drafts")) {
            return;
        }
        window.lyrics.set_value(&text);
        if window.title.get_value().trim().is_empty() && !draft.title.trim().is_empty() {
            window.title.set_value(draft.title.trim());
        }
        window.lyrics.set_focus();
        speech::say(&tf("Lyrics from {0} are in the Lyrics box.", &[&draft.spoken_text()]));
    }
}
