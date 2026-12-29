//! A plain dialog built from fields, as Tin Pan 1's FormWindow: an explanation first (a read-only text, so
//! it can be reached and reread with the keyboard), then a label and a control for each field, then OK and
//! Cancel. Focus starts on the first field; Escape cancels; a problem is named and its field focused, with the
//! form still open and everything in it kept. Labels have "_" before their access key, as Tin Pan 1's do.

use std::cell::RefCell;
use std::rc::Rc;

use tinpan_core::i18n::{t, tf};
use wxdragon::prelude::*;

use crate::dialogs;
use crate::layout::{Fields, Sheet};

pub enum Value {
    Text { value: String, multiline: bool, max_len: usize },
    Choice { items: Vec<String>, selected: usize },
    Check { value: bool },
    /// Tick boxes that belong together, with the label as their group's title.
    Checks { boxes: Vec<Tick> },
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
    /// The label, with "_" before the access key.
    pub label: &'static str,
    pub value: Value,
    used_when: Option<UsedWhen>,
}

/// The list whose choice says whether a field is used: its place in the form, and which choices use it.
type UsedWhen = (usize, fn(usize) -> bool);

impl Field {
    pub fn new(label: &'static str, value: Value) -> Self {
        Self { label, value, used_when: None }
    }

    /// A box for one line, up to `max_len` characters; 0 for no limit.
    pub fn line(label: &'static str, value: &str, max_len: usize) -> Self {
        Self::new(label, Value::Text { value: value.to_string(), multiline: false, max_len })
    }

    /// A box for several lines.
    pub fn lines(label: &'static str, value: &str, max_len: usize) -> Self {
        Self::new(label, Value::Text { value: value.to_string(), multiline: true, max_len })
    }

    pub fn choice(label: &'static str, items: Vec<String>, selected: usize) -> Self {
        Self::new(label, Value::Choice { items, selected })
    }

    pub fn check(label: &'static str, value: bool) -> Self {
        Self::new(label, Value::Check { value })
    }

    pub fn checks(label: &'static str, boxes: Vec<Tick>) -> Self {
        Self::new(label, Value::Checks { boxes })
    }

    /// Only used with some of the choices in the list at `list`; greyed out with the others.
    pub fn used_when(self, list: usize, used: fn(usize) -> bool) -> Self {
        Self { used_when: Some((list, used)), ..self }
    }

    pub fn selected(&self) -> usize {
        match self.value {
            Value::Choice { selected, .. } => selected,
            _ => 0,
        }
    }

    /// Whether this box of a group is ticked; false when the group hasn't got it.
    pub fn ticked(&self, index: usize) -> bool {
        match &self.value {
            Value::Checks { boxes } => boxes.get(index).is_some_and(|tick| tick.value),
            _ => false,
        }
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

    /// What's wrong when the text is longer than its box takes, in Tin Pan 1's words.
    fn too_long(&self) -> Option<String> {
        let Value::Text { max_len, .. } = self.value else { return None };
        let length = self.text().chars().count();
        (max_len > 0 && length > max_len).then(|| tf("{0} is {1} characters. The limit is {2}.", &[&t(self.label).replace('_', ""), &length, &max_len]))
    }
}

/// "_Order" as a wxWidgets label: "&Order", a real "&" doubled.
pub fn wx_label(label: &str) -> String {
    t(label).replace('&', "&&").replacen('_', "&", 1)
}

/// The field something is wrong with, and what.
pub type Problem = (usize, String);

/// For `show`: there's nothing to check.
pub fn fine(_: &[Field]) -> Result<(), Problem> {
    Ok(())
}

/// For `show`: the text at `field` can't be empty; `why` says so.
pub fn needs(field: usize, why: String) -> impl Fn(&[Field]) -> Result<(), Problem> + 'static {
    move |fields| if fields[field].text().is_empty() { Err((field, why.clone())) } else { Ok(()) }
}

#[derive(Clone)]
enum Control {
    Text(TextCtrl),
    Choice(Choice),
    Check(CheckBox),
    Checks(Vec<CheckBox>),
}

impl Control {
    fn set_focus(&self) {
        match self {
            Control::Text(text) => {
                text.set_focus();
                text.select_all();
            }
            Control::Choice(choice) => choice.set_focus(),
            Control::Check(check) => check.set_focus(),
            Control::Checks(ticks) => {
                if let Some(first) = ticks.first() {
                    first.set_focus();
                }
            }
        }
    }

    fn enable(&self, used: bool) {
        match self {
            Control::Text(text) => text.enable(used),
            Control::Choice(choice) => choice.enable(used),
            Control::Check(check) => check.enable(used),
            Control::Checks(ticks) => ticks.iter().for_each(|tick| tick.enable(used)),
        }
    }

