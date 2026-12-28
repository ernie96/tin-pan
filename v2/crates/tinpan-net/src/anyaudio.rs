//! The network thread's uploads to AnyAudio: the song's own file made into an MP3, or a file you chose.

use std::path::{Path, PathBuf};

use tinpan_core::Error;
use tinpan_core::anyaudio::{self, ApiKey, NewClip};
use tinpan_core::api::SunoApi;
use tinpan_core::clip::SunoClip;
use tinpan_core::i18n::t;

use crate::upload::WorkFolder;

/// A song's upload as its form had it.
#[derive(Debug, Clone)]
pub struct AnyAudioUpload {
    pub clip: SunoClip,
    /// An MP3 or FLAC to send; None sends the song as Suno has it, as an MP3.
    pub file: Option<PathBuf>,
    pub details: NewClip,
}

/// Uploads it and returns its link on AnyAudio.
pub(super) fn send(api: &SunoApi, key: &ApiKey, upload: &AnyAudioUpload) -> Result<String, Error> {
    if let Some(file) = &upload.file {
        return anyaudio::upload(key, file, &upload.details);
    }
    let work = WorkFolder::new();
    let file = as_anyaudio_takes_it(api.song_audio(&upload.clip)?, &upload.details.title, &upload.clip.id, work.path())?;
    anyaudio::upload(key, &file, &upload.details)
}

/// A song's audio as a file in `work` that AnyAudio takes: as it is when it's an MP3 or FLAC, otherwise (Suno's songs
/// are usually M4A) made into an MP3.
fn as_anyaudio_takes_it(audio: Vec<u8>, title: &str, id: &str, work: &Path) -> Result<PathBuf, Error> {
    std::fs::create_dir_all(work).map_err(|e| Error::Io(e.to_string()))?;
    let named = |ending: &str| work.join(tinpan_core::files::for_song(Some(title), id, ending));
    let write = |path: &Path, data: &[u8]| std::fs::write(path, data).map_err(|e| Error::Io(e.to_string()));
    let kind = tinpan_core::drm::detect_container(&audio);
    if anyaudio::EXTENSIONS.contains(&kind) {
        let file = named(kind);
        write(&file, &audio)?;
        return Ok(file);
    }
    let no_mp3 = |why: String| {
        log::warn!("Couldn't make an MP3 of {id} ({kind}): {why}");
        Error::api(t("Tin Pan couldn't make an MP3 of this song. Choose an MP3 or FLAC file in the form instead."))
    };
    let (wav, mp3) = (work.join("song.wav"), named("mp3"));
    write(&wav, &crate::song_source::as_wav(audio).map_err(no_mp3)?)?;
    crate::convert::to_mp3(&wav, &mp3).map_err(no_mp3)?;
    Ok(mp3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_anyaudio_takes_goes_as_it_is_and_the_work_folder_goes_afterwards() {
        let work = WorkFolder::new();
        for (audio, ending) in [(b"ID3\x04\0\0 song".as_slice(), "mp3"), (b"fLaC song".as_slice(), "flac")] {
            let file = as_anyaudio_takes_it(audio.to_vec(), "My: song", "1a2b3c4d-5e6f", work.path()).unwrap();
            assert_eq!(file.file_name().unwrap().to_str().unwrap(), format!("My_ song (1a2b3c4d).{ending}"));
            assert_eq!(std::fs::read(file).unwrap(), audio);
        }
        let folder = work.path().to_path_buf();
        drop(work);
        assert!(!folder.exists());
    }

    /// The file Suno sends, an Opus in M4A, as a whole MP3.
    #[cfg(windows)]
    #[test]
    fn a_suno_song_becomes_an_mp3_as_long_as_it_was() {
        let work = WorkFolder::new();
        let song = include_bytes!("../testdata/tone-opus.m4a").to_vec();
        let file = as_anyaudio_takes_it(song, "Tone", "1a2b3c4d-5e6f", work.path()).unwrap();
        assert_eq!(tinpan_core::drm::detect_container(&std::fs::read(&file).unwrap()), "mp3");
        let seconds = crate::song_source::length_of(&file).flatten().unwrap();
        assert!((seconds - 3.0).abs() < 0.15, "{seconds} seconds");
    }

    #[test]
    fn half_a_song_isnt_uploaded_as_if_it_were_whole() {
        let work = WorkFolder::new();
        let song = include_bytes!("../testdata/tone-opus.m4a");
        assert!(as_anyaudio_takes_it(song[..song.len() / 2].to_vec(), "Tone", "1a2b3c4d-5e6f", work.path()).is_err());
    }
}
