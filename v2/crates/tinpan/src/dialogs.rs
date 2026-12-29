//! Tin Pan's small windows, as in Tin Pan 1's DialogService: a text to read line by line (details,
//! lyrics), a list of lines to arrow through or choose from, and a yes-or-no question. Each says what it is in its
//! title and what its text or list holds in the label over it. Escape or Close closes each one.

use std::rc::Rc;

use tinpan_core::i18n::t;
use wxdragon::prelude::*;

use crate::form::wx_label;
use crate::layout::{self, Column, TEXT_SIZE};

/// The window and the column its text or list goes in.
fn window(parent: &impl WxWidget, title: &str) -> (Dialog, Column<Panel>) {
    let dialog = Dialog::builder(parent, title).with_style(DialogStyle::DefaultDialogStyle | DialogStyle::ResizeBorder).build();
    let column = Column::new(Panel::builder(&dialog).build());
    (dialog, column)
}

/// Puts the buttons under the column and gives the window the size of what's in it.
fn finish(dialog: &Dialog, column: &Column<Panel>, buttons: &[&Button]) {
    let outer = BoxSizer::builder(Orientation::Vertical).build();
    outer.add(&column.panel(), 1, SizerFlag::Expand, 0);
    layout::add_buttons(dialog, &outer, buttons);
    layout::fit_dialog(dialog, outer);
}

fn close_button(dialog: &Dialog) -> Button {
    // Tin Pan 1's text; Escape is its key, as there.
    let close = Button::builder(dialog).with_id(ID_CANCEL).with_label(&t("Close")).build();
    dialog.set_escape_id(ID_CANCEL);
    close
}

/// A read-only text that fills its window, with the caret at its start so the screen reader reads from the top.
fn long_text(column: &Column<Panel>, text: &str) -> TextCtrl {
    let panel = column.panel();
    let body = layout::text_box(&panel, text, 2, TextCtrlStyle::ReadOnly | TextCtrlStyle::Rich2);
    body.set_min_size(panel.from_dip(TEXT_SIZE));
    column.add(&body, 1);
    body.set_insertion_point(0);
    body
}

/// A read-only text to read line by line. `label` says what it is, in a word or two.
pub fn show_document(parent: &impl WxWidget, title: &str, label: &str, text: &str) {
    let (dialog, column) = window(parent, title);
    column.label_named(label);
    let body = long_text(&column, text);
    let close = close_button(&dialog);
    finish(&dialog, &column, &[&close]);
    body.set_insertion_point(0);
    body.set_focus();
    dialog.show_modal();
    dialog.destroy();
}

/// Lines to step through with the arrow keys, one fact on each.
pub fn show_lines(parent: &impl WxWidget, title: &str, label: &str, lines: &[String]) {
    let (dialog, column) = window(parent, title);
    column.label_named(label);
    let list = column.list(lines);
    let close = close_button(&dialog);
    finish(&dialog, &column, &[&close]);
    // Enter in the list does nothing, as in Tin Pan 1, rather than pressing Close.
    on_enter_in(&dialog, &list, || {});
    list.set_focus();
    dialog.show_modal();
    dialog.destroy();
}

/// Lines to choose from: Enter, a double click or the first button picks one; Escape or Close picks none.
/// `label` says what's in the list, and `ok_text` what choosing does.
pub fn pick(parent: &impl WxWidget, title: &str, label: &str, ok_text: &str, lines: &[String]) -> Option<usize> {
    let (dialog, column) = window(parent, title);
    column.label_named(label);
    let list = column.list(lines);
    let ok = Button::builder(&dialog).with_id(ID_OK).with_label(ok_text).build();
    ok.set_default();
    let close = close_button(&dialog);
    finish(&dialog, &column, &[&ok, &close]);
    on_enter_in(&dialog, &list, move || dialog.end_modal(ID_OK));
    list.on_item_double_clicked(move |_| dialog.end_modal(ID_OK));
    list.set_focus();
    let chosen = (dialog.show_modal() == ID_OK).then(|| list.get_selection()).flatten().map(|i| i as usize);
    dialog.destroy();
    chosen
}

