//! How Tin Pan's windows are laid out, in one place so they all look and read alike: the space around and
//! between controls, a label over each control, groups in a titled frame, numbers beside sliders, and windows
//! as big as what's in them.
//!
//! Controls are made in Tab order, each just after its label, because a screen reader names a control after
//! the text before it, and the label's Alt letter moves to the control after it. When a window opens, a screen
//! reader also reads out every text in it that isn't a control's label. So sections are titled frames (read when
//! you enter one), and a slider's number is drawn, not a text of its own: the slider says it already.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use tinpan_core::i18n::t;
use wxdragon::prelude::*;

use crate::form::wx_label;

/// Space around a window's content, in pixels at 100% scaling, as all of these are.
pub const EDGE: i32 = 16;
/// Between one control and the next.
const GAP: i32 = 12;
/// Between a label and its control.
const NEAR: i32 = 4;
/// Between controls side by side.
pub const BESIDE: i32 = 8;
/// A form's width when nothing in it needs more; longer labels wrap at it.
const WIDE: i32 = 540;
/// The least width of a list you choose from, and of a button at the bottom of a window.
const CHOICE_WIDTH: i32 = 280;
const BUTTON_WIDTH: i32 = 90;

/// How big a text to read line by line is to start with; its window can be made larger.
pub const TEXT_SIZE: Size = Size { width: 660, height: 420 };

/// Puts focus on a control once its window is shown.
type Focus = Box<dyn Fn()>;

/// A paragraph at the top of a form: a read-only box, so it can be reached and read again with the keyboard. Its
/// height is set once the form's width is known.
type Paragraph = (TextCtrl, String);

/// The controls of a form that scrolls.
pub type Fields = Column<ScrolledWindow>;

/// Controls one under the other. What's added first is reached first with Tab.
pub struct Column<P> {
    panel: P,
    sizer: BoxSizer,
    /// Half as wide as the window, beside another column.
    half: bool,
    started: Cell<bool>,
    first: Rc<RefCell<Option<Focus>>>,
    paragraphs: Rc<RefCell<Vec<Paragraph>>>,
}

