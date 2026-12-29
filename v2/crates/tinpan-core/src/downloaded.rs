//! The songs in the download folder, for playing them without a connection. A file's name has its song's title and
//! the first 8 characters of Suno's id for it; the rest of what's known about a song (its length, style, lyrics and
//! so on) is kept in a file of Tin Pan's own when it's downloaded. A song downloaded before Tin Pan kept that, or by
//! another program, goes by its file's name.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::clip::SunoClip;

/// The types a downloaded song's file can have, the free file's usual ones first.
pub const SONG_FILES: [&str; 6] = ["m4a", "mp3", "wav", "flac", "ogg", "webm"];
/// How much of a song's id its file's name has.
const SHORT_ID: usize = 8;
/// What the files Tin Pan makes from a download have after its name.
const CLEAN: &str = " (clean)";
const NO_WATERMARK: &str = " (no watermark)";

/// Whether a song is known only by its file's name: nothing on Suno can be done with it.
pub fn only_a_file(clip: &SunoClip) -> bool {
    clip.id.len() <= SHORT_ID
}

/// The part of a song's id that its file's name has.
pub fn short_id(id: &str) -> String {
    id.chars().take(SHORT_ID).collect::<String>().to_lowercase()
}

/// What's known about downloaded songs: a line of JSON for each download. A later line about the same song counts.
pub struct Record {
    path: PathBuf,
}

impl Record {
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn add<'a>(&self, songs: impl IntoIterator<Item = &'a SunoClip>) -> std::io::Result<()> {
        let mut lines = String::new();
        for song in songs {
            lines += &serde_json::to_string(song)?;
            lines.push('\n');
        }
        if lines.is_empty() {
            return Ok(());
        }
        std::fs::OpenOptions::new().create(true).append(true).open(&self.path)?.write_all(lines.as_bytes())
    }

    /// The songs by their short ids. A line that can't be read is left out.
    fn read(&self) -> HashMap<String, SunoClip> {
        let text = std::fs::read(&self.path).unwrap_or_default();
        let songs = text.split(|byte| *byte == b'\n').filter_map(|line| serde_json::from_slice::<SunoClip>(line).ok());
        songs.filter(|song| !only_a_file(song)).map(|song| (short_id(&song.id), song)).collect()
    }
}

/// Whether the list would say or offer something else about a song than when it was kept.
fn has_changed(kept: &SunoClip, song: &SunoClip) -> bool {
    kept.spoken_text() != song.spoken_text() || kept.is_public != song.is_public || kept.is_trashed != song.is_trashed
}

/// The file a downloaded song plays from.
#[derive(Debug, Clone, PartialEq)]
pub struct SongFile {
    pub path: PathBuf,
    /// It's one Tin Pan cleaned up.
    pub cleaned: bool,
}

/// What a file's name says: "Rain (1a2b3c4d).m4a", or "Rain (1a2b3c4d) (clean).wav".
struct Named {
    title: String,
    id: String,
    /// Its type's place in SONG_FILES.
    kind: usize,
    cleaned: bool,
    /// The file as it was downloaded, not one made from it.
    original: bool,
}

/// None when it isn't the file of a song from Suno.
fn read_name(path: &Path) -> Option<Named> {
    let extension = path.extension()?.to_str()?.to_lowercase();
    let kind = SONG_FILES.iter().position(|known| *known == extension)?;
    let whole = path.file_stem()?.to_str()?;
    let mut name = whole;
    while let Some(rest) = name.strip_suffix(CLEAN).or_else(|| name.strip_suffix(NO_WATERMARK)) {
        name = rest;
    }
    let (title, id) = name.strip_suffix(')')?.rsplit_once(" (")?;
    let is_id = id.len() == SHORT_ID && id.bytes().all(|b| b.is_ascii_hexdigit());
    is_id.then(|| Named { title: title.to_string(), id: id.to_lowercase(), kind, cleaned: whole[name.len()..].contains(CLEAN), original: whole == name })
}

/// A downloaded file, and when it was saved.
struct Found {
    named: Named,
    path: PathBuf,
    saved: SystemTime,
}

impl Found {
    /// Which of a song's files to play: the cleaned-up one, else one without loss, else the last one saved.
    fn worth(&self) -> (bool, bool, SystemTime) {
        (self.named.cleaned, matches!(SONG_FILES[self.named.kind], "wav" | "flac"), self.saved)
    }
}

