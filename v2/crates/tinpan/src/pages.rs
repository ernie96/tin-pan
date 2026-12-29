//! The main window's layout: tabs for Suno's sections, each with its views list (as in fedra) and the
//! chosen view's songs, and below them the playing song, the playback buttons and the volume (strip.rs).
//!
//! The page buttons run the same commands as the menus and, as in Tin Pan 1, are reached by their Alt
//! letters or the mouse, not by Tab. Controls are made in Tab order (search box, views, songs, volume)
//! and placed by the sizers, so each label's Alt letter moves to its own control and NVDA names each
//! control after its label.

use quiet_list::{QuietList, Step};
use tinpan_core::i18n::t;
use wxdragon::prelude::*;

use crate::commands::Action;
use crate::form::wx_label;
use crate::account_page::{self, AccountPage};
use crate::layout::{BESIDE, heading, set_bold};
use crate::settings_page::{self, SettingsPage};
use crate::strip::{self, Strip, changing_text};
use crate::views::{DISCOVER, LIBRARY, Section, View, ViewKey};
use crate::{App, LIST_SEEK_SECONDS, with_app};

pub struct Layout {
    pub notebook: Notebook,
    pub sections: Vec<Section>,
    pub search_box: TextCtrl,
    pub strip: Strip,
    pub account: AccountPage,
    pub settings: SettingsPage,
}

/// A button that runs a command, reached by its Alt letter or the mouse, not by Tab.
pub(crate) fn command_button(parent: &impl WxWidget, label: &str, action: Action) -> Button {
    let button = Button::builder(parent).with_label(label).build();
    button.disable_focus_from_keyboard();
    button.on_click(move |_| with_app(|app| app.run_from_button(action)));
    button
}

/// The space around a page's content and between its parts, in pixels at 100% scaling.
const AROUND: i32 = 10;
/// Between a heading and its list.
const UNDER: i32 = 6;

/// A page's buttons, in a row along its top.
fn button_row(page: &Panel, buttons: &[(&str, Action)]) -> BoxSizer {
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    for (label, action) in buttons {
        row.add(&command_button(page, &wx_label(label), *action), 0, SizerFlag::Right, page.from_dip_int(BESIDE));
    }
    row
}

/// The views list and the song list, side by side, made in that Tab order.
fn views_and_songs(page: &Panel, tab: usize, views: Vec<View>) -> (Section, BoxSizer) {
    let dip = |size| page.from_dip_int(size);
    let views_label = heading(page, &wx_label("L_ists"));
    let selector = ListBox::builder(page).build();
    // Which list's songs they are is added as it changes (App::show_state).
    let songs_heading = changing_text(page);
    songs_heading.set_label(&wx_label("_Songs"));
    set_bold(&songs_heading, 3);
    let list = QuietList::new(page, &t("Songs"));

    let left = BoxSizer::builder(Orientation::Vertical).build();
    left.add(&views_label, 0, SizerFlag::Bottom, dip(UNDER));
    left.add(&selector, 1, SizerFlag::Expand, 0);
    let right = BoxSizer::builder(Orientation::Vertical).build();
    right.add(&songs_heading, 0, SizerFlag::Expand | SizerFlag::Bottom, dip(UNDER));
    right.add(&list, 1, SizerFlag::Expand, 0);
    let body = BoxSizer::builder(Orientation::Horizontal).build();
    body.add_sizer(&left, 1, SizerFlag::Expand | SizerFlag::Right, dip(AROUND));
    body.add_sizer(&right, 3, SizerFlag::Expand, 0);

    selector.on_selection_changed(move |event| {
        if let Some(index) = event.get_selection().and_then(|i| usize::try_from(i).ok()) {
            with_app(|app| app.view_chosen(tab, index));
        }
    });
    // The key hook, not key-down: on Windows the page's dialog handling takes Enter and Escape before a plain
    // list sees them.
    selector.on_char_hook(move |event| {
        let WindowEventData::Keyboard(ref key) = event else { return };
        let handled = match (key.control_down(), key.get_key_code()) {
            (false, Some(WXK_RETURN | WXK_NUMPAD_ENTER)) => {
                with_app(App::open_chosen_view);
                true
            }
            (false, Some(WXK_DELETE)) => {
                with_app(App::delete_view);
                true
            }
            // The Applications key or Shift+F10: what can be done with the chosen list.
            (false, Some(WXK_WINDOWS_MENU)) => {
                with_app(App::lists_context_menu);
                true
            }
            (false, Some(WXK_F10)) if key.shift_down() => {
                with_app(App::lists_context_menu);
                true
            }
            (false, Some(WXK_ESCAPE)) => {
                with_app(|app| app.notebook.set_focus());
                true
            }
            (true, Some(WXK_BACK)) if cfg!(target_os = "macos") => {
                with_app(App::delete_view);
                true
            }
            (true, Some(code)) => tab_key(code),
            _ => false,
        };
        event.skip(!handled);
    });
    attach_song_keys(&list);

    let section = Section { views, shown: 0, selector, heading: songs_heading, list };
    section.show_titles();
    (section, body)
}

