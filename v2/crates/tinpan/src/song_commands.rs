//! Commands on the selected song: like and dislike, edit details, trash and delete forever.

use quiet_list::Select;
use tinpan_core::clip::SunoClip;
use tinpan_core::i18n::{t, tf};

use crate::form::{Field, Value};
use crate::net::{Change, Command};
use crate::{App, dialogs, form, marks, speech};

impl App {
    /// Like (Ctrl+Shift+U) or dislike (Ctrl+Shift+N); again takes it back.
    pub(crate) fn react(&mut self, like: bool) {
        self.with_song(|app, song| {
            let undo = if like { song.is_liked } else { song.is_disliked() };
            let reaction = if undo { None } else if like { Some("LIKE") } else { Some("DISLIKE") };
            app.net.send(Command::React { clip_id: song.id, reaction });
        });
    }

    pub(crate) fn reacted(&mut self, clip_id: &str, state: Option<&str>, asked: Option<&str>) {
        let Some(song) = self.find_song(clip_id) else { return };
        let had = (song.is_liked, song.is_disliked());
        self.each_copy(clip_id, |s| s.set_reaction(state));
        let title = song.display_title();
        speech::say(&match (asked, had) {
            (Some("LIKE"), _) => tf("Liked {0}.", &[&title]),
            (Some(_), _) => tf("Disliked {0}.", &[&title]),
            (None, (true, _)) => tf("Like removed from {0}.", &[&title]),
            (None, _) => tf("Dislike removed from {0}.", &[&title]),
        });
        self.refresh_rows(Select::Keep);
        self.selection_changed();
    }

    /// Ctrl+T: the song's title and lyrics, as Suno shows them. The audio stays the same.
    pub(crate) fn edit_details(&mut self) {
        self.with_song(|app, song| {
            let old_lyrics = song.lyrics().unwrap_or("").to_string();
            let mut fields = [
                Field { label: "_Title", value: Value::Text { value: song.title.clone().unwrap_or_default(), multiline: false, max_len: 100 } },
                Field { label: "_Lyrics", value: Value::Text { value: old_lyrics.clone(), multiline: true, max_len: 0 } },
            ];
            let title = tf("Edit {0}", &[&song.display_title()]);
            if !form::show(&app.frame, &title, &t("Changes what Suno shows for this song. The audio stays the same."), &t("Save"), &mut fields) {
                return;
            }
            let new_title = Some(fields[0].text()).filter(|t| *t != song.title.clone().unwrap_or_default());
            let new_lyrics = Some(fields[1].text()).filter(|l| *l != old_lyrics);
            if new_title.is_some() || new_lyrics.is_some() {
                app.net.send(Command::Change { clip_id: song.id, change: Change::Details { title: new_title, lyrics: new_lyrics } });
            }
        });
    }

    pub(crate) fn changed(&mut self, clip_id: &str, change: Change) {
        let Some(song) = self.find_song(clip_id) else { return };
        let title = song.display_title();
        let said = match change {
            Change::NotInterested(mark) => {
                if mark {
                    self.not_interested.insert(clip_id.to_string());
                } else {
                    self.not_interested.remove(clip_id);
                }
                if mark { tf("Suno will suggest fewer songs like {0}.", &[&title]) } else { tf("Suno may suggest songs like {0} again.", &[&title]) }
            }
            Change::Details { title: new_title, lyrics } => {
                self.each_copy(clip_id, |s| {
                    if let Some(new_title) = &new_title {
                        s.title = Some(new_title.clone());
                    }
                    if let Some(lyrics) = &lyrics {
                        s.metadata.get_or_insert_with(Default::default).prompt = Some(lyrics.clone());
                    }
                });
                t("Saved.")
            }
            Change::Public(public) => {
                self.each_copy(clip_id, |s| s.is_public = public);
                if public { tf("{0} is public.", &[&title]) } else { tf("{0} is private.", &[&title]) }
            }
            Change::RemixAllowed(allowed) => {
                self.each_copy(clip_id, |s| s.metadata.get_or_insert_with(Default::default).can_remix = Some(allowed));
                if allowed { t("Others may now cover and remix it.") } else { t("Others can no longer cover or remix it.") }
            }
        };
        self.refresh_rows(Select::Keep);
        self.selection_changed();
        speech::say(&said);
    }

