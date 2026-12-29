//! Tabs for Suno's sections, and in each a list of views on the left (as in fedra) with the chosen view's
//! songs on the right. The Library tab's views are your songs and each of your playlists; the Discover tab's
//! are Trending, From people you follow, Explore and its shelves, Contests, and the lists opened from a song
//! (discover.rs). A song carries on through the view it started from.

use quiet_list::{QuietList, Select};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use tinpan_core::clip::SunoClip;
use tinpan_core::downloaded::SongFile;
use tinpan_core::i18n::{plural, t, tf};
use tinpan_core::playlist::Playlist;
use wxdragon::prelude::*;

use crate::net::Command;
use crate::{App, speech};

pub const LIBRARY: usize = 0;
pub const DISCOVER: usize = 1;
/// Pages of their own, with no lists of songs.
pub const ACCOUNT: usize = 2;
pub const SETTINGS: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViewKey {
    /// Your songs, with the search and the filters.
    Library,
    /// The songs you liked, yours and other people's; in the Library tab, after your songs.
    Liked,
    /// The songs you played on Suno, newest first; in the Library tab, after the liked ones.
    Recent,
    /// The songs in the download folder (downloaded.rs); in the Library tab, after the listen history.
    Downloaded,
    Playlist(String),
    Trending,
    Following,
    /// Every song on Explore's shelves; each shelf is a view of its own after it.
    Explore,
    Shelf(String),
    Contests,
    /// Songs queued to play next (queue.rs).
    Queue,
    /// A list opened from a song or a creator (Similar songs and the like), until Delete closes it.
    Result(u32),
}

impl ViewKey {
    /// Whether its songs come from the account, so there's nothing in it while signed out.
    pub fn is_on_suno(&self) -> bool {
        !matches!(self, Self::Downloaded | Self::Queue)
    }
}

thread_local! {
    /// The playing song, and whether lists say "playing" after it (Settings, When a list reaches the playing song).
    static CUE: std::cell::RefCell<(Option<String>, bool)> = const { std::cell::RefCell::new((None, false)) };
}

pub fn set_cue(playing: Option<String>, says: bool) {
    CUE.set((playing, says));
}

pub struct View {
    pub key: ViewKey,
    pub title: String,
    pub songs: Vec<SunoClip>,
    pub loaded: bool,
    /// Lists of other people's songs say who made each one.
    pub with_creator: bool,
    /// For a playlist: its own details.
    pub playlist: Option<Playlist>,
    /// Rows said differently from the song (a contest's own text), by song id.
    pub labels: HashMap<String, String>,
    /// For a creator's songs: who they are, for About this creator.
    pub creator: Option<tinpan_core::discover::CreatorPage>,
    /// Songs marked with Ctrl+Space, Shift+arrows or Ctrl+A, by id; Song commands act on them all (marks.rs).
    pub marked: HashSet<String>,
    /// For Downloaded songs: the file each one plays from, by song id.
    pub files: HashMap<String, SongFile>,
}

impl View {
    /// A playlist's count and title, after its songs changed.
    pub fn recount(&mut self) {
        if let Some(p) = self.playlist.as_mut() {
            p.song_count = Some(self.songs.len() as i64);
            self.title = p.spoken_text();
        }
    }

    pub fn new(key: ViewKey, title: String) -> Self {
        let with_creator = !matches!(key, ViewKey::Library | ViewKey::Downloaded | ViewKey::Playlist(_));
        Self { key, title, songs: Vec::new(), loaded: false, with_creator, playlist: None, labels: HashMap::new(), creator: None, marked: HashSet::new(), files: HashMap::new() }
    }

    pub fn for_playlist(playlist: Playlist) -> Self {
        let mut view = Self::new(ViewKey::Playlist(playlist.id.clone()), playlist.spoken_text());
        view.playlist = Some(playlist);
        view
    }

    pub fn rows(&self) -> Vec<(String, String)> {
        self.songs
            .iter()
            .map(|s| {
                let mut label = match self.labels.get(&s.id) {
                    Some(label) => label.clone(),
                    None if self.with_creator => s.spoken_with_creator(),
                    None => s.spoken_text(),
                };
                if self.files.get(&s.id).is_some_and(|file| file.cleaned) {
                    label = format!("{label}, {}", t("cleaned up"));
                }
                if CUE.with_borrow(|(playing, says)| *says && playing.as_deref() == Some(s.id.as_str())) {
                    label = format!("{label}, {}", t("playing"));
                }
                if self.marked.contains(&s.id) {
                    label = format!("{label}, {}", t("marked"));
                }
                (s.id.clone(), label)
            })
            .collect()
    }
}

/// One tab: its views list and its song list.
pub struct Section {
    pub views: Vec<View>,
    pub shown: usize,
    pub selector: ListBox,
    /// Over the songs, with the chosen list's name.
    pub heading: StaticText,
    pub list: QuietList<String>,
}

