//! The Settings tab (Ctrl+5): a list of categories, and beside it the settings of the chosen one, as in NVDA's own
//! settings. Up and Down in the list change the category, and Tab goes on to its settings. Each change is saved as
//! it's made. No setting has an Alt letter: Tab and the labels are enough on a page you visit now and then.

use tinpan_core::cleanup;
use tinpan_core::config::{AppConfig, CleanupConfig};
use tinpan_core::i18n::{t, tf};
use wxdragon::prelude::*;

use crate::colours::CHOICES;
use crate::commands::Action;
use crate::layout::{self, Column, EDGE, Fields};
use crate::live::CUES;
use crate::{App, speech, with_app};

/// What Ctrl+D saves: the config's word for each, and its name.
const FORMATS: [(&str, &str); 2] = [("mp3", "MP3"), ("wav", "WAV")];
/// The categories, in the list's order. Each is a page of its own, made by the function beside it in `build`.
const CATEGORIES: [&str; 7] = ["Suno account", "General", "Speech", "Playback", "Downloads", "Clean-up", "AnyAudio"];
/// Tin Pan 1's speech levels: Everything, What I ask for and errors, Only errors.
pub const SPEECH_LEVELS: [(&str, &str); 3] = [
    ("Everything", "Everything"),
    ("AskedFor", "What I ask for and errors, not background news"),
    ("ErrorsOnly", "Only errors and what I ask to hear"),
];
/// Language codes, each named in its own words and, when it isn't the one in use, the current language's too.
const LANGUAGES: [(&str, &str, &str); 5] = [
    ("", "Automatic (system language)", "Automatic (system language)"),
    ("en", "English", "English"),
    ("ro", "Română", "Romanian"),
    ("uk", "Українська", "Ukrainian"),
    ("es", "Español", "Spanish"),
];

#[derive(Clone, Copy)]
pub struct SettingsPage {
    pub panel: Panel,
    categories: ListBox,
    /// The chosen category's name, over its settings.
    title: StaticText,
    pages: [ScrolledWindow; CATEGORIES.len()],
    status: TextCtrl,
    sign_in: Button,
    sign_out: Button,
    language: Choice,
    colours: Choice,
    speech_level: Choice,
    playing_cue: Choice,
    live_lyrics: CheckBox,
    all_lyric_lines: CheckBox,
    main_output: Choice,
    second_output: Choice,
    play_directly: CheckBox,
    autoplay: CheckBox,
    check_updates: CheckBox,
    folder: TextCtrl,
    format: Choice,
    save_lyrics: CheckBox,
    save_timed: CheckBox,
    save_details: CheckBox,
    save_cover: CheckBox,
    any_audio_status: TextCtrl,
    set_any_audio_key: Button,
    remove_any_audio_key: Button,
    after_download: CheckBox,
    keep_original: CheckBox,
    debuzz: CheckBox,
    gate: CheckBox,
    smooth: CheckBox,
    smooth_ms: SpinCtrl,
    widen: CheckBox,
    widen_percent: SpinCtrl,
    excite: CheckBox,
    excite_db: SpinCtrl,
    matching: CheckBox,
    reference: TextCtrl,
    choose_reference: Button,
    clear_reference: Button,
    master: CheckBox,
    master_lufs: SpinCtrl,
}

fn language_names() -> Vec<String> {
    let current = tinpan_core::i18n::current();
    LANGUAGES
        .iter()
        .map(|(code, name, english)| match *code {
            "" => t(name),
            c if c == current => name.to_string(),
            _ => format!("{name} ({})", t(english)),
        })
        .collect()
}

/// Controls that save the settings as they change.
trait Saving {
    fn saved_check(&self, label: &str, value: bool) -> CheckBox;
    fn saved_choice(&self, label: &str, items: Vec<String>, selected: usize) -> Choice;
    fn saved_number(&self, label: &str, value: f64, min: i32, max: i32) -> SpinCtrl;
}

impl Saving for Fields {
    fn saved_check(&self, label: &str, value: bool) -> CheckBox {
        let check = self.check(label, value);
        check.on_toggled(|_| with_app(App::settings_changed));
        check
    }