/// Ctrl+1 and Ctrl+2: the tabs, from anywhere in a page. Ctrl+3: Trending, as in Tin Pan 1.
fn tab_key(code: i32) -> bool {
    match u8::try_from(code) {
        Ok(b'1') => with_app(|app| app.show_tab(LIBRARY)),
        Ok(b'2') => with_app(|app| app.show_tab(DISCOVER)),
        Ok(b'3') => with_app(|app| app.run_from_button(Action::Trending)),
        _ => return false,
    }
    true
}

/// The song list's own keys, as Tin Pan 1's lists have them. The list leaves Enter to the app.
fn attach_song_keys(list: &QuietList<String>) {
    list.on_activate(|| with_app(App::play_selected));
    list.on_space(|| with_app(App::play_pause));
    list.on_selection_changed(|| {
        with_app(|app| {
            app.selection_changed();
            app.cue_selection();
        });
    });
    list.on_context_menu(|| with_app(App::song_context_menu));
    list.on_key_down(|event| {
        let WindowEventData::Keyboard(key) = event else { return false };
        if key.alt_down() {
            return false;
        }
        let code = key.get_key_code();
        if key.shift_down() {
            // Shift+Up and Shift+Down mark songs as they move (marks.rs).
            let step = match code {
                Some(WXK_UP | WXK_NUMPAD_UP) if !key.control_down() => Step::Up,
                Some(WXK_DOWN | WXK_NUMPAD_DOWN) if !key.control_down() => Step::Down,
                _ => return false,
            };
            with_app(|app| app.mark_step(step));
            return true;
        }
        if key.control_down() {
            return match code {
                Some(WXK_SPACE) => {
                    with_app(App::toggle_mark);
                    true
                }
                Some(c) if c == i32::from(b'A') => {
                    with_app(App::mark_all);
                    true
                }
                // A Mac's Delete key is Backspace; Cmd+Delete moves to the trash there, as in the Finder.
                Some(WXK_BACK) if cfg!(target_os = "macos") => {
                    with_app(App::delete_key);
                    true
                }
                Some(WXK_UP) => {
                    with_app(|app| app.playlist_key(-1));
                    true
                }
                Some(WXK_DOWN) => {
                    with_app(|app| app.playlist_key(1));
                    true
                }
                Some(c) => tab_key(c),
                None => false,
            };
        }
        let seconds = match code {
            Some(WXK_RETURN | WXK_NUMPAD_ENTER) => {
                with_app(App::play_selected);
                return true;
            }
            Some(WXK_DELETE) => {
                with_app(App::delete_key);
                return true;
            }
            // Escape clears the marks first, then goes back to the lists.
            Some(WXK_ESCAPE) => {
                with_app(|app| {
                    if !app.clear_marks() {
                        app.section().selector.set_focus();
                    }
                });
                return true;
            }
            Some(WXK_LEFT) => -LIST_SEEK_SECONDS,
            Some(WXK_RIGHT) => LIST_SEEK_SECONDS,
            _ => return false,
        };
        let mut handled = false;
        with_app(|app| handled = app.seek(seconds));
        handled
    });
}

