//! Tin Pan's open windows: the main one, Create and the forms that stay open. Which was last in front, and
//! F6 and Shift+F6 to go round them.

use tinpan_core::i18n::t;
use wxdragon::prelude::*;

use crate::create_window::CreateWindow;
use crate::{App, speech};

thread_local! {
    /// The forms open now, in the order they opened, for F6.
    static OPEN: std::cell::RefCell<Vec<Dialog>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The Tin Pan window last in front: None for the main window, or Create or a form.
    static ACTIVE: std::cell::Cell<Option<Dialog>> = const { std::cell::Cell::new(None) };
}

/// Keeps track of when this window comes to the front, so focus can go back to it (after the captcha).
pub fn track_active(window: &impl WindowEvents, dialog: Option<Dialog>) {
    window.on_activate(move |event| {
        if let WindowEventData::Activate(ref data) = event
            && data.is_active()
        {
            ACTIVE.set(dialog);
        }
        event.skip(true);
    });
}

/// Brings back the Tin Pan window that was in front: Create or a form if it's still open, else the main one.
pub fn back_to_active(main: &Frame) {
    match ACTIVE.get().filter(|d| d.is_valid() && d.is_shown()) {
        Some(dialog) => {
            dialog.raise();
            dialog.set_focus();
        }
        None => {
            main.raise();
            main.set_focus();
            crate::with_app(|app| app.list().set_focus());
        }
    }
}

/// A form that has just opened joins the ones F6 goes round.
pub fn form_opened(dialog: Dialog) {
    OPEN.with_borrow_mut(|open| open.push(dialog));
}

/// The forms still open, oldest first.
pub fn open_forms() -> Vec<Dialog> {
    OPEN.with_borrow_mut(|open| {
        open.retain(|d| d.is_valid());
        open.clone()
    })
}

impl App {
    /// The Create window, if it's open.
    pub(crate) fn shown_create(&self) -> Option<CreateWindow> {
        self.create.filter(|w| w.dialog.is_shown())
    }

    /// F6 and Shift+F6: on to the next of Tin Pan's open windows (the main one, Create, the forms that stay
    /// open), or back, as in Tin Pan 1. `from` is the window it was pressed in; None is the main window.
    pub(crate) fn next_window_from(&mut self, from: Option<*mut std::ffi::c_void>, back: bool) {
        let mut ring: Vec<Option<Dialog>> = vec![None];
        ring.extend(self.shown_create().map(|w| Some(w.dialog)));
        ring.extend(open_forms().into_iter().filter(|d| d.is_shown()).map(Some));
        if ring.len() < 2 {
            speech::say(&t("No other window is open."));
            return;
        }
        let at = from.and_then(|h| ring.iter().position(|w| w.is_some_and(|d| d.get_handle() == h))).unwrap_or(0);
        let next = (at + if back { ring.len() - 1 } else { 1 }) % ring.len();
        match ring[next] {
            None => {
                self.frame.raise();
                self.list().set_focus();
            }
            Some(dialog) => {
                dialog.raise();
                dialog.set_focus();
                // The Create window starts on the description, as when it opens.
                if let Some(create) = self.create.filter(|w| w.dialog.get_handle() == dialog.get_handle()) {
                    create.description.set_focus();
                }
            }
        }
    }
}