    /// Puts what's in the control in its field.
    fn read(&self, field: &mut Field) {
        match (&mut field.value, self) {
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

/// Asks before a box of a group changes, when it has a warning. While the warning is up the box stays as it was, so
/// that's how the screen reader finds it again after No.
fn ask_first(dialog: Dialog, check: CheckBox, ask: Ask) {
    check.on_toggled(move |_| {
        if check.get_value() == ask.to {
            check.set_value(!ask.to);
            if dialogs::warn(&dialog, &ask.question, &ask.caption) {
                check.set_value(ask.to);
            }
        }
    });
}

/// The folder or file picker of a path field's button.
fn choose_path(text: TextCtrl, title: &str, wildcard: Option<&str>) {
    let chosen = if let Some(wildcard) = wildcard {
        let picker = FileDialog::builder(&text).with_message(title).with_wildcard(wildcard).with_style(FileDialogStyle::Open | FileDialogStyle::FileMustExist).build();
        if picker.show_modal() == ID_OK { picker.get_path() } else { None }
    } else {
        let picker = DirDialog::builder(&text, title, &text.get_value()).build();
        if picker.show_modal() == ID_OK { picker.get_path() } else { None }
    };
    if let Some(path) = chosen {
        text.set_value(&path);
    }
    text.set_focus();
}

fn make_control(dialog: Dialog, column: &Fields, field: &Field) -> Control {
    /// How tall a box for several lines is.
    const LINES: i32 = 7;
    match &field.value {
        Value::Text { value, multiline, .. } => Control::Text(column.text(field.label, value, if *multiline { LINES } else { 1 })),
        Value::Choice { items, selected } => Control::Choice(column.choice(field.label, items.clone(), *selected)),
        Value::Check { value } => Control::Check(column.check(field.label, *value)),
        Value::Checks { boxes } => {
            let ticks = column.group(field.label).checks(boxes.iter().map(|tick| (tick.label.as_str(), tick.value)));
            for (check, tick) in ticks.iter().zip(boxes) {
                if let Some(ask) = tick.ask.clone() {
                    ask_first(dialog, *check, ask);
                }
            }
            Control::Checks(ticks)
        }
        Value::Path { value, files, button, picker_title } => {
            let (text, browse) = column.text_and_button(field.label, value, button);
            let title = t(picker_title);
            let wildcard = files.map(|(kind, pattern)| format!("{} ({pattern})|{pattern}", t(kind)));
            browse.on_click(move |_| choose_path(text, &title, wildcard.as_deref()));
            Control::Text(text)
        }
    }
}

/// Each field's control, one under the other. A long run of lists to choose from goes in two columns.
fn make_controls(sheet: &Sheet, fields: &[Field]) -> Vec<Control> {
    const ONE_COLUMN: usize = 6;
    let mut controls = Vec::with_capacity(fields.len());
    while let Some(field) = fields.get(controls.len()) {
        let run = fields[controls.len()..].iter().take_while(|field| matches!(field.value, Value::Choice { .. })).count();
        if run <= ONE_COLUMN {
            controls.push(make_control(sheet.dialog, &sheet.column, field));
            continue;
        }
        let (left, right) = sheet.column.halves();
        let lists = &fields[controls.len()..controls.len() + run];
        let (first, second) = lists.split_at(run.div_ceil(2));
        controls.extend(first.iter().map(|field| make_control(sheet.dialog, &left, field)));
        controls.extend(second.iter().map(|field| make_control(sheet.dialog, &right, field)));
    }
    controls
}

/// Shows the form until it's cancelled (None) or OK is pressed and `check` finds nothing wrong with it. What's
/// wrong is said in a message, then its field has the focus.
pub fn show(parent: &impl WxWidget, title: &str, intro: &str, ok_text: &str, fields: Vec<Field>, check: impl Fn(&[Field]) -> Result<(), Problem> + 'static) -> Option<Vec<Field>> {
    let sheet = Sheet::new(parent, title);
    let dialog = sheet.dialog;
    sheet.column.about(intro);
    let controls = make_controls(&sheet, &fields);
    for (control, field) in controls.iter().zip(&fields) {
        let Some((list, used)) = field.used_when else { continue };
        let Control::Choice(choice) = controls[list] else { continue };
        let control = control.clone();
        let show_use = move || control.enable(used(choice.get_selection().unwrap_or(0) as usize));
        show_use();
        choice.on_selection_changed(move |_| show_use());
    }

    let ok = Button::builder(&dialog).with_id(ID_OK).with_label(ok_text).build();
    let cancel = Button::builder(&dialog).with_id(ID_CANCEL).with_label(&t("Cancel")).build();
    ok.set_default();
    dialog.set_escape_id(ID_CANCEL);
    sheet.fit(&[&ok, &cancel]);

    let fields = Rc::new(RefCell::new(fields));
    let filled = fields.clone();
    let caption = title.to_string();
    ok.on_click(move |_| {
        let mut fields = filled.borrow_mut();
        for (field, control) in fields.iter_mut().zip(&controls) {
            control.read(field);
        }
        let too_long = fields.iter().enumerate().find_map(|(at, field)| field.too_long().map(|why| (at, why)));
        match too_long.map_or_else(|| check(&fields), Err) {
            Ok(()) => dialog.end_modal(ID_OK),
            Err((at, problem)) => {
                dialogs::problem(&dialog, &problem, &caption);
                controls[at].set_focus();
            }
        }
    });

    sheet.column.focus_first();
    let accepted = dialog.show_modal() == ID_OK;
    dialog.destroy();
    accepted.then(|| fields.take())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_is_read_without_the_spaces_around_it_unless_asked_for_as_typed() {
        let field = Field::line("_Title prefix (optional)", "Live ", 50);
        assert_eq!((field.text().as_str(), field.typed()), ("Live", "Live "));
    }

    #[test]
    fn problems_are_named_in_tin_pan_1s_words() {
        assert_eq!(Field::line("_Title", "long", 3).too_long(), Some("Title is 4 characters. The limit is 3.".into()));
        assert_eq!(Field::line("_Title", " abc ", 3).too_long(), None, "the spaces around it aren't sent");
        assert_eq!(Field::line("_Title", "long", 0).too_long(), None, "0 is no limit");
    }

    #[test]
    fn a_needed_text_is_asked_for_by_its_field() {
        let check = needs(1, "Give it a name.".into());
        let fields = |name| [Field::check("_Public", true), Field::line("_Name", name, 0)];
        assert_eq!(check(&fields(" ")), Err((1, "Give it a name.".to_string())));
        assert_eq!(check(&fields("Rain")), Ok(()));
    }
}