impl<P: WxWidget + Copy + 'static> Column<P> {
    /// The whole of a panel, with space around it.
    pub fn new(panel: P) -> Self {
        let around = BoxSizer::builder(Orientation::Vertical).build();
        let sizer = BoxSizer::builder(Orientation::Vertical).build();
        around.add_sizer(&sizer, 1, SizerFlag::Expand | SizerFlag::All, panel.from_dip_int(EDGE));
        panel.set_sizer(around, true);
        Self { panel, sizer, half: false, started: Cell::new(false), first: Rc::default(), paragraphs: Rc::default() }
    }

    fn within(&self, half: bool) -> Self {
        let sizer = BoxSizer::builder(Orientation::Vertical).build();
        Self { panel: self.panel, sizer, half, started: Cell::new(false), first: self.first.clone(), paragraphs: self.paragraphs.clone() }
    }

    fn dip(&self, size: i32) -> i32 {
        self.panel.from_dip_int(size)
    }

    /// The space before the next control; none before the first.
    fn space(&self, size: i32) {
        if self.started.replace(true) {
            self.sizer.add_spacer(self.dip(size));
        }
    }

    /// What controls made elsewhere have as their parent.
    pub fn panel(&self) -> P {
        self.panel
    }

    /// Adds a control made elsewhere under its label, as wide as the column; `stretch` shares out the height left over.
    pub fn add(&self, widget: &impl WxWidget, stretch: i32) {
        self.sizer.add(widget, stretch, SizerFlag::Expand, 0);
    }

    /// Controls that belong together, in a frame with a title.
    pub fn group(&self, title: &str) -> Self {
        self.group_named(&t(title))
    }

    /// A group whose title is shown as it is: a site's own words.
    pub fn group_named(&self, title: &str) -> Self {
        self.space(GAP);
        let frame = StaticBoxSizerBuilder::new_with_label(Orientation::Vertical, &self.panel, &title.replace('&', "&&")).build();
        if let Some(box_) = frame.get_static_box() {
            set_bold(&box_, 0);
        }
        let inside = self.within(self.half);
        frame.add_sizer(&inside.sizer, 1, SizerFlag::Expand | SizerFlag::All, self.dip(10));
        self.sizer.add_sizer(&frame, 0, SizerFlag::Expand, 0);
        inside
    }

    /// Two columns of the same width. Fill the left one first, so Tab goes down it and then down the right one.
    pub fn halves(&self) -> (Self, Self) {
        self.space(GAP);
        let (left, right) = (self.within(true), self.within(true));
        let row = BoxSizer::builder(Orientation::Horizontal).build();
        row.add_sizer(&left.sizer, 1, SizerFlag::Expand | SizerFlag::Right, self.dip(EDGE));
        row.add_sizer(&right.sizer, 1, SizerFlag::Expand, 0);
        self.sizer.add_sizer(&row, 0, SizerFlag::Expand, 0);
        (left, right)
    }

    /// Controls beside each other.
    pub fn row(&self) -> Row<P> {
        self.space(GAP);
        self.row_under()
    }

    /// Controls beside each other, for the label just made.
    pub fn row_under(&self) -> Row<P> {
        let sizer = BoxSizer::builder(Orientation::Horizontal).build();
        self.sizer.add_sizer(&sizer, 0, SizerFlag::Expand, 0);
        Row { panel: self.panel, sizer, started: Cell::new(false), first: self.first.clone() }
    }

    /// The first control that takes the keyboard gets the focus when the window opens (`focus_first`).
    pub fn starts_on(&self, focus: impl Fn() + 'static) {
        self.first.borrow_mut().get_or_insert_with(|| Box::new(focus));
    }

    pub fn focus_first(&self) {
        if let Some(focus) = self.first.borrow().as_ref() {
            focus();
        }
    }

    /// What the window is for, first in it; None when there's nothing to say about it.
    pub fn about(&self, text: &str) -> Option<TextCtrl> {
        if text.trim().is_empty() {
            return None;
        }
        self.label("About this");
        // Two lines, until it's fitted to the text.
        let paragraph = paragraph(&self.panel, text, 2);
        self.sizer.add(&paragraph, 0, SizerFlag::Expand, 0);
        self.paragraphs.borrow_mut().push((paragraph, text.to_string()));
        Some(paragraph)
    }

    /// The paragraphs get the lines they need at this width.
    fn fit_paragraphs(&self, width: i32) {
        for (box_, text) in self.paragraphs.borrow().iter() {
            fit_paragraph(box_, text, width);
        }
    }

    pub fn label(&self, text: &str) -> StaticText {
        self.label_shown(&wx_label(text))
    }

    /// A label whose words are shown as they are: translated already, or a site's own.
    pub fn label_named(&self, name: &str) -> StaticText {
        self.label_shown(&name.replace('&', "&&"))
    }

    fn label_shown(&self, text: &str) -> StaticText {
        self.space(GAP);
        let label = StaticText::builder(&self.panel).with_label(text).build();
        let widest = self.dip(if self.half { (WIDE - EDGE) / 2 } else { WIDE });
        if label.get_best_size().width > widest {
            label.wrap(widest);
        }
        self.sizer.add(&label, 0, SizerFlag::Bottom, self.dip(NEAR));
        label
    }

    /// A text box; more than one line makes it a multi-line box that tall.
    pub fn text(&self, label: &str, value: &str, lines: i32) -> TextCtrl {
        self.label(label);
        self.text_under(value, lines)
    }

    /// The text box for the label just made.
    pub fn text_under(&self, value: &str, lines: i32) -> TextCtrl {
        let text = text_box(&self.panel, value, lines, TextCtrlStyle::Default);
        self.sizer.add(&text, 0, SizerFlag::Expand, 0);
        self.starts_on(move || text.set_focus());
        text
    }

    /// A text box with a button beside it that fills it in.
    pub fn text_and_button(&self, label: &str, value: &str, button: &str) -> (TextCtrl, Button) {
        self.label(label);
        let text = text_box(&self.panel, value, 1, TextCtrlStyle::Default);
        let button = Button::builder(&self.panel).with_label(&wx_label(button)).build();
        let row = BoxSizer::builder(Orientation::Horizontal).build();
        row.add(&text, 1, SizerFlag::AlignCenterVertical, 0);
        row.add(&button, 0, SizerFlag::AlignCenterVertical | SizerFlag::Left, self.dip(BESIDE));
        self.sizer.add_sizer(&row, 0, SizerFlag::Expand, 0);
        self.starts_on(move || text.set_focus());
        (text, button)
    }

    /// A time box: seconds, or minutes and seconds like 2:30.
    pub fn time(&self, label: &str, seconds: Option<f64>) -> TextCtrl {
        self.label(label);
        let shown = seconds.map(|s| tinpan_core::clip::format_time(s.floor())).unwrap_or_default();
        let text = text_box(&self.panel, &shown, 1, TextCtrlStyle::Default);
        text.set_min_size(Size::new(self.dip(120), -1));
        self.sizer.add(&text, 0, SizerFlag::AlignLeft, 0);
        self.starts_on(move || text.set_focus());
        text
    }

    pub fn choice(&self, label: &str, items: Vec<String>, selected: usize) -> Choice {
        self.label(label);
        self.choice_under(items, selected)
    }

    /// The list to choose from for the label just made.
    pub fn choice_under(&self, items: Vec<String>, selected: usize) -> Choice {
        let choice = Choice::builder(&self.panel).with_choices(items).build();
        choice.set_selection(selected as u32);
        if self.half {
            self.sizer.add(&choice, 0, SizerFlag::Expand, 0);
        } else {
            choice.set_min_size(Size::new(choice.get_best_size().width.max(self.dip(CHOICE_WIDTH)), -1));
            self.sizer.add(&choice, 0, SizerFlag::AlignLeft, 0);
        }
        self.starts_on(move || choice.set_focus());
        choice
    }

    pub fn check(&self, label: &str, value: bool) -> CheckBox {
        self.check_shown(&wx_label(label), value)
    }

    fn check_shown(&self, label: &str, value: bool) -> CheckBox {
        self.space(BESIDE);
        let check = CheckBox::builder(&self.panel).with_label(label).build();
        check.set_value(value);
        self.sizer.add(&check, 0, SizerFlag::AlignLeft, 0);
        self.starts_on(move || check.set_focus());
        check
    }

    /// Tick boxes whose words are shown as they are: translated already, or a site's own names for things. More than
    /// a few go in three columns, reached line by line.
    pub fn checks<'a>(&self, boxes: impl ExactSizeIterator<Item = (&'a str, bool)>) -> Vec<CheckBox> {
        const ONE_COLUMN: usize = 8;
        if boxes.len() <= ONE_COLUMN {
            return boxes.map(|(name, value)| self.check_shown(&name.replace('&', "&&"), value)).collect();
        }
        let grid = FlexGridSizer::builder(0, 3).with_gap(self.panel.from_dip(Size::new(20, BESIDE))).build();
        let checks: Vec<CheckBox> = boxes
            .map(|(name, value)| {
                let check = CheckBox::builder(&self.panel).with_label(&name.replace('&', "&&")).build();
                check.set_value(value);
                grid.add(&check, 0, SizerFlag::AlignLeft, 0);
                self.starts_on(move || check.set_focus());
                check
            })
            .collect();
        self.space(BESIDE);
        self.sizer.add_sizer(&grid, 0, SizerFlag::Expand, 0);
        checks
    }

    /// A list to arrow through, on its first line, as big as its lines need within reason; it takes the height left over.
    pub fn list(&self, lines: &[String]) -> ListBox {
        const FEWEST: i32 = 5;
        const MOST: i32 = 18;
        let list = ListBox::builder(&self.panel).with_choices(lines.to_vec()).build();
        if !lines.is_empty() {
            list.set_selection(0_u32, true);
        }
        let rows = i32::try_from(lines.len()).unwrap_or(MOST).clamp(FEWEST, MOST);
        let width = list.get_best_size().width.clamp(self.dip(420), self.dip(760));
        list.set_min_size(Size::new(width, (list.get_char_height() + self.dip(2)) * rows + self.dip(8)));
        self.add(&list, 1);
        list
    }

    /// A 0 to 100 slider, and under it a box saying Suno chooses (`suno_chooses`), ticked to start. Moving the
    /// slider unticks it, so the number is sent; ticking it again leaves the choice to Suno.
    pub fn slider(&self, label: &str, suno_chooses: &str, start: i32) -> SunoSlider {
        self.label(label);
        let number = NumberSlider::new(&self.panel, start);
        let let_suno = CheckBox::builder(&self.panel).with_label(&t(suno_chooses)).build();
        let_suno.set_value(true);
        number.draw(move || let_suno.get_value());
        number.slider.on_slider(move |_| {
            let_suno.set_value(false);
            number.redraw();
        });
        let_suno.on_toggled(move |_| number.redraw());
        self.sizer.add_sizer(&number.row(), 0, SizerFlag::Expand, 0);
        self.sizer.add(&let_suno, 0, SizerFlag::Top, self.dip(NEAR));
        self.starts_on(move || number.set_focus());
        SunoSlider { number, let_suno }
    }

    /// A 0 to 100 slider on its own.
    pub fn plain_slider(&self, label: &str, start: i32) -> NumberSlider {
        self.label(label);
        let number = NumberSlider::new(&self.panel, start);
        number.on_change(|_| {});
        self.sizer.add_sizer(&number.row(), 0, SizerFlag::Expand, 0);
        self.starts_on(move || number.set_focus());
        number
    }

    /// A number from `min` to `max` to type or to change with Up and Down. For what isn't 0 to 100: a screen reader
    /// says a slider's place as a percentage, which would be a different number from the one shown.
    pub fn number(&self, label: &str, start: i32, min: i32, max: i32) -> SpinCtrl {
        self.label(label);
        let number = SpinCtrl::builder(&self.panel).with_range(min, max).with_initial_value(start).build();
        number.set_min_size(Size::new(self.dip(120), -1));
        self.sizer.add(&number, 0, SizerFlag::AlignLeft, 0);
        self.starts_on(move || number.set_focus());
        number
    }

}

