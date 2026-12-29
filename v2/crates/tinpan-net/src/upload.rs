//! The network thread's uploads: a song as one file, or in parts put together in Suno Studio (premier).

use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use tinpan_core::Error;
use tinpan_core::api::SunoApi;
use tinpan_core::billing::UploadLimits;
use tinpan_core::clip::SunoClip;
use tinpan_core::i18n::{plural, t, tf};
use tinpan_core::upload::{NewUpload, PartUploadError};

use super::Response;

/// Uploads a song, whole or in parts (premier).
pub(super) fn upload_song(api: &SunoApi, path: PathBuf, title: String, lyrics: String, limits: Option<UploadLimits>, premier: bool, report: &dyn Fn(Response)) -> Vec<Response> {
    let work = WorkFolder::new();
    let uploaded = if premier {
        upload_premier(api, &path, title, &lyrics, work.path(), &report)
    } else {
        let checking = || report(Response::Progress(tf("Suno is checking {0}. This can take a minute or two.", &[&title])));
        let ready = uploadable(&path, work.path(), limits);
        ready.and_then(|file| api.upload_song(&tinpan_core::update::client(), &file, &title, &lyrics, &checking)).map(|made| {
            // The song is made by now. When Suno doesn't show it yet, its id and title stand in for it, and the app
            // follows it like any new song.
            let known = SunoClip { id: made.clip_id.clone(), title: Some(made.title.clone()), ..SunoClip::default() };
            (as_shown(api, known), made)
        })
    };
    vec![uploaded.map(|(clip, made)| Response::Uploaded { clip: Box::new(clip), title: made.title, details_saved: made.details_saved }).unwrap_or_else(Response::Failed)]
}

/// The song as Suno has it now, or as it's known here when Suno doesn't give it.
fn as_shown(api: &SunoApi, known: SunoClip) -> SunoClip {
    match api.clips(&[known.id.as_str()]) {
        Ok(clips) => clips.into_iter().find(|c| c.id == known.id).unwrap_or(known),
        Err(e) => {
            log::warn!("The new upload {} didn't load: {e}", known.id);
            known
        }
    }
}

/// How old a work folder is when nothing can still be using it.
const LEFT_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// A folder of its own for one job's work (an upload, a song's stems), among the temporary files. Whoever needs it
/// makes it; it's removed when the job is over.
pub(super) struct WorkFolder(PathBuf);

impl WorkFolder {
    pub(super) fn new() -> Self {
        let name = format!("{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        Self(all_work().join(name))
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

fn all_work() -> PathBuf {
    std::env::temp_dir().join("TinPanWork")
}

/// Removes the work folders of jobs that Tin Pan was closed, or stopped working, in the middle of.
pub(super) fn clear_left_behind() {
    clear_old(&all_work(), LEFT_AFTER);
}

fn clear_old(all: &Path, age: Duration) {
    let Ok(folders) = std::fs::read_dir(all) else { return };
    for folder in folders.flatten() {
        let is_old = folder.metadata().and_then(|data| data.modified()).is_ok_and(|changed| changed.elapsed().is_ok_and(|since| since > age));
        if is_old && let Err(e) = std::fs::remove_dir_all(folder.path()) {
            log::warn!("Couldn't remove an old work folder: {e}");
        }
    }
}

impl Drop for WorkFolder {
    fn drop(&mut self) {
        if self.0.exists()
            && let Err(e) = std::fs::remove_dir_all(&self.0)
        {
            log::warn!("Couldn't remove a work folder: {e}");
        }
    }
}

/// The file to send, checked against the plan's lengths when Suno said them and the file's length can be read.
fn uploadable(path: &Path, work: &Path, limits: Option<UploadLimits>) -> Result<PathBuf, Error> {
    let file = as_suno_takes_it(path, work)?;
    if let Some(limits) = limits
        && let Some(seconds) = crate::song_source::length_of(&file).flatten()
    {
        limits.check(seconds).map_err(Error::api)?;
    }
    Ok(file)
}

/// The file as it is when Suno takes its type, otherwise converted to M4A in `work` (named like the original).
fn as_suno_takes_it(path: &Path, work: &Path) -> Result<PathBuf, Error> {
    let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if tinpan_core::upload::EXTENSIONS.contains(&extension.as_str()) {
        return Ok(path.to_path_buf());
    }
    std::fs::create_dir_all(work).map_err(|e| Error::Io(e.to_string()))?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "upload".into());
    let target = work.join(format!("{stem}.m4a"));
    if let Err(e) = crate::convert::to_m4a(path, &target) {
        log::warn!("Couldn't convert {extension} to M4A: {e}");
        return Err(Error::api(if cfg!(windows) {
            t("Windows couldn't turn this file into M4A for uploading. Try an MP3, WAV or M4A file.")
        } else {
            t("Tin Pan can't turn this kind of file into M4A on this system. Try an MP3, WAV or M4A file.")
        }));
    }
    Ok(target)
}

struct PremierUploadGuard<'a> {
    api: &'a SunoApi,
    parts: Vec<(String, f64)>,
    completed: bool,
}

impl<'a> PremierUploadGuard<'a> {
    fn new(api: &'a SunoApi) -> Self {
        Self {
            api,
            parts: Vec::new(),
            completed: false,
        }
    }

