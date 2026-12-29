//! The network thread's downloads: one song, all of them, the extra files next to a song, and clean-up.

use std::path::{Path, PathBuf};

use tinpan_core::Error;
use tinpan_core::api::SunoApi;
use tinpan_core::clip::SunoClip;
use tinpan_core::config::CleanupConfig;
use tinpan_core::i18n::{plural, t, tf};

use super::{Extras, Response};

/// A folder for what Tin Pan keeps on this computer but could get again, the same place as Tin Pan 1's: "native" is for
/// sunscreen, which it unpacks.
pub(super) fn kept_here(name: &str) -> PathBuf {
    dirs::data_local_dir().unwrap_or_default().join(if cfg!(any(windows, target_os = "macos")) { "Tin Pan" } else { "tin-pan" }).join(name)
}

/// Cleans up a downloaded song with sunscreen; the cleaned file, or why it didn't work.
fn run_cleanup(path: &Path, options: &CleanupConfig) -> Result<PathBuf, Error> {
    tinpan_core::cleanup::clean(path, options, &kept_here("native"), crate::song_source::decode_to_wav)
}

pub(super) fn clean(title: &str, path: &Path, options: &CleanupConfig) -> Response {
    let result = run_cleanup(path, options);
    if let Err(e) = &result {
        log::warn!("Clean-up of {title} failed: {e}");
    }
    Response::Cleaned { title: title.to_string(), path: path.to_path_buf(), result }
}

/// Suno's WAV for "wav", otherwise the free file; where it was saved.
fn wav_or_free(api: &SunoApi, clip: &SunoClip, format: &str, path: &Path) -> Result<PathBuf, Error> {
    if format == "wav" { api.wav_url(&clip.id).and_then(|url| api.download_to(&url, path)).map(|()| path.to_path_buf()) } else { api.download_free(clip, path) }
}

/// A download that worked: its extra files, then that it's saved. With a clean-up, that's said first, as the
/// clean-up takes a while, and how the clean-up went follows.
pub(super) fn after_download(api: &SunoApi, clip: Box<SunoClip>, path: &Path, extras: Extras, through_suno: bool, cleaning: Option<CleanupConfig>, report: &dyn Fn(Response)) -> Vec<Response> {
    save_extras(api, &clip, path, extras);
    let title = clip.display_title();
    let mut out = vec![Response::Downloaded { clip, through_suno }];
    if let Some(options) = cleaning {
        report(out.remove(0));
        report(Response::Progress(tf("Cleaning up {0}.", &[&title])));
        out.push(clean(&title, path, &options));
    }
    out
}

/// Download all: each song through the free route, then cleaned up when chosen; one line halfway through a
/// long list, and a summary at the end, as Tin Pan 1 says them.
pub(super) fn download_all(api: &SunoApi, songs: &[(SunoClip, PathBuf)], format: &str, dir: &Path, extras: Extras, options: Option<&CleanupConfig>, report: &dyn Fn(Response)) -> Response {
    let (mut saved, mut cleaned, mut failed) = (0usize, 0usize, Vec::new());
    for (i, (clip, path)) in songs.iter().enumerate() {
        match wav_or_free(api, clip, format, path) {
            Ok(path) => {
                saved += 1;
                save_extras(api, clip, &path, extras);
                if let Some(options) = options
                    && run_cleanup(&path, options).is_ok()
                {
                    cleaned += 1;
                }
            }
            Err(e) => {
                log::warn!("Download all: one song failed: {e}");
                failed.push(clip.display_title());
                // Signed out, or the folder can't be written: every other song would fail the same way.
                if matches!(e, Error::SignInRequired(_) | Error::Io(_)) {
                    report(Response::Failed(e));
                    break;
                }
            }
        }
        if i + 1 == songs.len() / 2 && songs.len() >= 10 {
            report(Response::Progress(tf("Halfway: {0} saved.", &[&saved])));
        }
    }
    let folder = dir.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    let mut summary = tf("Downloaded {0} of {1} into {2}.", &[&saved, &plural(songs.len() as i64, "{0} song", "{0} songs"), &folder]);
    if options.is_some() && saved > 0 {
        summary += " ";
        summary += &if cleaned == saved { t("All of them are cleaned up.") } else { tf("{0} of them cleaned up; the log says why the others weren't.", &[&cleaned]) };
    }
    if !failed.is_empty() {
        summary += " ";
        summary += &if failed.len() <= 3 {
            tf("Couldn't download directly: {0}. Ctrl+D on one offers Suno's own download.", &[&failed.join(", ")])
        } else {
            tf("{0} couldn't be downloaded directly. Ctrl+D on one offers Suno's own download.", &[&failed.len()])
        };
    }
    Response::Progress(summary)
}

/// One song by the free route (or its video, or Suno's WAV); when that fails, Suno's own download is offered.
pub(super) fn download(api: &SunoApi, clip: Box<SunoClip>, format: String, path: PathBuf, extras: Extras, cleaning: Option<CleanupConfig>, report: &dyn Fn(Response)) -> Vec<Response> {
    let saved = match format.as_str() {
        "mp4" => match clip.video_url.as_deref().filter(|u| !u.is_empty()) {
            Some(url) => api.download_to(url, &path).map(|()| path.clone()),
            None => Err(Error::api(t("Suno gave no file address for this song."))),
        },
        _ => wav_or_free(api, &clip, &format, &path),
    };
    match saved {
        Ok(path) => after_download(api, clip, &path, extras, false, cleaning, report),
        Err(error) => {
            log::warn!("Download {} ({format}) failed directly: {error}", clip.id);
            let offer = format != "wav" && !matches!(error, Error::SignInRequired(_) | Error::Io(_));
            vec![Response::DownloadFailed { clip, format, path, error, offer, clean: cleaning }]
        }
    }
}

/// The files chosen in Settings next to a download: lyrics, timed lyrics (LRC), details and cover. The
/// song itself is saved; a missing extra file only goes to the log, as in Tin Pan 1.
fn save_extras(api: &SunoApi, clip: &SunoClip, audio: &Path, extras: Extras) {
    let stem = audio.with_extension("");
    let with = |ending: &str| PathBuf::from(format!("{}{ending}", stem.display()));
    let mut problems = Vec::new();
    if extras.lyrics && let Some(lyrics) = clip.lyrics() {
        problems.extend(std::fs::write(with(".txt"), lyrics).err().map(|e| e.to_string()));
    }
    if extras.details {
        problems.extend(std::fs::write(with(".details.txt"), clip.details_text()).err().map(|e| e.to_string()));
    }
    if extras.timed_lyrics {
        match api.timed_words(&clip.id) {
            Ok(words) if !words.is_empty() => {
                problems.extend(std::fs::write(with(".lrc"), tinpan_core::lyrics::lrc(clip, &words)).err().map(|e| e.to_string()));
            }
            Ok(_) => {}
            Err(e) => problems.push(e.to_string()),
        }
    }
    if extras.cover && let Some(cover) = clip.image_large_url.as_deref().or(clip.image_url.as_deref()).filter(|c| !c.is_empty()) {
        let path = with(&format!(".{}", tinpan_core::files::extension_of(Some(cover), "jpg")));
        problems.extend(api.download_to(cover, &path).err().map(|e| e.to_string()));
    }
    for problem in problems {
        log::warn!("Extra files for a download failed: {problem}");
    }
}