    fn saved_choice(&self, label: &str, items: Vec<String>, selected: usize) -> Choice {
        let choice = self.choice(label, items, selected);
        choice.on_selection_changed(|_| with_app(App::settings_changed));
        choice
    }

    fn saved_number(&self, label: &str, value: f64, min: i32, max: i32) -> SpinCtrl {
        let number = self.number(label, value.round() as i32, min, max);
        number.on_value_changed(|_| with_app(App::settings_changed));
        // Typing counts at once too: a typed number is otherwise only told about as the focus leaves the box, which
        // can be while Tin Pan is busy moving to another tab.
        number.bind_internal(EventType::TEXT, |event| {
            with_app(App::settings_changed);
            event.skip(true);
        });
        number
    }
}

/// A line that says how something stands, to Tab to and read.
fn status_line(form: &Fields, label: &str, text: &str) -> TextCtrl {
    form.label(label);
    let line = layout::paragraph(&form.panel(), text, 1);
    form.add(&line, 0);
    line
}

pub fn build(notebook: &Notebook, config: &AppConfig) -> SettingsPage {
    let panel = Panel::builder(notebook).build();
    let categories_label = layout::heading(&panel, &t("Categories"));
    let categories = ListBox::builder(&panel).with_choices(CATEGORIES.iter().map(|name| t(name)).collect()).build();
    categories.set_selection(0_u32, true);
    let title = layout::heading(&panel, &t(CATEGORIES[0]));
    let pages = CATEGORIES.map(|_| ScrolledWindow::builder(&panel).build());
    let [account, general, speech, playback, downloads, cleanup, any_audio] = pages.map(Column::new);
    let audio = &config.audio;

    // ── Suno account ──
    let status = status_line(&account, "Signed in or not", &t("Not signed in."));
    let buttons = account.row();
    let [sign_in, sign_out] = [("Sign in", Action::SignIn), ("Sign out", Action::SignOut)].map(|(label, action)| buttons.button(label, move || with_app(|app| app.run_from_button(action))));
    // Nobody is signed in yet; show_sign_in_status turns it on.
    sign_out.enable(false);

    // ── General ──
    let language = general.saved_choice("Language (changes the next time Tin Pan starts)", language_names(), LANGUAGES.iter().position(|(c, ..)| *c == config.language).unwrap_or(0));
    let colours = general.saved_choice("Colors (change the next time Tin Pan starts)", CHOICES.iter().map(|(_, name)| t(name)).collect(), CHOICES.iter().position(|(c, _)| *c == config.colours).unwrap_or(0));
    let check_updates = general.saved_check("Check for new versions when Tin Pan starts", config.update.check_at_startup);

    // ── Speech ──
    let speech_level = speech.saved_choice("Tin Pan speaks", SPEECH_LEVELS.iter().map(|(_, l)| t(l)).collect(), SPEECH_LEVELS.iter().position(|(k, _)| *k == config.speech_level).unwrap_or(0));
    let playing_cue = speech.saved_choice("When a list reaches the playing song", CUES.iter().map(|(_, l)| t(l)).collect(), CUES.iter().position(|(k, _)| *k == config.playing_cue).unwrap_or(0));
    let live_lyrics = speech.saved_check("Live lyrics: read each line aloud as it is sung (Shift+F3)", audio.read_lyrics_live);
    let all_lyric_lines = speech.saved_check("Live lyrics: also read hums, \"ooh\"s and backing vocals Suno didn't time (Shift+F4)", audio.read_all_lyric_lines);

    // ── Playback ──
    // Filled from the connected outputs once the app is up (App::settings_show_outputs).
    let main_output = playback.saved_choice("Output device", vec![crate::outputs::default_name()], 0);
    let second_output = playback.saved_choice("Quick switch output, for Ctrl+Shift+F12", vec![t("None")], 0);
    let play_directly = playback.saved_check("Play songs in Tin Pan itself, which starts them sooner (the Suno player takes over when that fails)", audio.play_directly);
    let autoplay = playback.saved_check("When a list ends, keep playing songs Suno picks", audio.autoplay);

    // ── Downloads ──
    let (folder, browse) = downloads.text_and_button("Download folder (empty means Music\\Suno)", &audio.download_dir, "Browse...");
    folder.on_text_changed(|_| with_app(App::settings_changed));
    browse.on_click(|_| with_app(App::browse_download_folder));
    let format = downloads.saved_choice("Download format for Ctrl+D (WAV needs Pro or Premier)", FORMATS.iter().map(|(_, name)| name.to_string()).collect(), FORMATS.iter().position(|(f, _)| *f == audio.output_format).unwrap_or(0));
    let also = downloads.group("Also save next to each download");
    let save_lyrics = also.saved_check("Lyrics as text", audio.save_lyrics);
    let save_timed = also.saved_check("Timed lyrics (LRC)", audio.save_timed_lyrics);
    let save_details = also.saved_check("Song details", audio.save_details);
    let save_cover = also.saved_check("Cover art", audio.save_cover);

    // ── Clean-up ──
    let c = &config.cleanup;
    cleanup.about(&tf(
        "sunscreen {0}, by Alan Bradburne (MIT license), cleans up on this computer; nothing is uploaded. It reads MP3 and WAV, so Suno's M4A files are converted to WAV first. The result is always a 24-bit WAV, named like the download with (clean) added.",
        &[&cleanup::VERSION],
    ));
    let after_download = cleanup.saved_check("Clean up after Download MP3, Download WAV and Download all", c.after_download);
    let keep_original = cleanup.saved_check("Keep the downloaded file next to the cleaned-up WAV", c.keep_original);
    let steps = cleanup.group("Clean-up steps");
    let debuzz = steps.saved_check("Remove the decoder buzz", c.debuzz);
    let gate = steps.saved_check("Only remove haze you can hear (hearing model)", c.gate);
    let smooth = steps.saved_check("Steady the flutter of what is left", c.smooth);
    let smooth_ms = steps.saved_number("Flutter smoothing window, milliseconds (sunscreen uses 85)", c.smooth_ms, 20, 300);
    let widen = steps.saved_check("Widen the highs", c.widen);
    let widen_percent = steps.saved_number("Widening amount, percent (100 matches the rest of the track, 50 is half)", c.widen_amount * 100.0, 0, 200);
    let excite = steps.saved_check("Rebuild the top octave above the MP3 cut-off (excite)", c.excite);
    let excite_db = steps.saved_number("Top octave level, dB below the natural slope (sunscreen uses -3)", c.excite_db, -12, 0);
    let matching = steps.saved_check("Match the tone of commercial masters", c.matching);
    steps.label("Or match this song instead (MP3 or WAV; empty uses the average of 12 pop masters)");
    let row = steps.row_under();
    let reference = layout::text_box(&steps.panel(), &c.match_reference, 1, TextCtrlStyle::ReadOnly);
    row.add(&reference, 1);
    let choose_reference = row.button("Choose reference...", || with_app(App::choose_match_reference));
    let clear_reference = row.button("Clear", || with_app(App::clear_match_reference));
    let master = steps.saved_check("Master the loudness", c.master);
    let master_lufs = steps.saved_number("Loudness target, LUFS (-14 is the streaming standard, -9 is loud like a single)", c.master_lufs, -23, -6);
    cleanup.row().button("Use the recommended clean-up steps", || with_app(App::recommended_cleanup));

    // ── AnyAudio ──
    any_audio.about(&t("Upload to AnyAudio, in the Song menu under Sharing, sends songs to your anyaud.io account with an API key you make there."));
    let has_key = !config.user.protected_any_audio_key.is_empty();
    let any_audio_status = status_line(&any_audio, "API key", &key_text(has_key));
    let buttons = any_audio.row();
    let set_any_audio_key = buttons.button("Set the AnyAudio API key...", || with_app(App::set_any_audio_key));
    let remove_any_audio_key = buttons.button("Remove the AnyAudio API key", || with_app(App::remove_any_audio_key));
    remove_any_audio_key.enable(has_key);

    let dip = |size| panel.from_dip_int(size);
    let left = BoxSizer::builder(Orientation::Vertical).build();
    left.add(&categories_label, 0, SizerFlag::Bottom, dip(6));
    left.add(&categories, 1, SizerFlag::Expand, 0);
    let right = BoxSizer::builder(Orientation::Vertical).build();
    right.add(&title, 0, SizerFlag::Left, dip(EDGE));
    for page in [account, general, speech, playback, downloads, cleanup, any_audio] {
        right.add(&page.panel(), 1, SizerFlag::Expand, 0);
        page.fill_page();
    }
    let body = BoxSizer::builder(Orientation::Horizontal).build();
    body.add_sizer(&left, 1, SizerFlag::Expand | SizerFlag::All, dip(10));
    body.add_sizer(&right, 4, SizerFlag::Expand | SizerFlag::Top | SizerFlag::Bottom, dip(10));
    categories.on_selection_changed(|event| {
        if let Some(chosen) = event.get_selection().and_then(|i| usize::try_from(i).ok()) {
            with_app(|app| app.settings.show_category(chosen));
        }
    });
    panel.set_sizer(body, true);

    let page = SettingsPage {
        panel,
        categories,
        title,
        pages,
        status,
        sign_in,
        sign_out,
        language,
        colours,
        speech_level,
        playing_cue,
        live_lyrics,
        all_lyric_lines,
        main_output,
        second_output,
        play_directly,
        autoplay,
        check_updates,
        folder,
        format,
        save_lyrics,
        save_timed,
        save_details,
        save_cover,
        any_audio_status,
        set_any_audio_key,
        remove_any_audio_key,
        after_download,
        keep_original,
        debuzz,
        gate,
        smooth,
        smooth_ms,
        widen,
        widen_percent,
        excite,
        excite_db,
        matching,
        reference,
        choose_reference,
        clear_reference,
        master,
        master_lufs,
    };
    page.show_what_applies();
    page.show_category(0);
    page
}