impl Fields {
    /// For a column that's part of a page rather than a window: it scrolls when the page is too short for it, and its
    /// paragraphs follow the page's width.
    pub fn fill_page(self) {
        let panel = self.panel;
        panel.set_scroll_rate(0, self.dip(16));
        panel.on_size(move |event| {
            let width = panel.get_client_size().width - 2 * self.dip(EDGE);
            if width > 0 {
                self.fit_paragraphs(width);
            }
            // The scrolling panel lays its controls out after this.
            event.skip(true);
        });
    }
}

/// Controls beside each other, reached left to right.
pub struct Row<P> {
    panel: P,
    sizer: BoxSizer,
    started: Cell<bool>,
    first: Rc<RefCell<Option<Focus>>>,
}

impl<P: WxWidget + Copy + 'static> Row<P> {
    pub fn add(&self, widget: &impl WxWidget, stretch: i32) {
        let before = if self.started.replace(true) { self.panel.from_dip_int(BESIDE) } else { 0 };
        self.sizer.add(widget, stretch, SizerFlag::AlignCenterVertical | SizerFlag::Left, before);
    }

    pub fn button(&self, label: &str, run: impl Fn() + 'static) -> Button {
        let button = Button::builder(&self.panel).with_label(&wx_label(label)).build();
        button.on_click(move |_| run());
        self.add(&button, 0);
        self.first.borrow_mut().get_or_insert_with(|| Box::new(move || button.set_focus()));
        button
    }
}

