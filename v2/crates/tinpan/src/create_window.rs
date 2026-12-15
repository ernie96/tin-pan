//! Making a song, in a window of its own (Ctrl+N), as in Tin Pan 1: it stays open beside the Library, so you
//! can make a song, listen to it, change the style and make another. Escape or Close hides it; the fields keep
//! what you typed until Tin Pan closes. Starting songs, the captcha and following them until they're ready
//! are App methods at the end.

use tinpan_core::clip::SunoClip;
use tinpan_core::create::{self, GenerateRequest, LyricsDraft, Mode, Persona, SunoModel};
use tinpan_core::i18n::{plural, t, tf};
use wxdragon::prelude::*;

use crate::form::wx_label;
use crate::net::Command;
use crate::{App, dialogs, form, speech, with_app};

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
    weirdness: Slider,
    suno_weirdness: CheckBox,
    influence: Slider,
    suno_influence: CheckBox,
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

/// A 0 to 100 slider and, after it, "Let Suno choose", ticked to start. Moving the slider unticks it, so the
/// number is sent; ticking it again leaves the choice to Suno. The screen reader says the slider's number.
fn slider(parent: &ScrolledWindow, sizer: &BoxSizer, label: &str, suno_chooses: &str) -> (Slider, CheckBox) {
    let label = StaticText::builder(parent).with_label(&wx_label(label)).build();
    sizer.add(&label, 0, SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, 10);
    let slider = Slider::builder(parent).with_value(50).with_min_value(0).with_max_value(100).with_size(Size::new(300, -1)).build();
    let let_suno = CheckBox::builder(parent).with_label(&t(suno_chooses)).build();
    let_suno.set_value(true);
    slider.on_slider(move |_| let_suno.set_value(false));
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    row.add(&slider, 0, SizerFlag::AlignCenterVertical, 0);
    row.add(&let_suno, 0, SizerFlag::AlignCenterVertical | SizerFlag::Left, 12);
    sizer.add_sizer(&row, 0, SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, 6);
    (slider, let_suno)
}

/// Two buttons side by side.
fn buttons(parent: &ScrolledWindow, sizer: &BoxSizer, first: (&str, fn(&mut App)), second: (&str, fn(&mut App))) {
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    for (label, run) in [first, second] {
        let button = Button::builder(parent).with_label(&wx_label(label)).build();
        button.on_click(move |_| with_app(run));
        row.add(&button, 0, SizerFlag::Right, 10);
    }
    sizer.add_sizer(&row, 0, SizerFlag::Left | SizerFlag::Top, 6);
}

/// A label and its box; NVDA names the box after the label made just before it.
fn text_box(parent: &ScrolledWindow, sizer: &BoxSizer, label: &str, lines: i32, read_only: bool) -> TextCtrl {
    let label = StaticText::builder(parent).with_label(&wx_label(label)).build();
    sizer.add(&label, 0, SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, 10);
    let mut style = if lines > 1 { TextCtrlStyle::MultiLine } else { TextCtrlStyle::Default };
    if read_only {
        style |= TextCtrlStyle::ReadOnly;
    }
    let text = TextCtrl::builder(parent).with_style(style).with_size(Size::new(-1, if lines > 1 { 22 * lines } else { -1 })).build();
    sizer.add(&text, 0, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, 6);
    text
}

fn choice(parent: &ScrolledWindow, sizer: &BoxSizer, label: &str, items: Vec<String>) -> Choice {
    let label = StaticText::builder(parent).with_label(&wx_label(label)).build();
    sizer.add(&label, 0, SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, 10);
    let choice = Choice::builder(parent).with_choices(items).build();
    choice.set_selection(0);
    sizer.add(&choice, 0, SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, 6);
    choice
}

fn check(parent: &ScrolledWindow, sizer: &BoxSizer, label: &str) -> CheckBox {
    let check = CheckBox::builder(parent).with_label(&wx_label(label)).build();
    sizer.add(&check, 0, SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, 10);
    check
}

fn button(parent: &ScrolledWindow, sizer: &BoxSizer, label: &str, run: impl Fn(&mut App) + 'static) {
    let button = Button::builder(parent).with_label(&wx_label(label)).build();
    button.on_click(move |_| with_app(|app| run(app)));
    sizer.add(&button, 0, SizerFlag::Left | SizerFlag::Top, 6);
}