    fn push(&mut self, clip_id: String, duration: f64) {
        self.parts.push((clip_id, duration));
    }

    fn cleanup_to_trash(&mut self) {
        if !self.parts.is_empty() {
            let part_ids: Vec<&str> = self.parts.iter().map(|(id, _)| id.as_str()).collect();
            log::info!("Moving {} premier upload parts to trash", part_ids.len());
            if let Err((_, e)) = self.api.set_trashed(&part_ids, true) {
                log::warn!("Moving upload parts to trash failed: {e}");
            }
            self.parts.clear();
        }
    }
}

impl<'a> Drop for PremierUploadGuard<'a> {
    fn drop(&mut self) {
        if !self.completed {
            self.cleanup_to_trash();
        }
    }
}

/// What's said while a part waits out Suno's rate limit.
fn rate_limit_text(part_number: usize, delay: std::time::Duration) -> String {
    tf("Suno says too many requests. Trying part {0} again in {1}.", &[&part_number.to_string(), &plural(delay.as_secs() as i64, "{0} second", "{0} seconds")])
}

/// Asks every 4 seconds, for up to 10 minutes, until the rendered song is complete.
pub(super) fn rendered_clip(api: &SunoApi, rendered_id: &str) -> Result<SunoClip, Error> {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10 * 60);
    let mut finished_clip = None;
    while std::time::Instant::now() < until {
        thread::sleep(std::time::Duration::from_secs(4));
        match api.clips(&[rendered_id]) {
            Ok(clips) => {
                if let Some(clip) = clips.into_iter().find(|c| c.id == rendered_id) {
                    if clip.is_complete() {
                        finished_clip = Some(clip);
                        break;
                    }
                    if clip.status.as_deref() == Some("error") || clip.status.as_deref() == Some("failed") {
                        return Err(Error::api(t("Suno couldn't render the song in Studio.")));
                    }
                }
            }
            Err(e) if e.may_pass() => log::warn!("Polling rendered clip {rendered_id}: {e}"),
            Err(e) => return Err(e),
        }
    }
    finished_clip.ok_or_else(|| Error::api(t("Suno took too long processing the upload. It may still appear in your library later.")))
}