/// A window made of a column that scrolls when it's too tall for the screen, over buttons that stay in sight.
pub struct Sheet {
    pub dialog: Dialog,
    pub column: Fields,
}

impl Sheet {
    pub fn new(parent: &impl WxWidget, title: &str) -> Self {
        let dialog = Dialog::builder(parent, title).with_style(DialogStyle::DefaultDialogStyle | DialogStyle::ResizeBorder).build();
        Self { dialog, column: Column::new(ScrolledWindow::builder(&dialog).build()) }
    }

    /// Puts the buttons under the column and gives the window the size of what's in it.
    pub fn fit(&self, buttons: &[&Button]) {
        let (dialog, panel) = (self.dialog, self.column.panel);
        let screen = |side| SystemSettings::get_metric(side, None);
        let edges = 2 * dialog.from_dip_int(EDGE);
        // As wide as the widest control asks for; the paragraphs then know how many lines they need.
        let width = panel.get_best_size().width.max(dialog.from_dip_int(WIDE) + edges).min(screen(SystemMetric::ScreenX) * 9 / 10);
        self.column.fit_paragraphs(width - edges);
        // Asked for before the panel can scroll: one that scrolls says it needs hardly any height.
        let height = panel.get_best_size().height;
        let tallest = screen(SystemMetric::ScreenY) * 7 / 10;
        panel.set_scroll_rate(0, dialog.from_dip_int(16));
        let bar = if height > tallest { dialog.from_dip_int(20) } else { 0 };
        panel.set_min_size(Size::new(width + bar, height.min(tallest)));

        let outer = BoxSizer::builder(Orientation::Vertical).build();
        outer.add(&panel, 1, SizerFlag::Expand, 0);
        add_buttons(&dialog, &outer, buttons);
        fit_dialog(&dialog, outer);
        // It can be made smaller by hand, but not until it's open: on Linux a window is fitted to what's in it once more
        // as it's shown, and would open that small.
        let least = dialog.from_dip(Size::new(300, 120));
        wxdragon::call_after(Box::new(move || panel.set_min_size(least)));
    }
}