/// Each song in the folder once, the last downloaded first, with the file to play it from. `loaded` are the songs
/// Tin Pan has from Suno just now, the last of a song's copies counting: one that has a file here is kept in the
/// record for next time, when it isn't there yet or has changed since.
pub fn songs_in<'a>(folder: &Path, record: &Record, loaded: impl IntoIterator<Item = &'a SunoClip>) -> std::io::Result<Vec<(SunoClip, SongFile)>> {
    let mut files: HashMap<String, Found> = HashMap::new();
    for entry in std::fs::read_dir(folder)?.flatten() {
        let path = entry.path();
        let (Some(named), Ok(about)) = (read_name(&path), entry.metadata()) else { continue };
        // A download that broke off can leave an empty file.
        if !about.is_file() || about.len() == 0 {
            continue;
        }
        let found = Found { named, path, saved: about.modified().unwrap_or(SystemTime::UNIX_EPOCH) };
        if files.get(&found.named.id).is_none_or(|other| found.worth() > other.worth()) {
            files.insert(found.named.id.clone(), found);
        }
    }
    let loaded: HashMap<String, &SunoClip> = loaded.into_iter().filter(|song| !only_a_file(song)).map(|song| (short_id(&song.id), song)).collect();
    let recorded = record.read();
    let new = files.keys().filter_map(|id| {
        let song = loaded.get(id).copied()?;
        recorded.get(id).is_none_or(|kept| has_changed(kept, song)).then_some(song)
    });
    if let Err(e) = record.add(new) {
        log::warn!("Downloaded songs' details couldn't be kept: {e}");
    }
    let mut files: Vec<Found> = files.into_values().collect();
    files.sort_by(|a, b| (Reverse(a.saved), &a.path).cmp(&(Reverse(b.saved), &b.path)));
    let song = |found: Found| {
        let known = loaded.get(&found.named.id).copied().or_else(|| recorded.get(&found.named.id)).cloned();
        let clip = known.unwrap_or_else(|| SunoClip { id: found.named.id, title: Some(found.named.title), ..SunoClip::default() });
        // It may have been unfinished when its details were kept; there's a file of it now.
        (SunoClip { status: Some("complete".into()), ..clip }, SongFile { path: found.path, cleaned: found.named.cleaned })
    };
    Ok(files.into_iter().map(song).collect())
}

