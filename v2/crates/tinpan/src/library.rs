//! The library list: loading and searching it, its pages, the selected song and its context menu.

use std::collections::HashSet;

use quiet_list::Select;
use tinpan_core::api::LibraryQuery;
use tinpan_core::clip::SunoClip;
use tinpan_core::i18n::{plural, t, tf};
use tinpan_core::json::FeedPage;
use wxdragon::prelude::*;

use crate::net::Command;
use crate::views::{LIBRARY, ViewKey};
use crate::{App, MENU_PICKED, commands, discover, filters, speech};

impl App {
    /// Quiet, as in Tin Pan 1: the number of songs that came back is what's said.
    pub(crate) fn load_library(&mut self) {
        if !self.signed_in_or_say() {
            return;
        }
        // A fresh first page is coming: no more pages of the old list (or the old search) until it's here.
        self.has_more = false;
        self.next_cursor = None;
        let query = LibraryQuery { search: self.search.clone(), library: self.config.current.library.clone(), ..LibraryQuery::default() };
        self.net.send(Command::LoadLibrary { query, more: false });
    }

    /// Enter in the search box: your songs that match, or all of them again when it's empty.
    pub(crate) fn search(&mut self) {
        let text = self.search_box.get_value().trim().to_string();
        self.search = (!text.is_empty()).then_some(text);
        // The search is of your songs: show them.
        let section = &mut self.sections[LIBRARY];
        if section.shown != 0 {
            section.shown = 0;
            section.show_titles();
            section.refresh(Select::Start);
        }
        self.load_library();
        self.sections[LIBRARY].list.set_focus();
    }

    pub(crate) fn has_search(&mut self) -> bool {
        self.search.is_some() || !self.search_box.get_value().is_empty()
    }

    pub(crate) fn clear_search(&mut self) {
        if !self.has_search() {
            return;
        }
        self.search_box.set_value("");
        self.search = None;
        self.load_library();
    }

    pub(crate) fn selection_changed(&mut self) {
        self.relabel_song_menu();
        self.load_more_near_the_end();
    }

    /// The menu bar's Song menu, for the song selected now.
    pub(crate) fn relabel_song_menu(&self) {
        if let Some(bar) = self.frame.get_menu_bar() {
            let song = self.selected();
            let not_interested = song.as_ref().is_some_and(|s| self.not_interested.contains(&s.id));
            commands::relabel(&bar, song.as_ref(), not_interested);
        }
    }

    /// Reaching the last of your songs loads the next page.
    pub(crate) fn load_more_near_the_end(&mut self) {
        if self.shown().key != ViewKey::Library {
            return;
        }
        let at_end = self.list().selected_index().is_some_and(|i| i + 1 >= self.shown().songs.len());
        if at_end && self.has_more && !self.loading_more {
            self.load_next_page();
        }
    }

    /// Asks for the next page of your songs.
    pub(crate) fn load_next_page(&mut self) {
        self.loading_more = true;
        let query = LibraryQuery { cursor: self.next_cursor.clone(), search: self.search.clone(), library: self.config.current.library.clone() };
        self.net.send(Command::LoadLibrary { query, more: true });
    }

    /// The next page didn't load. A song that ended was waiting for it: it's over, rather than asking again every
    /// moment.
    pub(crate) fn next_page_failed(&mut self) {
        self.loading_more = false;
        self.pages_for_next = 0;
        if self.waiting_for_next.take() == Some(true) {
            self.playing = None;
            self.show_playing_cue();
        }
    }

    pub(crate) fn show_page(&mut self, page: FeedPage, more: bool) {
        let library = self.library();
        let before = if more { library.songs.len() } else { 0 };
        if more {
            let known: HashSet<String> = library.songs.iter().map(|s| s.id.clone()).collect();
            library.songs.extend(page.clips.into_iter().filter(|c| !known.contains(&c.id)));
        } else {
            library.songs = page.clips;
        }
        library.loaded = true;
        let added = library.songs.len() - before;
        // A cursor that never ends is caught by a page adding nothing.
        self.has_more = added > 0 && page.has_more.unwrap_or(page.next_cursor.is_some());
        self.next_cursor = page.next_cursor;
        self.loading_more = false;
        self.sections[LIBRARY].refresh(if more { Select::Keep } else { Select::Start });
        // Songs Suno is still making are followed until they're ready, as are ones started here.
        let songs = self.library().songs.clone();
        self.watch(&songs);
        // F9 or a song's end was waiting for this page: carry on now, saying nothing about the page.
        if let Some(ended) = self.waiting_for_next.take() {
            self.step_on(1, ended);
            return;
        }
        let before_count = if more { String::new() } else { self.say_before_count.take().map(|s| s + " ").unwrap_or_default() };
        speech::say_quietly(&(before_count + &match (more, added) {
            (true, 0) => t("End of list."),
            (true, n) => tf("{0} more.", &[&n]),
            (false, 0) => match &self.search {
                Some(search) => tf("No songs match {0}.", &[search]),
                None => t("No songs."),
            },
            (false, n) => match &self.search {
                Some(search) => tf("{0} matching {1}.", &[&plural(n as i64, "{0} song", "{0} songs"), search]),
                None => plural(n as i64, "{0} song.", "{0} songs."),
            },
        }));
    }

    /// The song selected in the view on screen.
    pub(crate) fn selected(&self) -> Option<SunoClip> {
        let id = self.list().selected()?;
        self.shown().songs.iter().find(|s| s.id == id).cloned()
    }

    /// Whether you're signed in; says so when you aren't.
    pub(crate) fn signed_in_or_say(&self) -> bool {
        if !self.signed_in {
            speech::say_error(&t("Not signed in."));
        }
        self.signed_in
    }

    /// Runs a Song command on the selected song, if there is one.
    pub(crate) fn with_song(&mut self, f: impl FnOnce(&mut Self, SunoClip)) {
        match self.selected() {
            // A contest without a song has nothing for the Song menu to act on.
            Some(song) if song.id.starts_with(discover::NO_SONG) => speech::say(&tf("{0} has no song to play.", &[&song.display_title()])),
            Some(song) => f(self, song),
            None => speech::say(&t("Choose a song first.")),
        }
    }

    /// The Applications key in a song list: the Song menu, with a playlist's own Remove and Move first.
    pub(crate) fn song_context_menu(&mut self) {
        let marked = self.selected().is_some_and(|s| self.not_interested.contains(&s.id));
        let in_playlist = matches!(self.shown().key, ViewKey::Playlist(_));
        let mut menu = commands::song_menu(self.selected().as_ref(), marked, in_playlist);
        MENU_PICKED.set(None);
        self.list().popup_menu(&mut menu);
        self.run_menu_pick();
    }

    /// Runs the command chosen in a pop-up menu that just closed, if one was.
    pub(crate) fn run_menu_pick(&mut self) {
        if let Some(id) = MENU_PICKED.take() {
            self.menu(id);
        }
    }

    pub(crate) fn clear_menu_pick() {
        MENU_PICKED.set(None);
    }

    /// Your workspaces came: kept for the making forms, and for Filters its window opens with them.
    pub(crate) fn workspaces_loaded(&mut self, list: Vec<tinpan_core::api::Workspace>, for_filters: bool) {
        // A list that didn't load keeps the one already here for the making forms.
        if !list.is_empty() {
            self.workspaces = list.clone();
            self.fill_create_choices();
        }
        if for_filters && filters::edit(&self.frame, &mut self.config.current.library, &list) {
            self.save_settings();
            self.say_before_count = Some(filters::summary(&self.config.current.library));
            self.load_library();
        }
    }
}
