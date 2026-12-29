//! Downloaded songs, in the Library tab: the songs in the download folder, played from their files, so it works
//! signed out and without a connection. The folder is read each time the list is shown.

use std::path::{Path, PathBuf};

use quiet_list::Select;
use tinpan_core::clip::SunoClip;
use tinpan_core::downloaded::{Record, only_a_file, short_id, songs_in};
use tinpan_core::i18n::{t, tf};

use crate::views::{LIBRARY, ViewKey};
use crate::{App, downloads, speech};

impl App {
    /// What's known about the songs downloaded, next to the settings.
    fn download_record(&self) -> Record {
        Record::at(self.config.path().with_file_name("downloaded-songs.jsonl"))
    }

    /// Keeps the details of songs about to be downloaded, so the list has them without Suno.
    pub(crate) fn remember_downloads<'a>(&self, songs: impl IntoIterator<Item = &'a SunoClip>) {
        if let Err(e) = self.download_record().add(songs) {
            log::warn!("Downloaded songs' details couldn't be kept: {e}");
        }
    }

    /// Reads the download folder into the list.
    pub(crate) fn load_downloaded(&mut self, announce: bool) {
        let folder = downloads::folder_path(&self.config.current.audio.download_dir);
        // This list's own copies have what was changed in it; a copy in another list counts over them.
        let views = || self.sections.iter().flat_map(|s| s.views.iter());
        let loaded = views().filter(|v| v.key == ViewKey::Downloaded).chain(views().filter(|v| v.key != ViewKey::Downloaded)).flat_map(|v| v.songs.iter());
        let songs = songs_in(&folder, &self.download_record(), loaded).unwrap_or_else(|e| {
            // Without the folder, nothing has been downloaded yet.
            if e.kind() != std::io::ErrorKind::NotFound {
                log::warn!("The download folder can't be read: {e}");
                if announce {
                    speech::say_error(&t("Can't use the download folder. Check it in Settings."));
                }
            }
            Vec::new()
        });
        // The song playing, or the one Up next goes back to, may have been known only by its file until now; Next goes
        // on from it by its id.
        let now_known = |id: &str| songs.iter().map(|(song, _)| song).find(|song| short_id(&song.id) == id);
        let playing_known = self.playing.as_ref().filter(|playing| only_a_file(playing)).and_then(|playing| now_known(&playing.id)).filter(|song| !only_a_file(song)).cloned();
        if let Some((ViewKey::Downloaded, at)) = &mut self.resume
            && let Some(song) = now_known(at)
        {
            *at = song.id.clone();
        }
        let Some(view) = self.find_view_mut(&ViewKey::Downloaded) else { return };
        view.files = songs.iter().map(|(song, file)| (song.id.clone(), file.clone())).collect();
        view.songs = songs.into_iter().map(|(song, _)| song).collect();
        view.loaded = true;
        if playing_known.is_some() {
            self.playing = playing_known;
            self.show_playing_cue();
        }
        let section = &self.sections[LIBRARY];
        if section.view().key == ViewKey::Downloaded {
            section.refresh(Select::Keep);
            if announce {
                speech::say(&self.view_count_text(section.view()));
            }
        }
    }

    /// Something in the download folder may have changed: the list keeps up once it has been read, as songs play from
    /// the files it has.
    pub(crate) fn downloads_changed(&mut self) {
        if self.find_view(&ViewKey::Downloaded).is_some_and(|view| view.loaded) {
            self.load_downloaded(false);
        }
    }

    /// A downloaded song by its id, or by the start of it that its file's name has. The folder is read for it, so it's
    /// what is there now.
    pub(crate) fn downloaded_song(&mut self, id: &str) -> Option<SunoClip> {
        self.load_downloaded(false);
        self.find_view(&ViewKey::Downloaded)?.songs.iter().find(|song| short_id(&song.id) == short_id(id)).cloned()
    }

    /// A song in Up next may still have the short id it was put there with.
    fn file_of(&self, id: &str) -> Option<PathBuf> {
        let files = &self.find_view(&ViewKey::Downloaded)?.files;
        files.iter().find(|(known, _)| short_id(known) == short_id(id)).map(|(_, file)| file.path.clone())
    }

    /// The file to play a song from: always for one played from Downloaded songs. A song in another list comes from
    /// Suno as long as you're signed in.
    pub(crate) fn file_to_play(&self, clip: &SunoClip) -> Option<PathBuf> {
        let from_its_file = self.playing_from == ViewKey::Downloaded || !self.signed_in || only_a_file(clip);
        from_its_file.then(|| self.file_of(&clip.id)).flatten()
    }

    /// Plays a song Suno didn't give from its file, if it was downloaded.
    pub(crate) fn play_download_instead(&mut self, clip: &SunoClip) -> bool {
        let Some(path) = self.downloaded_song(&clip.id).and_then(|song| self.file_of(&song.id)) else { return false };
        self.play_file(clip.clone(), &path);
        true
    }

    pub(crate) fn play_file(&mut self, clip: SunoClip, path: &Path) {
        self.wanted = None;
        log::info!("Starting {} from its file", clip.id);
        match std::fs::read(path).map_err(|e| e.to_string()).and_then(|data| self.player.play(data)) {
            Ok(()) => {
                self.song_started(clip);
                self.fetch_next_ahead();
            }
            Err(e) => {
                log::warn!("{} didn't play from its file: {e}", clip.id);
                if path.exists() {
                    speech::say_error(&tf("The file of {0} couldn't be played.", &[&clip.display_title()]));
                } else {
                    speech::say_error(&tf("{0} isn't in the download folder any more.", &[&clip.display_title()]));
                    self.downloads_changed();
                }
            }
        }
    }

    /// Whether Suno has the song as far as Tin Pan knows; says so when only its file is known.
    pub(crate) fn on_suno_or_say(&self, song: &SunoClip) -> bool {
        if only_a_file(song) {
            speech::say(&tf("Tin Pan knows {0} only by its file, so this doesn't work on it.", &[&song.display_title()]));
        }
        !only_a_file(song)
    }
}