/// Lines under a short explanation, in a window that stays open: Enter, a double click or the first button runs
/// `enter` on the selected line; Escape or Close closes it.
pub fn show_choices(parent: &impl WxWidget, title: &str, intro: &str, label: &str, ok_text: &str, lines: &[String], enter: impl Fn(usize) + 'static) {
    let (dialog, column) = window(parent, title);
    // A text that isn't a control's label is read out when the window opens.
    column.label_named(intro);
    column.label_named(label);
    let list = column.list(lines);
    let ok = Button::builder(&dialog).with_label(ok_text).build();
    ok.set_default();
    let close = close_button(&dialog);
    finish(&dialog, &column, &[&ok, &close]);
    let run = Rc::new(move || {
        if let Some(i) = list.get_selection() {
            enter(i as usize);
        }
    });
    let (on_enter, on_click) = (run.clone(), run.clone());
    on_enter_in(&dialog, &list, move || on_enter());
    ok.on_click(move |_| on_click());
    list.on_item_double_clicked(move |_| run());
    list.set_focus();
    dialog.show_modal();
    dialog.destroy();
}

/// Runs `enter` when Enter is pressed in `list`. A dialog on Windows hands Enter to its buttons before the
/// list sees it, so it's caught by the dialog's key hook, which comes first.
fn on_enter_in(dialog: &Dialog, list: &ListBox, enter: impl Fn() + 'static) {
    let list = *list;
    dialog.on_char_hook(move |event| {
        if let WindowEventData::Keyboard(ref key) = event
            && matches!(key.get_key_code(), Some(WXK_RETURN | WXK_NUMPAD_ENTER))
            && !key.control_down()
            && !key.alt_down()
            && list.has_focus()
        {
            enter();
            event.skip(false);
        } else {
            event.skip(true);
        }
    });
}

/// Asks a yes-or-no question with a third button beside them that runs `other` and asks again; true for Yes.
/// The question is a read-only text, so long release notes can be read line by line; Enter in it says Yes.
pub fn confirm_or(parent: &impl WxWidget, message: &str, caption: &str, other_label: &str, other: impl Fn()) -> bool {
    const OTHER: i32 = 10_001;
    loop {
        let (dialog, column) = window(parent, caption);
        let body = long_text(&column, message);
        let yes = Button::builder(&dialog).with_id(ID_YES).with_label(&wx_label("_Yes")).build();
        let no = Button::builder(&dialog).with_id(ID_NO).with_label(&wx_label("_No")).build();
        let more = Button::builder(&dialog).with_id(OTHER).with_label(&wx_label(other_label)).build();
        dialog.set_escape_id(ID_NO);
        yes.set_default();
        yes.on_click(move |_| dialog.end_modal(ID_YES));
        no.on_click(move |_| dialog.end_modal(ID_NO));
        more.on_click(move |_| dialog.end_modal(OTHER));
        finish(&dialog, &column, &[&yes, &no, &more]);
        // A multiline text keeps Enter for itself, so it's taken here first: Enter in the text says Yes.
        dialog.on_char_hook(move |event| {
            if let WindowEventData::Keyboard(ref key) = event
                && matches!(key.get_key_code(), Some(WXK_RETURN | WXK_NUMPAD_ENTER))
                && body.has_focus()
            {
                dialog.end_modal(ID_YES);
                event.skip(false);
            } else {
                event.skip(true);
            }
        });
        body.set_insertion_point(0);
        body.set_focus();
        let answer = dialog.show_modal();
        dialog.destroy();
        if answer == OTHER {
            other();
            continue;
        }
        return answer == ID_YES;
    }
}

/// Says what's wrong with what was filled in.
pub fn problem(parent: &impl WxWidget, message: &str, caption: &str) {
    MessageDialog::builder(parent, message, caption).with_style(MessageDialogStyle::OK | MessageDialogStyle::IconWarning).build().show_modal();
}

/// Warns about something and asks whether to do it all the same; true for Yes. No is the default button.
pub fn warn(parent: &impl WxWidget, message: &str, caption: &str) -> bool {
    let style = MessageDialogStyle::YesNo | MessageDialogStyle::NoDefault | MessageDialogStyle::IconWarning;
    MessageDialog::builder(parent, message, caption).with_style(style).build().show_modal() == ID_YES
}

/// Asks a yes-or-no question; true for Yes.
pub fn confirm(parent: &impl WxWidget, message: &str, caption: &str) -> bool {
    let dialog = MessageDialog::builder(parent, message, caption).with_style(MessageDialogStyle::YesNo | MessageDialogStyle::IconQuestion).build();
    dialog.show_modal() == ID_YES
}