/// The song's file as it was downloaded, whatever the song was called then.
pub fn original_of(folder: &Path, id: &str) -> Option<PathBuf> {
    let id = short_id(id);
    let files = std::fs::read_dir(folder).ok()?.flatten().map(|entry| entry.path());
    files.filter_map(|path| read_name(&path).filter(|named| named.original && named.id == id).map(|named| (named.kind, path))).min().map(|(_, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const ID: &str = "1a2b3c4d-5555-6666-7777-888899990000";

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("tinpan-downloaded-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }

        /// A file saved this many minutes ago.
        fn file(&self, name: &str, minutes: u64) {
            std::fs::write(self.0.join(name), b"song").unwrap();
            let file = std::fs::File::options().write(true).open(self.0.join(name)).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(minutes * 60)).unwrap();
        }

        fn record(&self) -> Record {
            Record::at(self.0.join("downloaded-songs.jsonl"))
        }

        fn songs(&self, loaded: &[SunoClip]) -> Vec<(SunoClip, SongFile)> {
            songs_in(&self.0, &self.record(), loaded).unwrap()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn clip(id: &str, title: &str) -> SunoClip {
        SunoClip::from_value(&serde_json::json!({ "id": id, "title": title, "status": "streaming", "metadata": { "duration": 185.0, "tags": "folk", "prompt": "Rain, rain" } })).unwrap()
    }

    #[test]
    fn songs_come_from_their_files_the_last_downloaded_first() {
        let folder = Folder::new();
        folder.file("Rain (1a2b3c4d).m4a", 30);
        folder.file("Rain (take 2) (99AABBCC).MP3", 10);
        folder.file("Holiday recording.mp3", 1);
        folder.file("Rain (1a2b3c4d).txt", 1);
        folder.file("Clip (1a2b3c4e).mp4", 1);
        std::fs::write(folder.0.join("Broken (deadbeef).m4a"), b"").unwrap();
        let songs = folder.songs(&[]);
        let said: Vec<String> = songs.iter().map(|(song, _)| song.spoken_text()).collect();
        assert_eq!(said, ["Rain (take 2)", "Rain"]);
        assert!(songs.iter().all(|(song, file)| song.can_play() && only_a_file(song) && !file.cleaned));
    }

    #[test]
    fn a_song_with_several_files_is_there_once_from_the_best() {
        let folder = Folder::new();
        let playing = |name: &str, cleaned| {
            let songs = folder.songs(&[]);
            assert_eq!(songs.len(), 1);
            assert_eq!(songs[0].1, SongFile { path: folder.0.join(name), cleaned });
        };
        folder.file("Rain (1a2b3c4d).wav", 30);
        folder.file("Rain (1a2b3c4d).m4a", 5);
        playing("Rain (1a2b3c4d).wav", false);
        folder.file("Rain (1a2b3c4d) (clean).wav", 20);
        playing("Rain (1a2b3c4d) (clean).wav", true);
        folder.file("Rain (1a2b3c4d) (no watermark).m4a", 1);
        playing("Rain (1a2b3c4d) (clean).wav", true);
        assert_eq!(original_of(&folder.0, ID), Some(folder.0.join("Rain (1a2b3c4d).m4a")));
        assert_eq!(original_of(&folder.0, "ffffffff-5555"), None);
    }

    #[test]
    fn what_was_kept_about_a_song_comes_with_its_file() {
        let folder = Folder::new();
        folder.file("Rain (1a2b3c4d).m4a", 5);
        folder.record().add(&[clip(ID, "Rain"), clip("99aabbcc-1111", "Not downloaded")]).unwrap();
        folder.record().add(&[clip(ID, "Rain on tin")]).unwrap();
        // A line cut short, as when the computer went off, doesn't spoil the others.
        std::fs::OpenOptions::new().append(true).open(folder.0.join("downloaded-songs.jsonl")).unwrap().write_all(b"{\"id\": \"1a2b").unwrap();
        let songs = folder.songs(&[]);
        assert_eq!(songs.len(), 1);
        let song = &songs[0].0;
        assert_eq!((song.id.as_str(), song.spoken_text().as_str(), song.lyrics()), (ID, "Rain on tin, 3:05", Some("Rain, rain")));
        assert!(!only_a_file(song) && song.is_complete());
    }

    #[test]
    fn a_song_tin_pan_has_from_suno_is_recognized_and_kept_for_next_time() {
        let folder = Folder::new();
        folder.file("Rain (1a2b3c4d).m4a", 5);
        assert_eq!(folder.songs(&[clip(ID, "Rain"), clip("99aabbcc-1111", "Another")])[0].0.id, ID);
        assert_eq!(folder.songs(&[])[0].0.id, ID);
        // Kept once, however often the list is read.
        folder.songs(&[clip(ID, "Rain")]);
        assert_eq!(std::fs::read_to_string(folder.0.join("downloaded-songs.jsonl")).unwrap().lines().count(), 1);
    }

    #[test]
    fn what_changed_about_a_song_is_kept_for_next_time() {
        let folder = Folder::new();
        folder.file("Rain (1a2b3c4d).m4a", 5);
        let first = clip(ID, "Rain");
        folder.record().add([&first]).unwrap();
        // Of a song's copies the last one counts.
        let liked = SunoClip { is_liked: true, ..first.clone() };
        assert!(folder.songs(&[first, liked.clone()])[0].0.is_liked);
        assert!(folder.songs(&[])[0].0.is_liked);
        // What isn't read out in the list counts too: it decides which commands a song has.
        folder.songs(&[SunoClip { is_trashed: Some(true), ..liked }]);
        let kept = &folder.songs(&[])[0].0;
        assert_eq!((kept.is_liked, kept.is_trashed), (true, Some(true)));
        assert_eq!(std::fs::read_to_string(folder.0.join("downloaded-songs.jsonl")).unwrap().lines().count(), 3);
    }

    #[test]
    fn a_folder_that_isnt_there_is_an_error() {
        assert!(songs_in(Path::new("no/such/folder"), &Record::at("unused".into()), &[]).is_err());
    }
}