    /// Moves the song, or the marked songs, to Suno's trash (asking first). Songs already in the trash are
    /// restored instead, when every one of them is.
    pub(crate) fn trash(&mut self) {
        self.with_songs(|app, songs| {
            let ids = |songs: &[SunoClip]| songs.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
            if songs.iter().all(|s| s.is_trashed == Some(true)) {
                app.net.send(Command::Trash { clip_ids: ids(&songs), trashed: false });
                return;
            }
            let songs: Vec<SunoClip> = songs.into_iter().filter(|s| s.is_trashed != Some(true)).collect();
            let question = match songs.as_slice() {
                [one] => tf("Move \"{0}\" to your Suno trash?", &[&one.display_title()]),
                _ => tf("Move {0} to your Suno trash?", &[&marks::songs_text(&songs)]),
            };
            if dialogs::confirm(&app.frame, &question, &t("Move to trash")) {
                app.net.send(Command::Trash { clip_ids: ids(&songs), trashed: true });
            }
        });
    }

    /// The songs named, as one title or a count, before they leave the lists.
    pub(crate) fn songs_named(&self, clip_ids: &[String]) -> String {
        let songs: Vec<SunoClip> = clip_ids.iter().filter_map(|id| self.find_song(id)).collect();
        marks::songs_text(&songs)
    }

    pub(crate) fn trashed(&mut self, clip_ids: &[String], trashed: bool) {
        let named = self.songs_named(clip_ids);
        if !trashed {
            for id in clip_ids {
                self.each_copy(id, |s| s.is_trashed = Some(false));
            }
            self.unmark(clip_ids);
            self.refresh_rows(Select::Keep);
            speech::say(&tf("Restored {0} from the trash.", &[&named]));
            return;
        }
        self.remove_songs(clip_ids);
        speech::say(&tf("Moved {0} to trash.", &[&named]));
    }

    /// Delete forever (Shift+Delete): the song or the marked songs that are in the trash, asking first.
    pub(crate) fn delete_forever(&mut self) {
        self.with_songs(|app, songs| {
            let songs: Vec<SunoClip> = songs.into_iter().filter(|s| s.is_trashed == Some(true)).collect();
            let question = match songs.as_slice() {
                [] => {
                    speech::say(&t("Only songs in the trash can be deleted for good. Move it to the trash first."));
                    return;
                }
                [one] => tf("Delete \"{0}\" for good? This can't be undone.", &[&one.display_title()]),
                _ => tf("Delete {0} for good? This can't be undone.", &[&marks::songs_text(&songs)]),
            };
            if dialogs::confirm(&app.frame, &question, &t("Delete forever")) {
                app.net.send(Command::DeleteForever { clip_ids: songs.into_iter().map(|s| s.id).collect() });
            }
        });
    }

    pub(crate) fn deleted_forever(&mut self, clip_ids: &[String]) {
        let named = self.songs_named(clip_ids);
        self.remove_songs(clip_ids);
        speech::say(&tf("Deleted {0} for good.", &[&named]));
    }

    /// Songs gone from Suno (trashed or deleted): out of every list, stopping one that's playing.
    pub(crate) fn remove_songs(&mut self, clip_ids: &[String]) {
        if self.playing.as_ref().is_some_and(|p| clip_ids.contains(&p.id)) {
            self.stop();
        }
        for id in clip_ids {
            self.remove_everywhere(id);
        }
        self.unmark(clip_ids);
        self.refresh_rows(Select::Keep);
    }

    /// A song's lyrics came: shown in a window to read, or said that there are none.
    pub(crate) fn lyrics_loaded(&mut self, clip: &SunoClip, text: &str) {
        if text.trim().is_empty() {
            speech::say(&t("This song has no lyrics."));
        } else {
            dialogs::show_document(&self.frame, &tf("Lyrics: {0}", &[&clip.display_title()]), text);
        }
    }
}
