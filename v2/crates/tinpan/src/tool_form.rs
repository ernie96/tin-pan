//! A form that stays open, as Tin Pan 1's tool forms (Extend, Cover, Remaster) do: its button runs the job
//! and leaves the form as it is, so you can listen to the result, change something and run it again. Escape
//! or Close closes it. Its controls are made with `layout::Column`, which it stands for.

use tinpan_core::i18n::{t, tf};
use tinpan_core::times::parse_time;
use wxdragon::prelude::*;

use crate::layout::{Fields, Sheet};
use crate::speech;

pub struct ToolForm {
    parent: Frame,
    title: String,
    sheet: Sheet,
}

impl std::ops::Deref for ToolForm {
    type Target = Fields;

    fn deref(&self) -> &Fields {
        &self.sheet.column
    }
}

impl ToolForm {
    pub fn new(parent: &Frame, title: &str, intro: &str) -> Self {
        let sheet = Sheet::new(parent, title);
        sheet.column.about(intro);
        Self { parent: *parent, title: title.to_string(), sheet }
    }

    /// Opens the form. `run` is its main button's job; the form stays open after it.
    pub fn show(self, ok_text: &str, run: impl Fn() + 'static) {
        let dialog = self.sheet.dialog;
        let ok = Button::builder(&dialog).with_label(ok_text).build();
        let close = Button::builder(&dialog).with_id(ID_CANCEL).with_label(&t("Close")).build();
        // Enter in a field starts it, as Tin Pan 1's forms do.
        ok.set_default();
        ok.on_click(move |_| run());
        dialog.set_escape_id(ID_CANCEL);
        self.sheet.fit(&[&ok, &close]);
        // Closing goes back to the main window, not to whatever Windows picks.
        let parent = self.parent;
        let closing = move || {
            dialog.destroy();
            parent.raise();
            crate::with_app(|app| app.list().set_focus());
        };
        close.on_click(move |_| closing());
        dialog.on_close(move |event| {
            closing();
            event.skip(false);
        });
        // F6 and Shift+F6 move between Tin Pan's windows, F1 says what the form is and how it works (Tin Pan 1's
        // words), and the playback keys work in the form, so you can listen while you fine-tune.
        let help = format!(
            "{} {}",
            t("F6 moves between this window and the main window."),
            tf("{0}. Tab moves between the fields. {1} starts another with these settings, and this stays open to try again. F8 plays or pauses from here. Escape closes.", &[&self.title, &ok_text.replace('&', "")])
        );
        dialog.on_char_hook(move |event| {
            let WindowEventData::Keyboard(ref key) = event else { return };
            let Some(code) = key.get_key_code() else { return event.skip(true) };
            let plain = !key.control_down() && !key.alt_down();
            if code == WXK_F6 && plain {
                crate::with_app(|app| app.next_window_from(Some(dialog.get_handle()), key.shift_down()));
            } else if code == WXK_F1 && plain && !key.shift_down() {
                speech::say_error(&help);
            } else if let Some(action) = crate::commands::playback_key(code, key.control_down(), key.shift_down(), key.alt_down())
                .or_else(|| crate::commands::main_key(code, key.control_down(), key.shift_down(), key.alt_down()))
            {
                crate::with_app(|app| app.run_from_button(action));
            } else {
                event.skip(true);
                return;
            }
            event.skip(false);
        });
        crate::windows::track_active(&dialog, Some(dialog));
        crate::windows::form_opened(dialog);
        dialog.show(true);
        self.focus_first();
    }
}

/// Says what's wrong with a form and goes to the box it's about.
pub fn wrong(in_box: &impl WxWidget, why: &str) {
    speech::say_error(why);
    in_box.set_focus();
}

/// The lyrics as the form's Lyrics obfuscation choice says to send them.
pub fn obfuscated(lyrics: &str, choice: &Choice) -> String {
    let mode = tinpan_core::obfuscate::ObfuscationMode::from_index(choice.get_selection().unwrap_or(0) as usize);
    tinpan_core::obfuscate::obfuscate_lyrics(lyrics, mode)
}

/// A time box's seconds, when it's a time from the start of the song to `max`.
pub fn seconds_within(text: &TextCtrl, max: f64) -> Option<f64> {
    parse_time(&text.get_value()).filter(|s| (0.0..=max).contains(s))
}
