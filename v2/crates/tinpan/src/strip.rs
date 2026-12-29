//! What the main window shows whatever tab is open: under the tabs the playing song, how far in it is, the playback
//! buttons and the volume; and in the status bar the list on screen, the songs being made and the credits left.
//! `App::show_state` compares it all with what's there twice a second, so nothing else has to remember to, and only
//! changes what differs. None of it speaks: F3 says the playing song, F2 the credits.

use std::cell::Cell;
use std::rc::Rc;

use tinpan_core::clip::format_time;
use tinpan_core::i18n::{plural, t, tf};
use wxdragon::prelude::*;

use crate::commands::Action;
use crate::form::wx_label;
use crate::layout::{BESIDE, EDGE, NumberSlider, drawing, set_bold};
use crate::net::speed::NORMAL;
use crate::pages::command_button;
use crate::views::{LIBRARY, ViewKey};
use crate::{App, with_app};

/// wxST_NO_AUTORESIZE and wxST_ELLIPSIZE_END, which the toolkit's text styles don't name: the text keeps its place,
/// and a long title ends in "...".
const KEEPS_ITS_PLACE: i64 = 0x0001 | 0x0010;

/// A line of text whose words change while it's on screen.
pub fn changing_text(parent: &impl WxWidget) -> StaticText {
    StaticText::builder(parent).with_style(StaticTextStyle::from_bits_retain(KEEPS_ITS_PLACE)).build()
}

/// Changes a text's words, when they differ, so it isn't drawn again for nothing. `label` is in the toolkit's
/// spelling, with a real "&" doubled.
fn show(text: &StaticText, label: &str) {
    if text.get_label() != label {
        text.set_label(label);
    }
}

/// How far into the song it is, as a line that fills up. A click on it goes to that place.
#[derive(Clone)]
struct ProgressLine {
    panel: Panel,
    /// From 0 to 1.
    part: Rc<Cell<f64>>,
}

impl ProgressLine {
    fn new(parent: &impl WxWidget) -> Self {
        let panel = drawing(parent);
        panel.set_min_size(Size::new(-1, parent.from_dip_int(14)));
        panel.set_background_style(BackgroundStyle::Paint);
        let part = Rc::new(Cell::new(0.0));
        let line = Self { panel, part };
        let drawn = line.clone();
        panel.on_paint(move |_| drawn.draw());
        panel.on_size(move |event| {
            panel.refresh(false, None);
            event.skip(true);
        });
        panel.on_mouse_left_down(move |event| {
            let WindowEventData::MouseButton(button) = event else { return };
            let width = panel.get_client_size().width.max(1);
            if let Some(at) = button.get_position() {
                with_app(|app| app.seek_to_part(f64::from(at.x) / f64::from(width)));
            }
        });
        line
    }

    fn draw(&self) {
        let dc = AutoBufferedPaintDC::new(&self.panel);
        dc.set_background(self.panel.get_background_color());
        dc.clear();
        let size = self.panel.get_client_size();
        let thick = self.panel.from_dip_int(4);
        let top = (size.height - thick) / 2;
        let bar = |colour: Colour, width| {
            dc.set_pen(colour, 1, PenStyle::Transparent);
            dc.set_brush(colour, BrushStyle::Solid);
            dc.draw_rounded_rectangle(0, top, width, thick, f64::from(thick) / 2.0);
        };
        // A quarter of the way from the background to the text, so it shows on light and on dark.
        bar(between(self.panel.get_background_color(), SystemSettings::get_colour(SystemColour::WindowText)), size.width);
        let filled = (f64::from(size.width) * self.part.get()).round() as i32;
        if filled > 0 {
            bar(SystemSettings::get_colour(SystemColour::Highlight), filled.max(thick));
        }
    }

    fn show(&self, part: f64) {
        let part = part.clamp(0.0, 1.0);
        if self.part.replace(part) != part {
            self.panel.refresh(false, None);
        }
    }
}

pub struct Strip {
    window: Panel,
    title: StaticText,
    /// "Playing, 1:04 of 3:07"; hidden while nothing plays.
    place: StaticText,
    line: ProgressLine,
    play_pause: Button,
    pub volume: NumberSlider,
    status: StatusBar,
}

/// The playing song, as the strip shows it.
struct Now {
    title: String,
    place: String,
    /// How far in, from 0 to 1.
    part: f64,
    playing: bool,
}

