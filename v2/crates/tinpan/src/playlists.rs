//! Your playlists: their views in the Library tab, making, renaming and deleting one, adding, removing and
//! moving songs, a playlist's cover, and an album made from one.

use quiet_list::Select;
use tinpan_core::clip::SunoClip;
use tinpan_core::i18n::{plural, t, tf};
use tinpan_core::playlist::Playlist;

use crate::form::{self, Field, Value};
use crate::net::Command;
use crate::song_more::pick_picture;
use crate::views::{LIBRARY, View, ViewKey};
use crate::{App, dialogs, speech};

/// The longest name a playlist takes.
const PLAYLIST_NAME_MAX: usize = 100;
const ALBUM_KINDS: [(&str, &str); 2] = [("lp", "Album"), ("ep", "EP")];

impl App {
    /// Your playlists came: each becomes a view in the Library tab, after your songs; the one shown stays.
    pub(crate) fn playlists_loaded(&mut self, playlists: Vec<Playlist>) {
        let section = &mut self.sections[LIBRARY];
        let shown_key = section.view().key.clone();
        // Your songs, the liked ones and the listen history stay first, as they are.
        let (mut old, mut fresh): (Vec<View>, Vec<View>) = std::mem::take(&mut section.views).into_iter().partition(|v| matches!(v.key, ViewKey::Playlist(_)));
        for playlist in playlists {
            // A playlist already loaded keeps its songs.
            let view = match old.iter().position(|v| v.key == ViewKey::Playlist(playlist.id.clone())) {
                Some(at) => {
                    let mut kept = old.remove(at);
                    kept.title = playlist.spoken_text();
                    kept.playlist = Some(playlist);
                    kept
                }
                None => View::for_playlist(playlist),
            };
            fresh.push(view);
        }
        section.views = fresh;
        section.shown = section.views.iter().position(|v| v.key == shown_key).unwrap_or(0);
        section.show_titles();
        section.refresh(Select::Keep);
    }

    pub(crate) fn playlist_songs_loaded(&mut self, playlist_id: &str, songs: Vec<SunoClip>, announce: bool) {
        let key = ViewKey::Playlist(playlist_id.to_string());
        let Some(view) = self.find_view_mut(&key) else { return };
        view.songs = songs;
        view.loaded = true;
        view.recount();
        let text = announce.then(|| self.find_view(&key).map(|v| self.view_count_text(v))).flatten();
        self.sections[LIBRARY].show_titles();
        if self.sections[LIBRARY].view().key == key {
            self.sections[LIBRARY].refresh(Select::Start);
        }
        if let Some(text) = text {
            speech::say(&text);
        }
    }

    /// The playlist on screen in the Library tab, if a playlist is.
    fn chosen_playlist(&self) -> Option<Playlist> {
        self.shown().playlist.clone()
    }

    pub(crate) fn new_playlist(&mut self) {
        let mut fields = [form::Field { label: "_Name", value: form::Value::Text { value: String::new(), multiline: false, max_len: PLAYLIST_NAME_MAX } }];
        if form::show(&self.frame, &t("New playlist"), "", &t("Make playlist"), &mut fields) && !fields[0].text().is_empty() {
            self.net.send(Command::NewPlaylist { name: fields[0].text() });
        }
    }

    pub(crate) fn rename_playlist(&mut self) {
        let Some(p) = self.chosen_playlist() else { return speech::say(&t("Choose a playlist first.")) };
        let mut fields = [
            form::Field { label: "_Name", value: form::Value::Text { value: p.name.clone(), multiline: false, max_len: PLAYLIST_NAME_MAX } },
            form::Field { label: "_Description", value: form::Value::Text { value: p.description.clone(), multiline: true, max_len: 0 } },
        ];
        if form::show(&self.frame, &tf("Rename {0}", &[&p.display_name()]), "", &t("Save"), &mut fields) && !fields[0].text().is_empty() {
            self.net.send(Command::RenamePlaylist { playlist_id: p.id, name: fields[0].text(), description: fields[1].text() });
        }
    }