pub fn build(frame: &Frame, volume_now: f32, config: &tinpan_core::config::AppConfig) -> Layout {
    let window = Panel::builder(frame).build();
    let dip = |size| window.from_dip_int(size);
    let notebook = Notebook::builder(&window).build();
    // A page: its buttons, then the rest of it, which takes the height left.
    let fill = |page: &Panel, buttons: BoxSizer, search: Option<BoxSizer>, body: BoxSizer| {
        let sides = SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right | SizerFlag::Bottom;
        let whole = BoxSizer::builder(Orientation::Vertical).build();
        whole.add_sizer(&buttons, 0, SizerFlag::All, dip(AROUND));
        if let Some(search) = search {
            whole.add_sizer(&search, 0, sides, dip(AROUND));
        }
        whole.add_sizer(&body, 1, sides, dip(AROUND));
        page.set_sizer(whole, true);
    };

    // ── Library: your songs and your playlists ──
    let library = Panel::builder(&notebook).build();
    let search_label = StaticText::builder(&library).with_label(&wx_label("Searc_h")).build();
    let search_box = TextCtrl::builder(&library).with_style(TextCtrlStyle::ProcessEnter).build();
    let search_button = command_button(&library, &t("Search"), Action::SearchNow);
    let clear_button = command_button(&library, &t("Clear search"), Action::ClearSearch);
    let buttons = button_row(&library, &[("_New song...", Action::NewSong), ("_Upload...", Action::UploadSong), ("_Refresh", Action::Refresh), ("_Filters...", Action::Filters), ("Download a_ll...", Action::DownloadAll)]);
    let search = BoxSizer::builder(Orientation::Horizontal).build();
    search.add(&search_label, 0, SizerFlag::AlignCenterVertical | SizerFlag::Right, dip(BESIDE));
    search.add(&search_box, 1, SizerFlag::AlignCenterVertical, 0);
    for button in [&search_button, &clear_button] {
        search.add(button, 0, SizerFlag::AlignCenterVertical | SizerFlag::Left, dip(BESIDE));
    }
    let (library_section, body) = views_and_songs(&library, LIBRARY, vec![View::new(ViewKey::Library, t("Songs")), View::new(ViewKey::Liked, t("Liked songs")), View::new(ViewKey::Recent, t("Listen history")), View::new(ViewKey::Downloaded, t("Downloaded songs"))]);
    fill(&library, buttons, Some(search), body);

    // ── Discover: Suno's own lists ──
    let discover = Panel::builder(&notebook).build();
    let buttons = button_row(&discover, &[("Searc_h Suno...", Action::SearchSuno), ("Find a _creator...", Action::FindCreator), ("_Open a Suno link...", Action::OpenLink), ("_Refresh", Action::Refresh)]);
    let (discover_section, body) = views_and_songs(&discover, DISCOVER, crate::discover::first_views());
    fill(&discover, buttons, None, body);

    notebook.add_page(&library, &t("Library"), true, None);
    notebook.add_page(&discover, &t("Discover"), false, None);
    let account = account_page::build(&notebook);
    notebook.add_page(&account.panel, &t("Account"), false, None);
    let settings = settings_page::build(&notebook, config);
    notebook.add_page(&settings.panel, &t("Settings"), false, None);
    notebook.on_page_changed(|event| {
        if let Some(tab) = event.get_selection().and_then(|i| usize::try_from(i).ok()) {
            with_app(|app| app.tab_shown(tab));
        }
    });

    let (strip, playing) = strip::build(frame, &window, volume_now);
    let outer = BoxSizer::builder(Orientation::Vertical).build();
    outer.add(&notebook, 1, SizerFlag::Expand | SizerFlag::All, dip(UNDER));
    outer.add_sizer(&playing, 0, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right | SizerFlag::Bottom, dip(AROUND));
    window.set_sizer(outer, true);
    // The frame gave the window its size when the status bar was made, before there was anything to lay out.
    window.layout();

    Layout { notebook, sections: vec![library_section, discover_section], search_box, strip, account, settings }
}