impl Section {
    pub fn view(&self) -> &View {
        &self.views[self.shown.min(self.views.len() - 1)]
    }

    pub fn show_titles(&self) {
        self.selector.clear();
        for view in &self.views {
            self.selector.append(&view.title);
        }
        self.selector.set_selection(self.shown as u32, true);
    }

    pub fn refresh(&self, select: Select<String>) {
        self.list.update_labelled(self.view().rows(), select);
    }
}

impl App {
    /// The song tab in front; on the Account and Settings tabs, the Library's (the Song menu acts on its song).
    pub(crate) fn tab(&self) -> usize {
        usize::try_from(self.notebook.selection()).ok().filter(|t| *t < self.sections.len()).unwrap_or(LIBRARY)
    }

    pub(crate) fn section(&self) -> &Section {
        &self.sections[self.tab()]
    }

    pub(crate) fn list(&self) -> &QuietList<String> {
        &self.section().list
    }

    /// The view on screen.
    pub(crate) fn shown(&self) -> &View {
        self.section().view()
    }

    pub(crate) fn library(&mut self) -> &mut View {
        &mut self.sections[LIBRARY].views[0]
    }

    pub(crate) fn find_view(&self, key: &ViewKey) -> Option<&View> {
        self.sections.iter().flat_map(|s| s.views.iter()).find(|v| v.key == *key)
    }

    pub(crate) fn find_view_mut(&mut self, key: &ViewKey) -> Option<&mut View> {
        self.sections.iter_mut().flat_map(|s| s.views.iter_mut()).find(|v| v.key == *key)
    }

    /// A song in any view, by id.
    pub(crate) fn find_song(&self, id: &str) -> Option<SunoClip> {
        self.sections.iter().flat_map(|s| s.views.iter()).flat_map(|v| v.songs.iter()).find(|s| s.id == id).cloned()
    }

    /// Changes a song wherever it's shown.
    pub(crate) fn each_copy(&mut self, id: &str, mut change: impl FnMut(&mut SunoClip)) {
        for song in self.sections.iter_mut().flat_map(|s| s.views.iter_mut()).flat_map(|v| v.songs.iter_mut()).filter(|s| s.id == id) {
            change(song);
        }
    }

    /// Takes a song gone from Suno out of the lists. A downloaded one stays in Downloaded songs: its file is still there.
    pub(crate) fn remove_everywhere(&mut self, id: &str) {
        for view in self.sections.iter_mut().flat_map(|s| s.views.iter_mut()).filter(|v| v.key != ViewKey::Downloaded) {
            view.songs.retain(|s| s.id != id);
        }
    }

    /// Shows every tab's songs again after a change, keeping the place.
    pub(crate) fn refresh_rows(&self, select: Select<String>) {
        for section in &self.sections {
            section.refresh(select.clone());
        }
    }

    /// Ctrl+1, Ctrl+2: a tab, with focus on its song list.
    pub(crate) fn show_tab(&mut self, tab: usize) {
        self.notebook.set_selection(tab);
        match tab {
            ACCOUNT => self.account.focus(),
            SETTINGS => self.settings.focus(),
            _ => self.sections[tab].list.set_focus(),
        }
        // The page-changed event comes while the app is busy with this, so it's done here.
        self.tab_shown(tab);
    }

    /// A view was chosen in a tab's views list. One already loaded shows at once; another loads after a
    /// moment, so arrowing past playlists doesn't fetch each one (as in Tin Pan 1).
    pub(crate) fn view_chosen(&mut self, tab: usize, index: usize) {
        let section = &mut self.sections[tab];
        if index >= section.views.len() {
            return;
        }
        section.shown = index;
        section.refresh(Select::Start);
        if section.view().needs_loading() {
            self.pending_view = Some(tab);
            self.view_timer.start(400, true);
        }
    }

    /// The moment after arrowing onto a view has passed: load it if it's still the one chosen.
    pub(crate) fn load_pending_view(&mut self) {
        if let Some(tab) = self.pending_view.take()
            && self.sections[tab].view().needs_loading()
        {
            self.load_view(tab, false);
        }
    }