/// Whether there's an AnyAudio API key, in words.
fn key_text(saved: bool) -> String {
    if saved { t("An API key is saved.") } else { t("There's no API key yet.") }
}

impl SettingsPage {
    pub fn focus(&self) {
        self.categories.set_focus();
    }

    /// Shows a category's settings beside the list, and only those, so Tab goes from the list to them.
    pub(crate) fn show_category(&self, chosen: usize) {
        for (i, page) in self.pages.iter().enumerate() {
            page.show(i == chosen);
        }
        self.title.set_label(&t(CATEGORIES[chosen]));
        if self.categories.get_selection() != Some(chosen as u32) {
            self.categories.set_selection(chosen as u32, true);
        }
        self.panel.layout();
    }

    /// As in Tin Pan 1, a clean-up step's value can only be set while its step is ticked, and the reference song
    /// only while tone matching is. A control that is off is skipped by Tab. Each is turned off by a tick box
    /// or a button elsewhere, so the focus is never on one as it goes off.
    fn show_what_applies(&self) {
        self.smooth_ms.enable(self.smooth.get_value());
        self.widen_percent.enable(self.widen.get_value());
        self.excite_db.enable(self.excite.get_value());
        self.master_lufs.enable(self.master.get_value());
        let matching = self.matching.get_value();
        self.reference.enable(matching);
        self.choose_reference.enable(matching);
        self.clear_reference.enable(matching);
    }

