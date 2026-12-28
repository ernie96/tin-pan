//! A plain dialog built from fields, as Tin Pan 1's FormWindow: an explanation first (a read-only box, so
//! it can be reached and reread with the keyboard), then a label and a control for each field, then OK and
//! Cancel. Focus starts on the first field; Escape cancels; a problem is named, and its field focused,
//! before the form closes. Labels are Tin Pan 1's, with "_" before the access key.

use std::rc::Rc;

use tinpan_core::i18n::{t, tf};
use wxdragon::prelude::*;

use crate::dialogs;

pub enum Value {
    Text { value: String, multiline: bool, max_len: usize },
    Choice { items: Vec<String>, selected: usize },
    Check { value: bool },
    /// Tick boxes that belong together, with the label as their group's title.
    Checks { boxes: Vec<Tick> },
    /// A section's title (the label), with no control.
    Heading,
    /// A folder, or a file when `files` names its kind and pattern ("MP3 or WAV songs", "*.mp3;*.wav"), typed
    /// or chosen with a button. The button's text, the picker's title and the kind are Tin Pan 1's.
    Path { value: String, files: Option<(&'static str, &'static str)>, button: &'static str, picker_title: &'static str },
}

/// One tick box of a group.
pub struct Tick {
    /// Shown as it is: translated already, or a site's own word for something.
    pub label: String,
    pub value: bool,
    pub ask: Option<Ask>,
}

impl Tick {
    pub fn new(label: String, value: bool) -> Self {
        Self { label, value, ask: None }
    }
}

/// A warning to answer before a box changes to `to`. It only changes on Yes; No is the button Enter presses.
#[derive(Clone)]
pub struct Ask {
    pub to: bool,
    pub caption: String,
    pub question: String,
}

pub struct Field {
    /// Tin Pan 1's label, with "_" before the access key.
    pub label: &'static str,
    pub value: Value,
}

impl Field {
    pub fn choice(label: &'static str, items: Vec<String>, selected: usize) -> Self {
        Self { label, value: Value::Choice { items, selected } }
    }

    pub fn selected(&self) -> usize {
        match self.value {
            Value::Choice { selected, .. } => selected,
            _ => 0,
        }
    }

    pub fn check(label: &'static str, value: bool) -> Self {
        Self { label, value: Value::Check { value } }
    }

    pub fn checks(label: &'static str, boxes: Vec<Tick>) -> Self {
        Self { label, value: Value::Checks { boxes } }
    }

    /// Whether this box of a group is ticked; false when the group hasn't got it.
    pub fn ticked(&self, index: usize) -> bool {
        match &self.value {
            Value::Checks { boxes } => boxes.get(index).is_some_and(|tick| tick.value),
            _ => false,
        }
    }

    pub fn heading(label: &'static str) -> Self {
        Self { label, value: Value::Heading }
    }

    /// The text of a text or path field, without spaces around it.
    pub fn text(&self) -> String {
        self.typed().trim().to_string()
    }

    /// The text of a text or path field just as typed, for where a space at the end counts (a title's prefix).
    pub fn typed(&self) -> &str {
        match &self.value {
            Value::Text { value, .. } | Value::Path { value, .. } => value,
            _ => "",
        }
    }

    pub fn checked(&self) -> bool {
        matches!(self.value, Value::Check { value: true })
    }

    fn spoken_label(&self) -> String {
        t(self.label).replace('_', "")
    }
}

/// "_Order" as a wxWidgets label: "&Order", a real "&" doubled.
pub fn wx_label(label: &str) -> String {
    t(label).replace('&', "&&").replacen('_', "&", 1)
}

enum Control {
    Text(TextCtrl),
    Choice(Choice),
    Check(CheckBox),
    Checks(Vec<CheckBox>),
    None,
}

/// One box of a group. While its warning is up the box stays as it was, so that's how the screen reader finds it again
/// after No.
fn tick_box(dialog: Dialog, panel: &ScrolledWindow, tick: &Tick) -> CheckBox {
    let check = CheckBox::builder(panel).with_label(&tick.label.replace('&', "&&")).build();
    check.set_value(tick.value);
    if let Some(ask) = tick.ask.clone() {
        check.on_toggled(move |_| {
            if check.get_value() == ask.to {
                check.set_value(!ask.to);
                if dialogs::warn(&dialog, &ask.question, &ask.caption) {
                    check.set_value(ask.to);
                }
            }
        });
    }
    check
}