    /// Loads the tab's chosen view; `announce` says what came, as Enter on it does.
    pub(crate) fn load_view(&mut self, tab: usize, announce: bool) {
        // Loaded now, so not again in a moment.
        self.pending_view = self.pending_view.filter(|pending| *pending != tab);
        let key = self.sections[tab].view().key.clone();
        if key.is_on_suno() && !self.signed_in {
            return;
        }
        match key {
            ViewKey::Library => self.load_library(),
            ViewKey::Playlist(id) => self.net.send(Command::PlaylistSongs { playlist_id: id, announce }),
            ViewKey::Liked => self.net.send(Command::LikedSongs { announce }),
            ViewKey::Recent => self.net.send(Command::RecentSongs { announce }),
            ViewKey::Trending => self.net.send(Command::Trending { announce }),
            ViewKey::Following => self.net.send(Command::Following { announce }),
            ViewKey::Explore | ViewKey::Shelf(_) => self.net.send(Command::Explore { announce }),
            ViewKey::Contests => self.net.send(Command::Contests { announce }),
            ViewKey::Downloaded => self.load_downloaded(announce),
            // Made with its songs.
            ViewKey::Result(_) => {}
            ViewKey::Queue => {
                if let Some(view) = self.find_view_mut(&ViewKey::Queue) {
                    view.loaded = true;
                }
                if announce {
                    let text = self.view_count_text(self.sections[tab].view());
                    speech::say(&text);
                }
            }
        }
    }

    /// Enter in a views list: its songs, loaded now if they aren't yet.
    pub(crate) fn open_chosen_view(&mut self) {
        let tab = self.tab();
        let section = &self.sections[tab];
        // First, so the screen reader's words for the list don't cut off what's said about it.
        section.list.set_focus();
        if !section.view().needs_loading() {
            speech::say(&self.view_count_text(section.view()));
        } else if !section.view().key.is_on_suno() || self.signed_in_or_say() {
            self.load_view(tab, true);
        }
    }

    pub(crate) fn view_count_text(&self, view: &View) -> String {
        match (&view.key, view.songs.len()) {
            (ViewKey::Trending, 0) => t("Nothing trending came back."),
            (ViewKey::Trending, n) => plural(n as i64, "{0} trending song.", "{0} trending songs."),
            (ViewKey::Following, 0) => t("Nothing new from the people you follow."),
            (ViewKey::Explore | ViewKey::Shelf(_), 0) => t("Explore has nothing to show right now."),
            (ViewKey::Contests, 0) => t("Suno has no contests right now."),
            (ViewKey::Liked, 0) => t("You have no liked songs."),
            (ViewKey::Recent, 0) => t("Your listen history is empty."),
            (ViewKey::Downloaded, 0) => t("No downloaded songs."),
            (_, 0) => tf("{0} is empty.", &[&view.title_name()]),
            (_, n) => format!("{}, {}", view.title_name(), plural(n as i64, "{0} song.", "{0} songs.")),
        }
    }

    /// A list's songs came: shown if that list is its tab's chosen one, and said when they were asked for.
    pub(crate) fn list_loaded(&mut self, key: &ViewKey, songs: Vec<SunoClip>, announce: bool) {
        let Some(view) = self.find_view_mut(key) else { return };
        view.songs = songs;
        view.loaded = true;
        for section in self.sections.iter().filter(|s| s.view().key == *key) {
            section.refresh(Select::Start);
        }
        if announce && let Some(view) = self.find_view(key) {
            speech::say(&self.view_count_text(view));
        }
    }

    /// Exports marked songs or the songs in the current view to CSV or JSON format.
    pub(crate) fn export_catalog(&mut self, is_json: bool) {
        let marked = self.shown().marked_songs();
        let songs = if marked.is_empty() {
            self.shown().songs.clone()
        } else {
            marked
        };
        if songs.is_empty() {
            speech::say(&t("No songs to export."));
            return;
        }

        let (wildcard, ext, message) = if is_json {
            (t("JSON files (*.json)|*.json"), "json", t("Export catalog to JSON"))
        } else {
            (t("CSV spreadsheets (*.csv)|*.csv"), "csv", t("Export catalog to CSV"))
        };

        let picker = FileDialog::builder(&self.frame)
            .with_message(&message)
            .with_wildcard(&wildcard)
            .with_style(FileDialogStyle::Save | FileDialogStyle::OverwritePrompt)
            .build();

        if picker.show_modal() != ID_OK {
            return;
        }

        let Some(mut path) = picker.get_path().map(PathBuf::from) else { return };
        if path.extension().is_none() {
            path.set_extension(ext);
        }

        let file_name = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        let count = songs.len();
        let res = if is_json {
            tinpan_core::export::export_json(&songs, &path)
        } else {
            tinpan_core::export::export_csv(&songs, &path)
        };

        match res {
            Ok(()) => speech::say(&tf("Exported {0} to {1}.", &[&plural(count as i64, "{0} song", "{0} songs"), &file_name])),
            Err(e) => speech::say_error(&e.to_string()),
        }
    }
}

impl View {
    /// Whether showing the list loads it: once for Suno's lists, always for the download folder.
    pub fn needs_loading(&self) -> bool {
        !self.loaded || self.key == ViewKey::Downloaded
    }

    /// The view's name without its song count.
    pub fn title_name(&self) -> String {
        self.playlist.as_ref().map_or_else(|| self.title.clone(), Playlist::display_name)
    }
}