    /// Only the one of Sign in and Sign out that applies can be pressed. The focus moves from the other before
    /// that one goes off.
    fn show_signed_in(&self, signed_in: bool) {
        let (on, off) = if signed_in { (self.sign_out, self.sign_in) } else { (self.sign_in, self.sign_out) };
        on.enable(true);
        if off.has_focus() {
            on.set_focus();
        }
        off.enable(false);
    }

    /// Remove is only there to press while a key is saved; the focus moves to Set before it goes off.
    pub(crate) fn show_any_audio_key(&self, saved: bool) {
        if !saved && self.remove_any_audio_key.has_focus() {
            self.set_any_audio_key.set_focus();
        }
        self.remove_any_audio_key.enable(saved);
        self.any_audio_status.set_value(&key_text(saved));
    }

    /// The clean-up controls, from these options (after Use the recommended clean-up steps).
    fn show_cleanup(&self, c: &CleanupConfig) {
        self.debuzz.set_value(c.debuzz);
        self.gate.set_value(c.gate);
        self.smooth.set_value(c.smooth);
        self.smooth_ms.set_value(c.smooth_ms.round() as i32);
        self.widen.set_value(c.widen);
        self.widen_percent.set_value((c.widen_amount * 100.0).round() as i32);
        self.excite.set_value(c.excite);
        self.excite_db.set_value(c.excite_db.round() as i32);
        self.matching.set_value(c.matching);
        self.reference.set_value(&c.match_reference);
        self.master.set_value(c.master);
        self.master_lufs.set_value(c.master_lufs.round() as i32);
        self.show_what_applies();
    }
}