/// Song length's list: Let Suno choose, then 0:10 to 6:00 in steps of 5 seconds, as Suno's form offers it.
pub fn length_choices() -> Vec<String> {
    let mut items = vec![t("Let Suno choose")];
    items.extend((10..=360).step_by(5).map(|s| format!("{}:{:02}", s / 60, s % 60)));
    items
}

/// The length chosen, in seconds; None for Let Suno choose.
pub(crate) fn chosen_length(selection: usize) -> Option<u32> {
    selection.checked_sub(1).map(|i| 10 + 5 * i as u32)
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

pub fn voice_choices() -> Vec<String> {
    vec![t("Any voice"), t("Male vocals"), t("Female vocals")]
}

impl CreateWindow {
    /// One form, top to bottom like Cover's: what the song says, how it sounds, the model and the rest, then
    /// Create. A description with the Lyrics box empty lets Suno write the words; words in the Lyrics box (or
    /// Instrumental or Mumble ticked) make the song from them.
    fn build(parent: &Frame) -> Self {
        let dialog = Dialog::builder(parent, &t("Create a song")).with_style(DialogStyle::DefaultDialogStyle | DialogStyle::ResizeBorder).with_size(720, 760).build();
        let panel = ScrolledWindow::builder(&dialog).build();
        panel.set_scroll_rate(0, 20);
        let s = BoxSizer::builder(Orientation::Vertical).build();

        let description = text_box(&panel, &s, "_Description: Suno writes the words from it (leave empty to use your own lyrics)", 2, false);
        let midi = text_box(&panel, &s, "Melody from a MIDI file, with a description (optional)", 1, false);
        buttons(&panel, &s, ("Choose a MIDI file fo_r the melody...", App::choose_midi), ("No MIDI file", App::clear_midi));
        let title = text_box(&panel, &s, "_Title", 1, false);
        let lyrics = text_box(&panel, &s, "_Lyrics: your own words (leave empty for Suno's)", 8, false);
        let lyrics_obfuscate = choice(&panel, &s, "Lyrics obfuscation", tinpan_core::obfuscate::choices());
        let topic = text_box(&panel, &s, "_Generate lyrics about (a topic)", 1, false);
        buttons(&panel, &s, ("Write l_yrics", App::write_lyrics), ("Lyrics drafts...", App::lyrics_drafts));
        let cowrite = text_box(&panel, &s, "What to c_hange in the lyrics (for example: make the chorus rhyme)", 1, false);
        buttons(&panel, &s, ("Rewrite my lyrics _now", App::cowrite), ("Back to my w_ords", App::lyrics_back));
        let instrumental = check(&panel, &s, "_Instrumental (no singing)");
        let mumble = check(&panel, &s, "M_umble: sing sounds instead of words");
        let style = text_box(&panel, &s, "_Style", 1, false);
        buttons(&panel, &s, ("Style _boost", App::boost_style), ("Style ideas...", App::style_ideas));
        let exclude = text_box(&panel, &s, "_Exclude styles", 1, false);
        let (weirdness, suno_weirdness) = slider(&panel, &s, "_Weirdness", "Let Suno choose the weirdness");
        let (influence, suno_influence) = slider(&panel, &s, "Style in_fluence", "Let Suno choose the style influence");
        let variety = choice(&panel, &s, "Variety (v6 and later)", variety_choices());
        let my_taste = check(&panel, &s, "Use my taste (Suno shapes the song by what you make and like)");
        let taste_lyrics = check(&panel, &s, "Use my taste for the lyrics too");
        let newer_mode = check(&panel, &s, "Suno's newer description mode, as on its Create page (off for the older one)");
        newer_mode.set_value(true);
        let length = choice(&panel, &s, "Song length, with your own lyrics (v6 and later)", length_choices());
        let model = choice(&panel, &s, "_Model", vec![t("Models haven't loaded yet.")]);
        let persona = choice(&panel, &s, "_Persona", vec![t("No persona")]);
        let persona_id = text_box(&panel, &s, "Or type _a persona ID", 1, false);
        let voice = choice(&panel, &s, "_Voice", voice_choices());
        let max_mode = check(&panel, &s, "Ma_x mode (Suno's highest quality)");
        let takes = choice(&panel, &s, "Takes", vec![
            t("1 take (2 songs)"),
            t("2 takes (4 songs)"),
            t("3 takes (6 songs)"),
            t("5 takes (10 songs)"),
        ]);
        let vary_takes = choice(&panel, &s, "Vary across takes", vec![
            t("None"),
            t("Weirdness"),
            t("Style influence"),
        ]);
        let workspace = choice(&panel, &s, "Workspace", vec![t("My Workspace")]);
        button(&panel, &s, "_Create", App::start_create);
        panel.set_sizer(s, true);

        let close = Button::builder(&dialog).with_id(ID_CANCEL).with_label(&t("Close")).build();
        let outer = BoxSizer::builder(Orientation::Vertical).build();
        outer.add(&panel, 1, SizerFlag::Expand, 0);
        outer.add(&close, 0, SizerFlag::AlignRight | SizerFlag::All, 10);
        dialog.set_sizer(outer, true);
        dialog.set_escape_id(ID_CANCEL);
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
                (WXK_F1, false) => speech::say(&t("Create a song. Describe it and Suno writes the words, or put your own words in the Lyrics box, then set the style and model and press Create. Tab moves between fields. F5 reloads the models. F8 plays or pauses from here. The window stays open until you press Escape.")),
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
            suno_weirdness,
            influence,
            suno_influence,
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
        choice.set_selection(selected.min(items.len().saturating_sub(1)) as u32);
    }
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

    /// The model and persona lists, from the plan and your personas as last loaded; the choices stay where they were.
    pub(crate) fn fill_create_choices(&mut self) {
        let Some(window) = self.create else { return };
        let models = self.plan_models();
        if !models.is_empty() {
            let keep = window.model.get_selection().and_then(|i| models.get(i as usize)).map(|m| m.external_key.clone());
            let names: Vec<String> = models.iter().map(SunoModel::display_name).collect();
            let at = create::starting_model(&models, keep.as_deref().unwrap_or(&self.config.current.last_model));
            CreateWindow::set_items(&window.model, &names, at);
        }
        let keep = window.persona.get_selection().unwrap_or(0) as usize;
        CreateWindow::set_items(&window.persona, &self.persona_items().0, keep);
        // The workspace stays the one you chose, by id, when the list loads again.
        let (names, ids) = self.workspace_items();
        let chosen = self.chosen_workspace.as_deref().and_then(|id| ids.iter().position(|i| i == id)).unwrap_or(0);
        CreateWindow::set_items(&window.workspace, &names, chosen);
    }

    /// Notes the Create window's workspace before the list loads again, so the refill keeps it.
    pub(crate) fn remember_create_workspace(&mut self) {
        let Some(window) = self.create else { return };
        let (_, ids) = self.workspace_items();
        self.chosen_workspace = crate::making::workspace_at(&ids, &window.workspace);
    }

    pub(crate) fn personas_loaded(&mut self, personas: Vec<Persona>) {
        self.personas = personas;
        self.fill_create_choices();
    }

    /// Builds the request from the window; None (having said why) when something's off.
    fn build_request(&mut self, window: &CreateWindow, mode: Mode) -> Option<(GenerateRequest, Option<bool>)> {
        let models = self.plan_models();
        let Some(model) = window.model.get_selection().and_then(|i| models.get(i as usize)).cloned() else {
            speech::say(&t("Models haven't loaded yet. Press F5 to refresh, then try again."));
            return None;
        };
        let weirdness = crate::tool_form::percent(&window.weirdness, &window.suno_weirdness);
        let influence = crate::tool_form::percent(&window.influence, &window.suno_influence);
        let simple = mode == Mode::Simple;
        let instrumental = window.instrumental.get_value();
        // With your own lyrics the voice goes as Suno's own setting; a described song takes it as style words.
        let voice_choice = window.voice.get_selection().unwrap_or(0) as usize;
        let voice = if simple { create::voice_tag(voice_choice) } else { "" };
        let tags = [window.style.get_value().trim().to_string(), voice.to_string()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
        let mut request = GenerateRequest::new(&model.external_key, mode);
        // Suno sings whatever `prompt` holds, so a description goes in gpt_description_prompt instead, as Suno's
        // own Create form sends it; a description left in prompt comes back as lyrics.
        request.prompt = if simple || instrumental {
            String::new()
        } else {
            crate::tool_form::obfuscated(window.lyrics.get_value().trim(), &window.lyrics_obfuscate)
        };
        request.description = simple.then(|| window.description.get_value().trim().to_string());
        request.title = if simple { String::new() } else { window.title.get_value().trim().to_string() };
        request.tags = tags;
        request.negative_tags = window.exclude.get_value().trim().to_string();
        request.instrumental = instrumental;
        request.vocal_gender = if simple || instrumental { None } else { create::vocal_gender(voice_choice) };
        request.max_mode = window.max_mode.get_value();
        request.weirdness = weirdness;
        request.style_influence = influence;
        request.variety = chosen_variety(&model, window.variety.get_selection().unwrap_or(0) as usize);
        request.mumble = !simple && !instrumental && window.mumble.get_value();
        request.use_personalization = window.my_taste.get_value();
        request.personalize_lyrics = request.use_personalization && window.taste_lyrics.get_value();
        request.newer_description = simple && window.newer_mode.get_value();
        // Length goes with your own lyrics, on the models with Variety (v6 and later), as Suno's form offers it.
        request.length = if simple || model.variety_default().is_none() { None } else { chosen_length(window.length.get_selection().unwrap_or(0) as usize) };
        if request.mumble && !model.takes_mumble() {
            speech::say(&t("The model you chose can't mumble. Choose v4.5+ or newer, or untick Mumble."));
            return None;
        }
        let typed = window.persona_id.get_value().trim().to_string();
        let chosen = window.persona.get_selection().and_then(|i| (i as usize).checked_sub(1)).and_then(|i| self.personas.get(i)).map(|p| p.id.clone());
        request.persona_id = if typed.is_empty() { chosen } else { Some(typed) };
        let (_, workspace_ids) = self.workspace_items();
        request.workspace_id = crate::making::workspace_at(&workspace_ids, &window.workspace);
        self.chosen_workspace = request.workspace_id.clone();
        if let Some(problem) = request.check_lengths(model.limits()) {
            speech::say(&problem);
            return None;
        }
        if self.config.current.last_model != model.external_key {
            self.config.current.last_model = model.external_key.clone();
            self.save_settings();
        }
        Some((request, model.takes_voice_personas()))
    }

    /// The Create button: your own lyrics when the Lyrics box has words (or Instrumental or Mumble is ticked
    /// with no description), otherwise the description, which Suno writes the words from.
    pub(crate) fn start_create(&mut self) {
        let Some(window) = self.create else { return };
        let has = |b: &TextCtrl| !b.get_value().trim().is_empty();
        let (words, described) = (has(&window.lyrics), has(&window.description));
        let mode = if words || window.mumble.get_value() || (!described && window.instrumental.get_value()) {
            Mode::Custom
        } else if described {
            Mode::Simple
        } else {
            speech::say(&t("Describe the song, or put your own words in the Lyrics box."));
            window.description.set_focus();
            return;
        };
        let midi = window.midi.get_value().trim().to_string();
        if !midi.is_empty() && mode == Mode::Custom {
            speech::say(&t("A MIDI melody goes with a description. Empty the Lyrics box, or choose No MIDI file."));
            return;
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
            speech::say(&tf("There's no MIDI file at {0}.", &[&path.display()]));
            window.midi.set_focus();
            return;
        }
        let Some((request, takes_voice)) = self.build_request(&window, mode) else { return };
        let takes_count = match window.takes.get_selection().unwrap_or(0) {
            1 => 2,
            2 => 3,
            3 => 5,
            _ => 1,
        };
        let vary = window.vary_takes.get_selection().unwrap_or(0);
        let send = |app: &mut App, req: GenerateRequest| match &midi {
            Some(path) => app.net.send(Command::GenerateWithMidi { request: Box::new(req), midi: path.clone(), model_takes_voice: takes_voice }),
            None => app.net.send(Command::Generate { request: Box::new(req), model_takes_voice: takes_voice, job: false }),
        };
        if takes_count > 1 {
            speech::say(&tf("Starting {0} ({1}).", &[&plural(takes_count as i64, "{0} take", "{0} takes"), &plural(takes_count as i64 * 2, "{0} song", "{0} songs")]));
            for i in 0..takes_count {
                let mut req = request.clone();
                let step = i as f64 / (takes_count - 1) as f64;
                let val = (15.0 + step * 70.0).round();
                if vary == 1 {
                    req.weirdness = Some(val);
                } else if vary == 2 {
                    req.style_influence = Some(val);
                }
                send(self, req);
            }
        } else {
            speech::say(&if midi.is_some() { t("Sending the MIDI file and the song to Suno.") } else { t("Sending to Suno.") });
            send(self, request);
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
            speech::say(&t("Type a topic first."));
            window.topic.set_focus();
            return;
        }
        speech::say(&t("Writing lyrics."));
        self.net.send(Command::WriteLyrics { topic });
    }

    /// New words go straight into the Lyrics box; Back to my words puts back what was there.
    fn replace_lyrics(&mut self, window: &CreateWindow, text: &str) {
        let before = window.lyrics.get_value();
        if !before.trim().is_empty() {
            self.create_words_before = Some(before);
        }
        window.lyrics.set_value(&text.replace("\r\n", "\n").replace('\n', "\r\n"));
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
            None => speech::say(&t("There are no earlier words to go back to.")),
        }
    }
}

impl App {
    pub(crate) fn boost_style(&mut self) {
        let Some(window) = self.shown_create() else { return };
        let style = window.style.get_value().trim().to_string();
        if style.is_empty() {
            speech::say(&t("Type a style first, even a word or two."));
            window.style.set_focus();
            return;
        }
        let instrumental = window.instrumental.get_value();
        let lyrics = (!instrumental).then(|| window.lyrics.get_value()).filter(|l| !l.trim().is_empty());
        speech::say(&t("Boosting the style."));
        self.net.send(Command::BoostStyle { style, lyrics, instrumental, to_form: false });
    }

    /// The Style box a boost or an idea goes into: the open form's, or the Create window's.
    fn style_box(&self, to_form: bool) -> Option<TextCtrl> {
        if to_form { self.form_box() } else { self.create.map(|w| w.style) }
    }

    pub(crate) fn style_boosted(&mut self, style: String, to_form: bool) {
        let Some(target) = self.style_box(to_form) else { return };
        target.set_value(&style);
        speech::say(&tf("Style boosted: {0}", &[&style]));
    }

    pub(crate) fn style_ideas(&mut self) {
        self.net.send(Command::StyleIdeas { to_form: false });
    }

    /// Style ideas from Suno; Enter puts one in the Style box.
    pub(crate) fn style_ideas_loaded(&mut self, ideas: Vec<String>, to_form: bool) {
        let Some(target) = self.style_box(to_form) else { return };
        if ideas.is_empty() {
            speech::say(&t("Suno has no style ideas right now."));
            return;
        }
        if let Some(i) = dialogs::pick(&self.frame, &t("Style ideas. Enter puts one in the Style box."), &ideas) {
            target.set_value(&ideas[i]);
            speech::say(&tf("Style: {0}", &[&ideas[i]]));
        }
        target.set_focus();
    }

    /// Change my lyrics: Suno changes the Lyrics the way you ask; the result lands in Generated lyrics.
    pub(crate) fn cowrite(&mut self) {
        let Some(window) = self.shown_create() else { return };
        let lyrics = window.lyrics.get_value();
        if lyrics.trim().is_empty() {
            speech::say(&t("Put lyrics in the Lyrics box first. Write lyrics makes some from a topic."));
            window.lyrics.set_focus();
            return;
        }
        let instruction = window.cowrite.get_value().trim().to_string();
        if instruction.is_empty() {
            speech::say(&t("Say what to change, for example: make the chorus rhyme."));
            window.cowrite.set_focus();
            return;
        }
        speech::say(&t("Rewriting the lyrics."));
        self.net.send(Command::Cowrite { lyrics, instruction, title: window.title.get_value(), style: window.style.get_value(), to_form: false });
    }

    /// Changed lyrics: into the Cover form's Lyrics box when it asked, otherwise into Generated lyrics.
    pub(crate) fn cowritten(&mut self, text: String, to_form: bool) {
        if to_form {
            if let Some(lyrics) = self.form_box() {
                lyrics.set_value(&text.replace('\n', "\r\n"));
                speech::say(&t("New lyrics are in the Lyrics box. Back to the original words undoes it."));
            }
            return;
        }
        let Some(window) = self.create else { return };
        self.replace_lyrics(&window, &text);
        speech::say(&t("New lyrics are in the Lyrics box. Back to my words undoes it."));
    }

    pub(crate) fn lyrics_drafts(&mut self) {
        self.net.send(Command::LyricsDrafts);
    }

    /// Drafts from Suno's lyrics editor. The first line saves the Lyrics box as a new draft; Enter on a draft
    /// offers putting it in the Lyrics box, saving the Lyrics box into it, renaming and deleting.
    pub(crate) fn lyrics_drafts_loaded(&mut self, drafts: Vec<LyricsDraft>) {
        let Some(window) = self.create else { return };
        let mut lines = vec![t("Save the Lyrics box as a new draft...")];
        lines.extend(drafts.iter().map(LyricsDraft::spoken_text));
        let title = if drafts.is_empty() {
            t("Lyrics drafts. You have none on Suno yet.")
        } else {
            plural(drafts.len() as i64, "Lyrics drafts. {0} draft; Enter on one for what to do with it.", "Lyrics drafts. {0} drafts; Enter on one for what to do with it.")
        };
        let Some(chosen) = dialogs::pick(&window.dialog, &title, &lines) else { return };
        let Some(draft) = chosen.checked_sub(1).and_then(|i| drafts.get(i)).cloned() else {
            self.new_lyrics_draft(&window);
            return;
        };
        let actions = [t("Put it in the Lyrics box"), t("Save the Lyrics box into it"), t("Rename..."), t("Delete...")];
        match dialogs::pick(&window.dialog, &draft.spoken_text(), &actions) {
            Some(0) => self.net.send(Command::DraftText { draft }),
            Some(1)
                if self.lyrics_to_save(&window)
                    && dialogs::confirm(&window.dialog, &tf("Replace the words in the draft {0} with the Lyrics box?", &[&draft.name()]), &t("Lyrics drafts")) =>
            {
                self.net.send(Command::SaveDraft { draft, lyrics: window.lyrics.get_value() });
            }
            Some(2) => {
                let mut fields = [form::Field { label: "_Name", value: form::Value::Text { value: draft.title.clone(), multiline: false, max_len: 200 } }];
                if form::show(&window.dialog, &tf("Rename {0}", &[&draft.name()]), "", &t("Rename"), &mut fields) && !fields[0].text().is_empty() {
                    self.net.send(Command::RenameDraft { draft, title: fields[0].text() });
                }
            }
            Some(3) if dialogs::confirm(&window.dialog, &tf("Delete the draft {0} from Suno? This can't be undone.", &[&draft.name()]), &t("Delete draft")) => {
                self.net.send(Command::DeleteDraft { draft });
            }
            _ => {}
        }
    }

    fn lyrics_to_save(&self, window: &CreateWindow) -> bool {
        if window.lyrics.get_value().trim().is_empty() {
            speech::say(&t("The Lyrics box is empty, so there's nothing to save."));
            return false;
        }
        true
    }

    fn new_lyrics_draft(&mut self, window: &CreateWindow) {
        if !self.lyrics_to_save(window) {
            return;
        }
        let mut fields = [form::Field { label: "_Draft name", value: form::Value::Text { value: window.title.get_value().trim().to_string(), multiline: false, max_len: 200 } }];
        if form::show(&window.dialog, &t("Save as a new draft"), &t("Saves the Lyrics box to Suno as a lyrics draft."), &t("Save"), &mut fields) {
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
        window.title.set_value(song.title.as_deref().map(str::trim).unwrap_or(""));
        window.style.set_value(&text(&meta.tags));
        window.exclude.set_value(&text(&meta.negative_tags));
        window.instrumental.set_value(meta.make_instrumental == Some(true));
        window.mumble.set_value(meta.is_mumble == Some(true));
        window.variety.set_selection(meta.variety().map_or(0, |v| u32::from(v) + 1));
        let length = meta.gen_duration.filter(|d| *d >= 10.0).map(|d| tinpan_core::create::song_length(d.round() as u32));
        window.length.set_selection(length.map_or(0, |s| (s - 10) / 5 + 1));
        // A slider the song doesn't say goes back to Let Suno choose.
        let [weirdness, influence, _] = meta.sliders();
        for (value, slider, let_suno) in [(weirdness, window.weirdness, window.suno_weirdness), (influence, window.influence, window.suno_influence)] {
            if let Some(v) = value {
                slider.set_value(v as i32);
            }
            let_suno.set_value(value.is_none());
        }
        // The persona list starts with No persona, so a persona's place is one more than its index.
        let persona = text(&meta.persona_id);
        let persona_at = self.personas.iter().position(|p| !persona.is_empty() && p.id == persona).map_or(0, |i| i + 1);
        window.persona.set_selection(persona_at as u32);
        // The song's model, when it's one your plan offers; otherwise the window keeps its own.
        let model = song.model_name.as_deref().map(str::trim).unwrap_or("").to_lowercase();
        let offered = self.plan_models();
        if let Some(at) = offered.iter().position(|m| !model.is_empty() && (m.external_key.to_lowercase() == model || m.name.trim().to_lowercase() == model)) {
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