    pub(crate) fn delete_playlist(&mut self) {
        let Some(p) = self.chosen_playlist() else { return speech::say(&t("Choose a playlist first.")) };
        let question = tf("Move the playlist \"{0}\" to the trash? The songs in it stay in your library.", &[&p.display_name()]);
        if dialogs::confirm(&self.frame, &question, &t("Delete playlist")) {
            let name = p.display_name();
            self.net.send(Command::TrashPlaylist { playlist_id: p.id, name });
        }
    }

    /// Ctrl+P: the selected song, or the marked songs, into one of your playlists or a new one, as in Tin Pan 1.
    pub(crate) fn add_to_playlist(&mut self) {
        self.with_songs(|app, songs| {
            let playlists: Vec<Playlist> = app.sections[LIBRARY].views.iter().filter_map(|v| v.playlist.clone()).collect();
            let mut choices = vec![t("New playlist")];
            choices.extend(playlists.iter().map(Playlist::spoken_text));
            let mut fields = [
                form::Field::choice("_Playlist", choices, usize::from(!playlists.is_empty())),
                form::Field { label: "Name for a _new playlist", value: form::Value::Text { value: String::new(), multiline: false, max_len: PLAYLIST_NAME_MAX } },
            ];
            let title = tf("Add {0} to a playlist", &[&crate::marks::songs_text(&songs)]);
            let named = |fields: &[form::Field]| if fields[0].selected() == 0 && fields[1].text().is_empty() { Err(t("Give the new playlist a name.")) } else { Ok(()) };
            if !form::show_checked(&app.frame, &title, &t("Pick a playlist, or New playlist and give it a name."), &t("Add"), &mut fields, named) {
                return;
            }
            let target = fields[0].selected().checked_sub(1).and_then(|i| playlists.get(i)).cloned();
            let new_name = fields[1].text();
            app.net.send(Command::AddToPlaylist { playlist: target, new_name, clip_ids: songs.into_iter().map(|s| s.id).collect() });
        });
    }

    pub(crate) fn added_to_playlist(&mut self, playlist: Playlist, clip_ids: &[String]) {
        if clip_ids.len() == 1 {
            speech::say(&tf("Added to {0}.", &[&playlist.display_name()]));
        } else {
            speech::say(&tf("Added {0} to {1}.", &[&plural(clip_ids.len() as i64, "{0} song", "{0} songs"), &playlist.display_name()]));
        }
        self.unmark(clip_ids);
        // Its songs load again next time it's shown; the list of playlists says the new count.
        if let Some(view) = self.find_view_mut(&ViewKey::Playlist(playlist.id.clone())) {
            view.loaded = false;
        }
        self.net.send(Command::Playlists { asked: false });
    }

    /// Delete in a playlist's songs: the song, or the marked songs, out of the playlist (they stay in your library).
    pub(crate) fn remove_from_playlist(&mut self) {
        let Some(p) = self.chosen_playlist() else { return };
        self.with_songs(|app, songs| {
            app.net.send(Command::RemoveFromPlaylist { playlist_id: p.id, clip_ids: songs.into_iter().map(|s| s.id).collect() });
        });
    }

    pub(crate) fn removed_from_playlist(&mut self, playlist_id: &str, clip_ids: &[String]) {
        let key = ViewKey::Playlist(playlist_id.to_string());
        let Some(view) = self.find_view_mut(&key) else { return };
        let gone: Vec<SunoClip> = view.songs.iter().filter(|s| clip_ids.contains(&s.id)).cloned().collect();
        let title = crate::marks::songs_text(&gone);
        view.songs.retain(|s| !clip_ids.contains(&s.id));
        for id in clip_ids {
            view.marked.remove(id);
        }
        let name = view.title_name();
        view.recount();
        self.sections[LIBRARY].show_titles();
        self.sections[LIBRARY].refresh(Select::Keep);
        speech::say(&tf("Removed {0} from {1}.", &[&title, &name]));
    }