/// Shows the form until it's cancelled or `check` finds nothing wrong with it. What's wrong is said in a message,
/// then the form comes back with everything that was filled in.
pub fn show_checked(parent: &impl WxWidget, title: &str, intro: &str, ok_text: &str, fields: &mut [Field], mut check: impl FnMut(&[Field]) -> Result<(), String>) -> bool {
    while show(parent, title, intro, ok_text, fields) {
        let Err(problem) = check(fields) else { return true };
        MessageDialog::builder(parent, &problem, title).with_style(MessageDialogStyle::OK | MessageDialogStyle::IconWarning).build().show_modal();
    }
    false
}

/// Shows the form; true when OK was pressed, with the fields holding their new values.
pub fn show(parent: &impl WxWidget, title: &str, intro: &str, ok_text: &str, fields: &mut [Field]) -> bool {
    let dialog = Dialog::builder(parent, title).with_style(DialogStyle::DefaultDialogStyle | DialogStyle::ResizeBorder).with_size(560, 600).build();
    let panel = ScrolledWindow::builder(&dialog).build();
    panel.set_scroll_rate(0, 20);
    let sizer = BoxSizer::builder(Orientation::Vertical).build();
    let mut first: Option<Box<dyn Fn()>> = None;

    if !intro.trim().is_empty() {
        let about = StaticText::builder(&panel).with_label(&t("About this")).build();
        let box_ = TextCtrl::builder(&panel)
            .with_value(intro)
            .with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::ReadOnly | TextCtrlStyle::NoVScroll)
            .with_size(Size::new(-1, 70))
            .build();
        sizer.add(&about, 0, SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, 12);
        sizer.add(&box_, 0, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right, 12);
    }

    let mut controls = Vec::new();
    for field in fields.iter() {
        let control = match &field.value {
            Value::Heading => {
                let heading = StaticText::builder(&panel).with_label(&t(field.label)).build();
                sizer.add(&heading, 0, SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, 16);
                Control::None
            }
            Value::Path { value, files, button, picker_title } => {
                let label = StaticText::builder(&panel).with_label(&wx_label(field.label)).build();
                let text = TextCtrl::builder(&panel).with_value(value).build();
                let browse = Button::builder(&panel).with_label(&wx_label(button)).build();
                let row = BoxSizer::builder(Orientation::Horizontal).build();
                row.add(&text, 1, SizerFlag::Expand, 0);
                row.add(&browse, 0, SizerFlag::Left, 8);
                sizer.add(&label, 0, SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, 12);
                sizer.add_sizer(&row, 0, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, 12);
                let title = t(picker_title);
                let wildcard = files.map(|(kind, pattern)| format!("{} ({pattern})|{pattern}", t(kind)));
                browse.on_click(move |_| {
                    let chosen = if let Some(wildcard) = &wildcard {
                        let picker = FileDialog::builder(&text).with_message(&title).with_wildcard(wildcard).with_style(FileDialogStyle::Open | FileDialogStyle::FileMustExist).build();
                        if picker.show_modal() == ID_OK { picker.get_path() } else { None }
                    } else {
                        let picker = DirDialog::builder(&text, &title, &text.get_value()).build();
                        if picker.show_modal() == ID_OK { picker.get_path() } else { None }
                    };
                    if let Some(path) = chosen {
                        text.set_value(&path);
                    }
                    text.set_focus();
                });
                Control::Text(text)
            }
            Value::Check { value } => {
                let check = CheckBox::builder(&panel).with_label(&wx_label(field.label)).build();
                check.set_value(*value);
                sizer.add(&check, 0, SizerFlag::All, 12);
                Control::Check(check)
            }
            Value::Checks { boxes } => {
                // The group's frame comes before its boxes, which is how a screen reader knows they belong to it.
                let group = StaticBoxSizerBuilder::new_with_label(Orientation::Vertical, &panel, &t(field.label)).build();
                let ticks: Vec<CheckBox> = boxes.iter().map(|tick| tick_box(dialog, &panel, tick)).collect();
                for check in &ticks {
                    group.add(check, 0, SizerFlag::All, 6);
                }
                sizer.add_sizer(&group, 0, SizerFlag::Expand | SizerFlag::All, 12);
                Control::Checks(ticks)
            }
            value => {
                // NVDA names the control after the label made just before it; the label's "&" letter moves there.
                let label = StaticText::builder(&panel).with_label(&wx_label(field.label)).build();
                sizer.add(&label, 0, SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, 12);
                match value {
                    Value::Choice { items, selected } => {
                        let choice = Choice::builder(&panel).with_choices(items.clone()).build();
                        choice.set_selection(*selected as u32);
                        sizer.add(&choice, 0, SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, 12);
                        Control::Choice(choice)
                    }
                    Value::Text { value, multiline, .. } => {
                        let style = if *multiline { TextCtrlStyle::MultiLine } else { TextCtrlStyle::Default };
                        let text = TextCtrl::builder(&panel).with_value(value).with_style(style).with_size(Size::new(-1, if *multiline { 120 } else { -1 })).build();
                        sizer.add(&text, 0, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, 12);
                        Control::Text(text)
                    }
                    Value::Check { .. } | Value::Checks { .. } | Value::Heading | Value::Path { .. } => unreachable!(),
                }
            }
        };
        // Focus starts on the first field that has a control (a heading has none).
        if first.is_none() {
            first = match &control {
                Control::Text(c) => {
                    let c = *c;
                    Some(Box::new(move || c.set_focus()))
                }
                Control::Choice(c) => {
                    let c = *c;
                    Some(Box::new(move || c.set_focus()))
                }
                Control::Check(c) => {
                    let c = *c;
                    Some(Box::new(move || c.set_focus()))
                }
                Control::Checks(ticks) => ticks.first().map(|c| {
                    let c = *c;
                    Box::new(move || c.set_focus()) as Box<dyn Fn()>
                }),
                Control::None => None,
            };
        }
        controls.push(control);
    }
    panel.set_sizer(sizer, true);

    let buttons = BoxSizer::builder(Orientation::Horizontal).build();
    let ok = Button::builder(&dialog).with_id(ID_OK).with_label(ok_text).build();
    let cancel = Button::builder(&dialog).with_id(ID_CANCEL).with_label(&t("Cancel")).build();
    ok.set_default();
    buttons.add(&ok, 0, SizerFlag::All, 8);
    buttons.add(&cancel, 0, SizerFlag::All, 8);
    let outer = BoxSizer::builder(Orientation::Vertical).build();
    outer.add(&panel, 1, SizerFlag::Expand, 0);
    outer.add_sizer(&buttons, 0, SizerFlag::AlignRight, 0);
    dialog.set_sizer(outer, true);
    dialog.set_escape_id(ID_CANCEL);

    // OK checks every field first, as Tin Pan 1 does, and only then closes.
    let controls = Rc::new(controls);
    let checks: Vec<(String, Check)> = fields.iter().map(|f| (f.spoken_label(), Check::of(&f.value))).collect();
    {
        let controls = controls.clone();
        let title = title.to_string();
        ok.on_click(move |_| {
            for (i, (label, check)) in checks.iter().enumerate() {
                let Control::Text(text) = &controls[i] else { continue };
                if let Some(problem) = check.problem(label, &text.get_value()) {
                    MessageDialog::builder(&dialog, &problem, &title).with_style(MessageDialogStyle::OK | MessageDialogStyle::IconWarning).build().show_modal();
                    text.set_focus();
                    text.select_all();
                    return;
                }
            }
            dialog.end_modal(ID_OK);
        });
    }

    if let Some(focus) = &first {
        focus();
    }
    let accepted = dialog.show_modal() == ID_OK;
    if accepted {
        for (field, control) in fields.iter_mut().zip(controls.iter()) {
            match (&mut field.value, control) {
                (Value::Text { value, .. } | Value::Path { value, .. }, Control::Text(c)) => *value = c.get_value(),
                (Value::Choice { selected, .. }, Control::Choice(c)) => *selected = c.get_selection().unwrap_or(0) as usize,
                (Value::Check { value }, Control::Check(c)) => *value = c.get_value(),
                (Value::Checks { boxes }, Control::Checks(ticks)) => {
                    for (tick, c) in boxes.iter_mut().zip(ticks) {
                        tick.value = c.get_value();
                    }
                }
                _ => {}
            }
        }
    }
    dialog.destroy();
    accepted
}

/// What a text box must hold, from its field.
enum Check {
    None,
    Length(usize),
}

impl Check {
    fn of(value: &Value) -> Self {
        match value {
            Value::Text { max_len, .. } if *max_len > 0 => Check::Length(*max_len),
            _ => Check::None,
        }
    }

    /// A short sentence about what's wrong, in Tin Pan 1's words; None when it's fine.
    fn problem(&self, label: &str, text: &str) -> Option<String> {
        let text = text.trim();
        match *self {
            Check::None => None,
            Check::Length(max) => {
                let length = text.chars().count();
                (length > max).then(|| tf("{0} is {1} characters. The limit is {2}.", &[&label, &length, &max]))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_is_read_without_the_spaces_around_it_unless_asked_for_as_typed() {
        let field = Field { label: "_Title prefix (optional)", value: Value::Text { value: "Live ".into(), multiline: false, max_len: 50 } };
        assert_eq!((field.text().as_str(), field.typed()), ("Live", "Live "));
    }

    #[test]
    fn problems_are_named_in_tin_pan_1s_words() {
        assert_eq!(Check::Length(3).problem("Title", "long"), Some("Title is 4 characters. The limit is 3.".into()));
    }
}