/// Premier upload: slices into parts with dynamic slice shrinking on moderation/rejection,
/// uploads each part, arranges them in Suno Studio, renders the full song via Studio fullsong_export,
/// and cleans up the part clips into the trash.
fn upload_premier(
    api: &SunoApi,
    path: &Path,
    title: String,
    lyrics: &str,
    work: &Path,
    report: &dyn Fn(Response),
) -> Result<(SunoClip, NewUpload), Error> {

    // If non-standard format (e.g. WMA), convert first
    let source_path = uploadable(path, work, None)?;

    // Load and decode the song for dynamic variable slicing
    let decoded = crate::song_source::DecodedSong::load(&source_path).map_err(|e| {
        log::warn!("Couldn't decode the song to upload it in parts: {e}");
        Error::api(t("Tin Pan can't read that file as audio."))
    })?;
    let sample_rate = decoded.sample_rate;
    let total_frames = decoded.total_frames;
    let min_slice_frames = sample_rate as usize; // 1 second minimum
    let default_slice_duration = 5.0; // 5.0 seconds
    let default_slice_frames = (default_slice_duration * sample_rate as f64).round() as usize;
    let estimated_total_parts = ((total_frames as f64) / (default_slice_frames as f64)).ceil() as usize;

    let slices_dir = work.join("slices");
    let _ = std::fs::create_dir_all(&slices_dir);

    let client = tinpan_core::update::client();
    let mut current_frame = 0;
    let mut candidate_frames = default_slice_frames.min(total_frames);
    let mut guard = PremierUploadGuard::new(api);
    let mut part_number = 0;
    let mut skipped_count = 0;

    while current_frame < total_frames {
        let remaining_frames = total_frames - current_frame;
        candidate_frames = candidate_frames.min(remaining_frames);
        let mut candidate_duration = candidate_frames as f64 / sample_rate as f64;
        part_number += 1;

        let part_path = slices_dir.join(format!("part_{part_number:03}.wav"));
        let mut actual_dur = decoded.write_slice(current_frame, candidate_frames, &part_path).map_err(Error::api)?;
        let part_name = format!("part_{part_number:03}.wav");

        let total_display = part_number.max(estimated_total_parts);
        report(Response::Progress(tf(
            "Uploading part {0} of {1}.",
            &[&part_number.to_string(), &total_display.to_string()],
        )));

        let mut attempt = 0;
        let max_retries = 5;
        let mut slice_done = false;

        while attempt < max_retries {
            attempt += 1;
            match api.upload_part(&client, &part_path, &part_name) {
                Ok(clip_id) => {
                    guard.push(clip_id, actual_dur);
                    current_frame += candidate_frames;
                    candidate_frames = default_slice_frames; // Reset for next segment
                    slice_done = true;
                    break;
                }
                Err(PartUploadError::RateLimited(delay)) => {
                    log::warn!("Rate limited on part {part_number}, waiting {}s", delay.as_secs());
                    report(Response::Progress(rate_limit_text(part_number, delay)));
                    thread::sleep(delay);
                }
                Err(PartUploadError::Rejected(reason)) => {
                    log::warn!("Part {part_number} rejected ({candidate_duration:.1}s): {reason}");
                    if candidate_frames > min_slice_frames {
                        let next_sec = (candidate_duration / 2.0).max(1.0);
                        candidate_frames = (next_sec * sample_rate as f64).round() as usize;
                        candidate_frames = candidate_frames.max(min_slice_frames).min(remaining_frames);
                        let new_sec = candidate_frames as f64 / sample_rate as f64;
                        report(Response::Progress(tf(
                            "Suno turned down part {0}. Trying it again at {1} seconds long.",
                            &[&part_number.to_string(), &format!("{new_sec:.1}")],
                        )));
                        // Re-slice with smaller duration and update actual_dur
                        actual_dur = decoded.write_slice(current_frame, candidate_frames, &part_path).map_err(Error::api)?;
                        candidate_duration = actual_dur;
                        attempt = 0; // Fresh attempt cycle for new slice duration
                    } else {
                        // Rejected even at 1 second minimum! Skip this 1 second region to keep going
                        let current_sec = current_frame as f64 / sample_rate as f64;
                        skipped_count += 1;
                        report(Response::Progress(tf(
                            "Suno turned down the audio at {0}. Skipping that part and carrying on.",
                            &[&tinpan_core::clip::format_time(current_sec)],
                        )));
                        current_frame += candidate_frames;
                        candidate_frames = default_slice_frames;
                        slice_done = true;
                        break;
                    }
                }
                Err(PartUploadError::Error(e)) => {
                    if attempt <= 2 && e.may_pass() {
                        log::warn!("Transient upload error on part {part_number}, retrying: {e}");
                        thread::sleep(std::time::Duration::from_secs(3));
                        continue;
                    }
                    return Err(e);
                }
            }
        }

        // Out of tries, at whatever length: stop, rather than try the same part forever.
        if !slice_done {
            return Err(Error::api(tf("Failed to upload part {0} after multiple attempts.", &[&part_number.to_string()])));
        }
    }

    if guard.parts.is_empty() {
        return Err(Error::api(t("Suno turned down every part of the audio.")));
    }

    if skipped_count > 0 {
        report(Response::Progress(plural(
            skipped_count,
            "All parts uploaded; {0} that Suno turned down was skipped.",
            "All parts uploaded; {0} that Suno turned down were skipped.",
        )));
    }

    // 3. Assemble and render in Suno Studio
    let progress_callback = |msg: &str| {
        report(Response::Progress(msg.to_string()));
    };
    let rendered_id = api.assemble_and_render_studio_song(&title, &guard.parts, &progress_callback)?;

    // 4. Poll until the rendered clip is complete
    let clip = rendered_clip(api, &rendered_id)?;

    // 5. Clean up temporary upload parts into Suno's trash
    guard.cleanup_to_trash();
    guard.completed = true;

    // 6. Set the title and lyrics, and show the song with them
    let details_saved = api.name_upload(&rendered_id, &title, lyrics);
    let clip = if details_saved { as_shown(api, clip) } else { clip };

    Ok((clip, NewUpload { clip_id: rendered_id, title, details_saved }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_old_work_folders_are_cleared_away() {
        let all = std::env::temp_dir().join(format!("tinpan-clear-old-{}", std::process::id()));
        std::fs::create_dir_all(all.join("one")).unwrap();
        clear_old(&all, Duration::from_secs(60));
        assert!(all.join("one").exists());
        std::thread::sleep(Duration::from_millis(20));
        clear_old(&all, Duration::ZERO);
        assert!(!all.join("one").exists());
        std::fs::remove_dir_all(all).unwrap();
    }

    #[test]
    fn a_file_suno_takes_is_sent_as_it_is_unless_its_length_is_refused() {
        // Three seconds long.
        let song = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/tone-opus.m4a");
        let work = std::env::temp_dir().join("tinpan-uploadable-test");
        let limits = |json: &str| Some(serde_json::from_str::<UploadLimits>(json).unwrap());
        for fits in [None, limits("{}"), limits(r#"{"min": 1, "max": 60}"#)] {
            assert_eq!(uploadable(&song, &work, fits).unwrap(), song);
        }
        assert!(uploadable(&song, &work, limits(r#"{"min": 6}"#)).unwrap_err().to_string().contains("at least 0:06"));
        assert!(uploadable(&song, &work, limits(r#"{"max": 2}"#)).unwrap_err().to_string().contains("up to 0:02"));
        assert!(!work.exists());
    }
}