/// The strip under the tabs, and the frame's status bar.
pub fn build(frame: &Frame, window: &Panel, volume_now: f32) -> (Strip, BoxSizer) {
    let dip = |size| window.from_dip_int(size);
    let line = ProgressLine::new(window);
    let title = changing_text(window);
    set_bold(&title, 1);
    let place = changing_text(window);
    let button = |label: &str, action| command_button(window, label, action);
    let previous = button(&t("Previous"), Action::Previous);
    // As wide as the wider of its two words.
    let play_pause = button(&t("Pause"), Action::PlayPause);
    let widest = play_pause.get_best_size().width;
    play_pause.set_label(&t("Play"));
    play_pause.set_min_size(Size::new(play_pause.get_best_size().width.max(widest), -1));
    let stop = button(&t("Stop"), Action::Stop);
    let next = button(&t("Next"), Action::Next);
    let volume_label = StaticText::builder(window).with_label(&wx_label("_Volume")).build();
    let volume = NumberSlider::new(window, (volume_now * 100.0).round() as i32);
    volume.on_change(|value| with_app(|app| app.set_volume_from_slider(value)));

    let texts = BoxSizer::builder(Orientation::Vertical).build();
    texts.add(&title, 0, SizerFlag::Expand, 0);
    texts.add(&place, 0, SizerFlag::Expand | SizerFlag::Top, dip(2));
    // Room for both lines even while there's only one, so nothing moves when a song starts or stops.
    let room = BoxSizer::builder(Orientation::Vertical).build();
    room.add_spacer(title.get_char_height() + dip(2) + place.get_char_height());
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    row.add_sizer(&room, 0, SizerFlag::empty(), 0);
    row.add_sizer(&texts, 1, SizerFlag::AlignCenterVertical | SizerFlag::Right, dip(EDGE));
    for button in [&previous, &play_pause, &stop, &next] {
        row.add(button, 0, SizerFlag::AlignCenterVertical | SizerFlag::Right, dip(BESIDE));
    }
    row.add(&volume_label, 0, SizerFlag::AlignCenterVertical | SizerFlag::Left | SizerFlag::Right, dip(BESIDE));
    row.add_sizer(&volume.row(), 0, SizerFlag::AlignCenterVertical, 0);
    let body = BoxSizer::builder(Orientation::Vertical).build();
    body.add(&line.panel, 0, SizerFlag::Expand | SizerFlag::Bottom, dip(4));
    body.add_sizer(&row, 0, SizerFlag::Expand, 0);

    // wxSTB_DEFAULT_STYLE: a grip in the corner, and texts too long for their part end in "...".
    const STATUS_STYLE: i64 = 0x0010 | 0x0020 | 0x0100 | 0x0001_0000;
    let status = frame.create_status_bar(3, STATUS_STYLE, ID_ANY as Id, "statusBar");
    status.set_status_widths(&[-3, -2, -2]);
    (Strip { window: *window, title, place, line, play_pause, volume, status }, body)
}

/// The colour a quarter of the way from the first to the second.
fn between(from: Colour, to: Colour) -> Colour {
    let mix = |a: u8, b: u8| ((u16::from(a) * 3 + u16::from(b)) / 4) as u8;
    Colour::rgb(mix(from.r, to.r), mix(from.g, to.g), mix(from.b, to.b))
}

impl App {
    /// Brings the strip, the status bar and the headings over the songs up to date.
    pub(crate) fn show_state(&self) {
        let now = self.now();
        let strip = &self.strip;
        show(&strip.title, &now.title.replace('&', "&&"));
        show(&strip.place, &now.place);
        if strip.place.is_shown() == now.place.is_empty() {
            strip.place.show(!now.place.is_empty());
            strip.window.layout();
        }
        strip.line.show(now.part);
        let press = if now.playing { t("Pause") } else { t("Play") };
        if strip.play_pause.get_label() != press {
            strip.play_pause.set_label(&press);
        }
        for (part, text) in [self.list_text(), self.making_text(), self.credits_left_text()].iter().enumerate() {
            strip.status.set_status_text(text, part);
        }
        for section in &self.sections {
            let view = section.view();
            // "Songs" are your songs; every other list is named.
            let heading = if view.key == ViewKey::Library { t("_Songs") } else { tf("_Songs: {0}", &[&view.title_name()]) };
            show(&section.heading, &wx_label(&heading));
        }
    }

    fn now(&self) -> Now {
        if let Some(clip) = &self.playing {
            let place = self.place_in_song();
            let paused = self.player.is_paused();
            let total = self.player.total().map(|total| total.as_secs_f64()).filter(|total| *total > 0.0);
            return Now {
                title: clip.display_title(),
                place: if paused { tf("Paused, {0}", &[&place]) } else { tf("Playing, {0}", &[&place]) },
                part: total.map_or(0.0, |total| self.player.position().as_secs_f64() / total),
                playing: !paused,
            };
        }
        let coming = self.wanted.as_deref().map(|id| self.web_song.as_ref().filter(|song| song.id == id).cloned().or_else(|| self.find_song(id)));
        match coming {
            Some(song) => Now { title: song.map(|song| song.display_title()).unwrap_or_default(), place: t("Loading"), part: 0.0, playing: false },
            None => Now { title: t("Nothing playing."), place: String::new(), part: 0.0, playing: false },
        }
    }

    /// "1:04 of 3:07", or only the first when the length isn't known; then the speed when it isn't the song's own.
    pub(crate) fn place_in_song(&self) -> String {
        let at = format_time(self.player.position().as_secs_f64());
        let place = match self.player.total() {
            Some(total) => tf("{0} of {1}", &[&at, &format_time(total.as_secs_f64())]),
            None => at,
        };
        match self.player.speed() {
            NORMAL => place,
            percent => tf("{0}, speed {1}%", &[&place, &percent]),
        }
    }

    /// What's in the list on screen, and how many of its songs are marked; empty on the pages without lists.
    fn list_text(&self) -> String {
        let view = self.shown();
        if !self.signed_in && view.key.is_on_suno() {
            return t("Not signed in.");
        }
        if usize::try_from(self.notebook.selection()).ok() != Some(self.tab()) || !view.loaded {
            return String::new();
        }
        let mut text = if self.tab() == LIBRARY && view.key == ViewKey::Library { self.library_count_text() } else { self.view_count_text(view) };
        if view.key == ViewKey::Library && self.has_more {
            text = format!("{text} {}", t("More load at the end of the list."));
        }
        match view.marked_count() {
            0 => text,
            n => format!("{text} {}", tf("{0} marked.", &[&n])),
        }
    }

    fn making_text(&self) -> String {
        let songs = match self.watching.len() {
            0 => None,
            n => Some(plural(n as i64, "Making {0} song", "Making {0} songs")),
        };
        let stems = self.making_stems.as_ref().map(|making| making.text());
        [songs, stems].into_iter().flatten().collect::<Vec<_>>().join(". ")
    }

    fn credits_left_text(&self) -> String {
        self.billing.as_ref().map(|billing| billing.credits_left_text()).unwrap_or_default()
    }
}