/// The buttons at the bottom of a window, on its right.
pub fn add_buttons(dialog: &Dialog, outer: &BoxSizer, buttons: &[&Button]) {
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    for (i, button) in buttons.iter().enumerate() {
        button.set_min_size(Size::new(button.get_best_size().width.max(dialog.from_dip_int(BUTTON_WIDTH)), -1));
        row.add(*button, 0, SizerFlag::Left, if i == 0 { 0 } else { dialog.from_dip_int(BESIDE) });
    }
    outer.add_sizer(&row, 0, SizerFlag::AlignRight | SizerFlag::All, dialog.from_dip_int(EDGE));
}

/// A window the size of what's in it, in the middle of the one it belongs to.
pub fn fit_dialog(dialog: &Dialog, outer: BoxSizer) {
    dialog.set_sizer_and_fit(outer, true);
    dialog.set_min_size(dialog.from_dip(Size::new(340, 200)));
    dialog.centre();
}

/// A panel that's only drawn on, which Tab passes by. Telling it to take no focus is enough only on Linux: elsewhere the
/// toolkit doesn't listen to that for a panel, and stops at an empty one. It doesn't stop at one whose only control
/// can't take focus, so there's a hidden text in it.
pub fn drawing(parent: &impl WxWidget) -> Panel {
    let panel = Panel::builder(parent).with_style(PanelStyle::BorderNone).build();
    StaticText::builder(&panel).build().show(false);
    panel.set_can_focus(false);
    panel
}

/// A 0 to 100 slider with its number beside it.
#[derive(Clone, Copy)]
pub struct NumberSlider {
    slider: Slider,
    /// Draws the number. It has no name and takes no focus, so nothing says the number twice.
    shown: Panel,
}

impl NumberSlider {
    pub fn new(parent: &impl WxWidget, start: i32) -> Self {
        let slider = Slider::builder(parent).with_value(start).with_min_value(0).with_max_value(100).build();
        slider.set_min_size(Size::new(parent.from_dip_int(180), -1));
        let shown = drawing(parent);
        let size = shown.get_text_extent("100");
        shown.set_min_size(Size::new(size.width + parent.from_dip_int(4), size.height));
        Self { slider, shown }
    }

    /// The slider and its number.
    pub fn row(&self) -> BoxSizer {
        let row = BoxSizer::builder(Orientation::Horizontal).build();
        row.add(&self.slider, 1, SizerFlag::AlignCenterVertical, 0);
        row.add(&self.shown, 0, SizerFlag::AlignCenterVertical | SizerFlag::Left, self.shown.from_dip_int(BESIDE));
        row
    }

    /// Draws the number, in grey while `unused` says it isn't used.
    fn draw(self, unused: impl Fn() -> bool + 'static) {
        self.shown.set_background_style(BackgroundStyle::Paint);
        self.shown.on_paint(move |_| {
            let dc = AutoBufferedPaintDC::new(&self.shown);
            dc.set_background(self.shown.get_background_color());
            dc.clear();
            if let Some(font) = self.shown.get_font() {
                dc.set_font(&font);
            }
            dc.set_text_foreground(SystemSettings::get_colour(if unused() { SystemColour::GrayText } else { SystemColour::WindowText }));
            dc.draw_text(&self.value().to_string(), 0, 0);
        });
    }

    fn redraw(&self) {
        self.shown.refresh(false, None);
    }

    /// Runs `changed` with the number when the slider is moved.
    pub fn on_change(self, changed: impl Fn(i32) + 'static) {
        self.draw(|| false);
        self.slider.on_slider(move |_| {
            self.redraw();
            changed(self.value());
        });
    }

    pub fn value(&self) -> i32 {
        self.slider.get_value()
    }