impl App {
    /// A control on the Settings tab changed: every setting is read from the page and saved.
    pub(crate) fn settings_changed(&mut self) {
        let p = self.settings;
        let config = &mut self.config.current;
        let language = LANGUAGES[p.language.get_selection().unwrap_or(0) as usize].0;
        let language_changed = config.language != language;
        config.language = language.to_string();
        let colours = CHOICES[p.colours.get_selection().unwrap_or(0) as usize].0;
        let colours_changed = config.colours != colours;
        config.colours = colours.to_string();
        config.speech_level = SPEECH_LEVELS[p.speech_level.get_selection().unwrap_or(0) as usize].0.to_string();
        speech::set_level(&config.speech_level);
        let cue = CUES[p.playing_cue.get_selection().unwrap_or(0) as usize].0;
        let cue_changed = config.playing_cue != cue;
        config.playing_cue = cue.to_string();
        let live = p.live_lyrics.get_value();
        let live_changed = config.audio.read_lyrics_live != live;
        let all_lines = p.all_lyric_lines.get_value();
        let all_lines_changed = config.audio.read_all_lyric_lines != all_lines;
        config.update.check_at_startup = p.check_updates.get_value();
        let audio = &mut config.audio;
        audio.play_directly = p.play_directly.get_value();
        audio.autoplay = p.autoplay.get_value();
        audio.download_dir = p.folder.get_value().trim().to_string();
        audio.output_format = FORMATS[p.format.get_selection().unwrap_or(0) as usize].0.to_string();
        audio.save_lyrics = p.save_lyrics.get_value();
        audio.save_timed_lyrics = p.save_timed.get_value();
        audio.save_details = p.save_details.get_value();
        audio.save_cover = p.save_cover.get_value();
        let c = &mut config.cleanup;
        c.after_download = p.after_download.get_value();
        c.keep_original = p.keep_original.get_value();
        c.debuzz = p.debuzz.get_value();
        c.gate = p.gate.get_value();
        c.smooth = p.smooth.get_value();
        c.smooth_ms = f64::from(p.smooth_ms.value());
        c.widen = p.widen.get_value();
        c.widen_amount = f64::from(p.widen_percent.value()) / 100.0;
        c.excite = p.excite.get_value();
        c.excite_db = f64::from(p.excite_db.value());
        c.matching = p.matching.get_value();
        c.match_reference = p.reference.get_value();
        c.master = p.master.get_value();
        c.master_lufs = f64::from(p.master_lufs.value());
        p.show_what_applies();
        self.save_settings();
        if cue_changed {
            self.show_playing_cue();
        }
        if all_lines_changed {
            self.set_all_lyric_lines(all_lines);
        }
        if live_changed {
            self.set_live_lyrics(live);
        }
        // An output that changed opens now; the lists hold what each choice stands for.
        let (main, second) = (p.main_output.get_selection().unwrap_or(0) as usize, p.second_output.get_selection().unwrap_or(0) as usize);
        if let Some(name) = self.output_names.0.get(main).cloned().flatten()
            && name != self.main_output()
        {
            self.set_main_output(name);
        }
        if let Some(name) = self.output_names.1.get(second).cloned()
            && name != self.second_output()
        {
            self.set_second_output(name);
        }
        if language_changed {
            speech::say(&t("The language changes the next time Tin Pan starts."));
        }
        if colours_changed {
            speech::say(&t("The colors change the next time Tin Pan starts."));
        }
    }