    /// Ctrl+Up and Ctrl+Down in a playlist's songs. The song moves here at once, so pressing again goes on from
    /// its new place; Suno is told each move, and the playlist is read again if it refuses one.
    pub(crate) fn move_in_playlist(&mut self, delta: i64) {
        let (Some(p), Some(song)) = (self.chosen_playlist(), self.selected()) else { return };
        let key = ViewKey::Playlist(p.id.clone());
        let Some(view) = self.find_view_mut(&key) else { return };
        let Some(from) = view.songs.iter().position(|s| s.id == song.id) else { return };
        let to = from as i64 + delta;
        if to < 0 || to >= view.songs.len() as i64 {
            speech::say(&if delta < 0 { t("Already first.") } else { t("Already last.") });
            return;
        }
        let to = to as usize;
        let moving = view.songs.remove(from);
        view.songs.insert(to, moving);
        let count = view.songs.len();
        self.sections[LIBRARY].refresh(Select::Keep);
        speech::say(&tf("{0} of {1}.", &[&(to + 1), &count]));
        self.net.send(Command::MovePlaylistSong { playlist_id: p.id, clip_id: song.id, from, to });
    }

    // ── A playlist's own actions ────────────────────────────────────────

    pub(crate) fn playlist_cover(&mut self) {
        let Some(p) = self.sections[LIBRARY].view().playlist.clone() else { return speech::say(&t("Choose a playlist first.")) };
        let Some(path) = pick_picture(&self.frame) else { return };
        speech::say(&t("Sending the picture."));
        let name = p.display_name();
        self.net.send(Command::PlaylistCover { id: p.id, name, path });
    }

    /// An album from the playlist's songs: made as a draft, then published if you choose.
    pub(crate) fn make_album(&mut self) {
        let Some(p) = self.sections[LIBRARY].view().playlist.clone() else { return speech::say(&t("Choose a playlist first.")) };
        let mut fields = [
            Field { label: "_Name", value: Value::Text { value: p.name.clone(), multiline: false, max_len: 80 } },
            Field { label: "_Description", value: Value::Text { value: p.description.clone(), multiline: true, max_len: 0 } },
            Field::choice("_Kind", ALBUM_KINDS.iter().map(|(_, l)| t(l)).collect(), 0),
            Field::check("_Publish it now (otherwise it stays a draft on Suno)", false),
        ];
        let intro = t("Makes an album on Suno with this playlist's songs. Your plan has to allow albums.");
        if !form::show(&self.frame, &tf("Make an album from {0}", &[&p.display_name()]), &intro, &t("Make album"), &mut fields) || fields[0].text().is_empty() {
            return;
        }
        let kind = ALBUM_KINDS[fields[2].selected()].0.to_string();
        self.net.send(Command::MakeAlbum { playlist_id: p.id, name: fields[0].text(), description: fields[1].text(), kind, publish: fields[3].checked() });
    }

    /// Suno made the playlist: said, and the playlists are read again.
    pub(crate) fn playlist_made(&mut self, playlist: &Playlist) {
        speech::say(&tf("Made playlist {0}.", &[&playlist.display_name()]));
        self.net.send(Command::Playlists { asked: false });
    }

    /// A playlist's new name and description are saved.
    pub(crate) fn playlist_renamed(&mut self) {
        speech::say(&t("Saved."));
        self.net.send(Command::Playlists { asked: false });
    }

    /// A playlist went to the trash: its view goes from the Library tab.
    pub(crate) fn playlist_trashed(&mut self, playlist_id: String, name: &str) {
        let section = &mut self.sections[LIBRARY];
        // The view shown stays the same one, wherever it moved; the deleted one's place goes to your songs.
        let shown = section.view().key.clone();
        section.views.retain(|v| v.key != ViewKey::Playlist(playlist_id.clone()));
        section.shown = section.views.iter().position(|v| v.key == shown).unwrap_or(0);
        section.show_titles();
        section.refresh(Select::Start);
        speech::say(&tf("Moved {0} to trash.", &[&name]));
    }

    /// A playlist came back from the trash.
    pub(crate) fn playlist_restored(&mut self, name: &str) {
        speech::say(&tf("Restored {0}.", &[&name]));
        self.net.send(Command::Playlists { asked: false });
    }
}