    pub fn set_value(&self, value: i32) {
        self.slider.set_value(value);
        self.redraw();
    }

    pub fn set_focus(&self) {
        self.slider.set_focus();
    }
}

/// A 0 to 100 slider and its Let Suno choose box.
#[derive(Clone, Copy)]
pub struct SunoSlider {
    number: NumberSlider,
    let_suno: CheckBox,
}

impl SunoSlider {
    /// The number to send, or None when Suno chooses.
    pub fn value(&self) -> Option<f64> {
        (!self.let_suno.get_value()).then(|| f64::from(self.number.value()))
    }

    /// Shows this number, or leaves the choice to Suno.
    pub fn show(&self, value: Option<f64>) {
        self.let_suno.set_value(value.is_none());
        self.number.set_value(value.map_or(self.number.value(), |v| v.round() as i32));
    }
}

/// A single-line box, or one with this many lines.
pub fn text_box(parent: &impl WxWidget, value: &str, lines: i32, style: TextCtrlStyle) -> TextCtrl {
    let style = if lines > 1 { style | TextCtrlStyle::MultiLine } else { style };
    let text = TextCtrl::builder(parent).with_value(&box_lines(value)).with_style(style).build();
    if lines > 1 {
        text.set_min_size(Size::new(-1, text.get_char_height() * lines + parent.from_dip_int(8)));
    }
    text
}

/// A text with the line ends a box takes: Windows' own there, plain ones elsewhere, where a box would keep the
/// extra character and send it on.
pub fn box_lines(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    if cfg!(windows) { text.replace('\n', "\r\n") } else { text }
}

/// A read-only box that looks like a paragraph: no frame, on the window's own colour.
pub fn paragraph(parent: &impl WxWidget, text: &str, lines: i32) -> TextCtrl {
    // wxBORDER_NONE, which the text box's own styles don't name.
    let no_border = TextCtrlStyle::from_bits_retain(PanelStyle::BorderNone.bits());
    let box_ = text_box(parent, text, lines, TextCtrlStyle::ReadOnly | TextCtrlStyle::NoVScroll | no_border);
    if lines > 1 {
        // A box of several lines is white even when it's read-only. Both colours, so they go together whatever
        // Windows' colours change to later.
        box_.set_background_color(parent.get_background_color());
        box_.set_foreground_color(SystemSettings::get_colour(SystemColour::WindowText));
    }
    box_
}

/// Makes a paragraph as tall as its text needs at this width.
pub fn fit_paragraph(box_: &TextCtrl, text: &str, width: i32) {
    let margin = box_.from_dip_int(6);
    let lines = lines_at(text, width - margin, |words| box_.get_text_extent(words).width);
    box_.set_min_size(Size::new(-1, box_.get_char_height() * lines + margin));
}

/// How many lines a text takes at this width, broken between words.
fn lines_at(text: &str, width: i32, measure: impl Fn(&str) -> i32) -> i32 {
    text.lines()
        .map(|paragraph| {
            let (mut lines, mut line) = (1, String::new());
            for word in paragraph.split(' ') {
                let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
                if !line.is_empty() && measure(&longer) > width {
                    lines += 1;
                    line = word.to_string();
                } else {
                    line = longer;
                }
            }
            lines
        })
        .sum()
}

/// A page's or a list's title, larger and bold.
pub fn heading(parent: &impl WxWidget, label: &str) -> StaticText {
    let text = StaticText::builder(parent).with_label(label).build();
    set_bold(&text, 3);
    text
}

/// Bold, and this many points larger than the window's own size.
pub fn set_bold(widget: &impl WxWidget, larger: i32) {
    if let Some(mut font) = widget.get_font() {
        font.make_bold();
        font.set_point_size(font.get_point_size() + larger);
        widget.set_font(&font);
    }
}

#[cfg(test)]
mod tests {
    use super::lines_at;

    #[test]
    fn a_paragraph_gets_a_line_for_each_time_it_wraps() {
        // Each letter is one wide.
        let lines = |text, width| lines_at(text, width, |words| words.len() as i32);
        assert_eq!(lines("one two three", 20), 1);
        assert_eq!(lines("one two three", 7), 2, "one two / three");
        assert_eq!(lines("one two three", 3), 3, "a word longer than the line stays whole");
        assert_eq!(lines("one two\n\nthree", 20), 3, "its own line breaks count");
    }
}