    /// Shift+F3 or Shift+F4 changed Live lyrics: the boxes show it.
    pub(crate) fn settings_show_live_lyrics(&self) {
        self.settings.live_lyrics.set_value(self.config.current.audio.read_lyrics_live);
        self.settings.all_lyric_lines.set_value(self.config.current.audio.read_all_lyric_lines);
    }

    /// Tin Pan speaks, set from the Help menu's Speech submenu.
    pub(crate) fn settings_speech_level(&mut self, index: usize) {
        self.settings.speech_level.set_selection(index as u32);
        self.settings_changed();
    }

    /// The two output lists, from the outputs connected now.
    pub(crate) fn settings_show_outputs(&mut self) {
        let p = self.settings;
        let (main_names, main_lines, main_at) = crate::outputs::choices(false, Some(&self.main_output()), false);
        let second = self.second_output();
        let (second_names, second_lines, second_at) = crate::outputs::choices(true, second.as_deref(), false);
        for (choice, lines, at) in [(p.main_output, &main_lines, main_at), (p.second_output, &second_lines, second_at)] {
            choice.clear();
            for line in lines {
                choice.append(line);
            }
            choice.set_selection(at as u32);
        }
        self.output_names = (main_names, second_names);
    }

    /// The Suno account category's line.
    pub(crate) fn show_sign_in_status(&self, user_name: Option<&str>) {
        let text = match user_name {
            Some("") => t("Signed in."),
            Some(name) => tf("Signed in as {0}.", &[&name]),
            None => t("Not signed in."),
        };
        self.settings.status.set_value(&text);
        self.settings.show_signed_in(user_name.is_some());
    }

    pub(crate) fn browse_download_folder(&mut self) {
        let p = self.settings;
        let picker = DirDialog::builder(&p.panel, &t("Choose where songs are saved"), &p.folder.get_value()).build();
        if picker.show_modal() == ID_OK
            && let Some(path) = picker.get_path()
        {
            p.folder.set_value(&path);
            self.settings_changed();
            speech::say(&t("Download folder set."));
        }
        p.folder.set_focus();
    }

    pub(crate) fn choose_match_reference(&mut self) {
        let p = self.settings;
        let wildcard = format!("{} (*.mp3;*.wav)|*.mp3;*.wav", t("MP3 or WAV songs"));
        let picker = FileDialog::builder(&p.panel).with_message(&t("Choose a song to match the tone of")).with_wildcard(&wildcard).with_style(FileDialogStyle::Open | FileDialogStyle::FileMustExist).build();
        if picker.show_modal() == ID_OK
            && let Some(path) = picker.get_path()
        {
            p.reference.set_value(&path);
            self.settings_changed();
            let name = std::path::Path::new(&path).file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            speech::say(&tf("Clean-up matches the tone of {0}.", &[&name]));
        }
        p.reference.set_focus();
    }

    pub(crate) fn clear_match_reference(&mut self) {
        self.settings.reference.set_value("");
        self.settings_changed();
        speech::say(&t("Clean-up matches the average of commercial pop masters."));
    }

    /// sunscreen's recommended chain with its own values; when and what to keep stay as they are.
    pub(crate) fn recommended_cleanup(&mut self) {
        let old = &self.config.current.cleanup;
        let fresh = CleanupConfig { after_download: old.after_download, keep_original: old.keep_original, extra: old.extra.clone(), ..CleanupConfig::default() };
        self.settings.show_cleanup(&fresh);
        self.settings_changed();
        speech::say(&t("Clean-up steps set to sunscreen's recommended ones."));
    }
}
