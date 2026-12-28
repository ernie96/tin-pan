//! Downloads. A song is written in a folder of its own under the app's download folder; the app then
//! puts what's there with the phone's music, where other apps find it, and empties the folder.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tinpan_core::Error;
use tinpan_core::billing::{BillingInfo, DownloadUsage};
use tinpan_core::clip::SunoClip;
use tinpan_core::i18n::{plural, t, tf};
use tinpan_core::{drm, files};
use tinpan_net::{Command, Extras, Network};

use crate::{State, failure, id_part, say};

pub const NO_EXTRAS: Extras = Extras { lyrics: false, timed_lyrics: false, details: false, cover: false };

/// Settings, Also save next to each download, as the app keeps them (in start, and in the Settings saved).
pub fn extras(kept: &Value) -> Extras {
    let on = |key: &str| kept[key] == true;
    Extras { lyrics: on("save_lyrics"), timed_lyrics: on("save_timed_lyrics"), details: on("save_details"), cover: on("save_cover") }
}

/// A chosen file's own name (as the phone showed it), made safe for a file name, with the copy's extension
/// when the name has none or lost it: what the file is goes by its extension.
fn own_name(request: &Value, copy: &Path) -> String {
    let given = request["name"].as_str().unwrap_or("").trim();
    let extension = copy.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let name = if given.is_empty() { copy.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() } else { files::clean(given) };
    let has_it = Path::new(&name).extension().is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case(&extension));
    if extension.is_empty() || has_it { name } else { format!("{name}.{extension}") }
}

/// A song file chosen on the phone, taken under its own name into a new folder for this one job (`kind`), since two
/// can run at once. With it, the name without its ending, for saying it.
pub(crate) fn take_in(request: &Value, chosen: &Path, kind: &str, state: &State) -> Result<(PathBuf, String), Error> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let dir = state.download_dir.join(kind).join(format!("{stamp}-{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).map_err(|e| Error::Io(e.to_string()))?;
    let path = dir.join(own_name(request, chosen));
    std::fs::rename(chosen, &path).or_else(|_| std::fs::copy(chosen, &path).map(drop)).map_err(|e| Error::Io(e.to_string()))?;
    let title = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    Ok((path, title))
}

pub(crate) fn folder(state: &State, clip: &SunoClip) -> PathBuf {
    state.download_dir.join(id_part(&clip.id))
}

/// An empty folder for one download: what an earlier try left behind must not be saved with it.
fn fresh_folder(state: &State, clip: &SunoClip) -> Result<PathBuf, Error> {
    let dir = folder(state, clip);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| Error::Io(e.to_string()))?;
    Ok(dir)
}

/// The free file ("mp3": an M4A, usually), a WAV on a paid plan, or the video.
pub fn download(clip: SunoClip, format: &str, state: &mut State, network: &Network) -> Result<Value, Error> {
    if state.downloading.contains(&clip.id) {
        return Ok(say(tf("Downloading {0}.", &[&clip.display_title()])));
    }
    let (command, said) = prepare(clip, format, state)?;
    network.send(command);
    Ok(say(said))
}

/// A WAV counts against the plan's downloads, so, as on the desktop, it's asked about first: the question, with
/// the request again to send on a yes; None when it's been answered, or isn't a WAV that would be fetched.
pub fn ask_before_wav(request: &Value, clip: &SunoClip, state: &State) -> Option<Value> {
    let free = state.billing.as_ref().and_then(BillingInfo::is_paid) == Some(false);
    if request["format"] != "wav" || request["sure"] == true || free || state.downloading.contains(&clip.id) {
        return None;
    }
    let left = state.billing.as_ref().and_then(BillingInfo::downloads_left);
    let question = tinpan_core::billing::wav_question(&clip.display_title(), clip.is_download_unlocked == Some(true), left);
    let mut again = request.clone();
    again["sure"] = json!(true);
    Some(json!({ "event": "confirm", "text": question, "ok": t("Download"), "request": again }))
}

/// The request for one download, and what to say about it.
fn prepare(clip: SunoClip, format: &str, state: &mut State) -> Result<(Command, String), Error> {
    let title = clip.display_title();
    let (format, extension, said) = match format {
        "wav" if state.billing.as_ref().and_then(BillingInfo::is_paid) == Some(false) => return Err(Error::api(t("WAV downloads need Pro or Premier."))),
        "wav" => ("wav", "wav".to_string(), tf("Asking Suno for a WAV of {0}.", &[&title])),
        "mp4" => ("mp4", "mp4".to_string(), tf("Downloading {0}.", &[&title])),
        _ => ("mp3", files::extension_of(Some(&drm::pick_media_url(&clip).0), "m4a"), tf("Downloading {0}.", &[&title])),
    };
    let path = fresh_folder(state, &clip)?.join(files::for_song(clip.title.as_deref(), &clip.id, &extension));
    state.downloading.insert(clip.id.clone());
    // Cleaned up after it's saved when Settings says so, as the desktop's Download MP3, WAV and all.
    let clean = crate::cleaning::for_download(format, state);
    if clean.is_some() {
        state.cleaning_ids.insert(clip.id.clone());
    }
    Ok((Command::Download { clip: Box::new(clip), format: format.into(), path, extras: state.extras, clean }, said))
}

// ── Download all, and the marked songs ──────────────────────────────

/// Songs waiting to be downloaded one after another, as the desktop's Download all does it: the free file
/// of each finished song, a line halfway through a long list, and a summary at the end.
#[derive(Default)]
pub struct Queue {
    /// Asked about, not started yet.
    pending: Vec<SunoClip>,
    waiting: std::collections::VecDeque<SunoClip>,
    /// The song being downloaded now.
    current: Option<String>,
    total: usize,
    saved: usize,
    failed: Vec<String>,
}

/// Download all, or the marked songs: the finished ones, after a yes.
pub fn download_many(clips: Vec<SunoClip>, marked: bool, state: &mut State) -> Result<Value, Error> {
    let finished: Vec<SunoClip> = clips.into_iter().filter(SunoClip::is_complete).collect();
    if finished.is_empty() {
        return Err(Error::api(if marked { t("None of the marked songs are finished.") } else { t("No finished songs in this list.") }));
    }
    let mut question = tf("Download {0}?", &[&plural(finished.len() as i64, "{0} song", "{0} songs")]);
    // In Settings' format: a WAV of each song not downloaded before counts against the plan's downloads.
    let free = state.billing.as_ref().and_then(BillingInfo::is_paid) == Some(false);
    if state.download_format == "wav" && !free {
        let new = finished.iter().filter(|clip| clip.is_download_unlocked != Some(true)).count();
        let left = state.billing.as_ref().and_then(BillingInfo::downloads_left);
        question = format!("{question} {}", tinpan_core::billing::wav_batch_cost(new, left));
    }
    state.queue.pending = finished;
    Ok(json!({ "event": "confirm", "text": question, "ok": t("Download"), "request": { "op": "download_many_go" } }))
}

/// The yes: the songs asked about join the queue, and the first starts.
pub fn download_many_go(state: &mut State) -> Value {
    let pending = std::mem::take(&mut state.queue.pending);
    let queue = &state.queue;
    // A song already waiting or downloading in the queue isn't added twice (Download all asked for again).
    let songs: Vec<SunoClip> = pending
        .into_iter()
        .filter(|song| queue.current.as_deref() != Some(song.id.as_str()) && queue.waiting.iter().all(|waiting| waiting.id != song.id))
        .collect();
    if songs.is_empty() {
        return json!({});
    }
    let said = tf("Downloading {0}.", &[&plural(songs.len() as i64, "{0} song", "{0} songs")]);
    let queue = &mut state.queue;
    // Songs added while others are still going join the same summary.
    if queue.current.is_none() && queue.waiting.is_empty() {
        (queue.total, queue.saved, queue.failed) = (0, 0, Vec::new());
    }
    queue.total += songs.len();
    queue.waiting.extend(songs);
    if queue.current.is_none() {
        // Said at the end if the first one fails at once.
        if let Some(summary) = next(state) {
            return summary;
        }
    }
    say(said)
}

/// Starts the next song; the summary when none is left.
fn next(state: &mut State) -> Option<Value> {
    state.queue.current = None;
    while let Some(clip) = state.queue.waiting.pop_front() {
        // Downloading already, on its own: it isn't fetched twice, and that download says how it went.
        if state.downloading.contains(&clip.id) {
            state.queue.total -= 1;
            continue;
        }
        let (id, title) = (clip.id.clone(), clip.display_title());
        // In Settings' download format, as the desktop's Download all: WAV on the free plan is MP3.
        let free = state.billing.as_ref().and_then(BillingInfo::is_paid) == Some(false);
        let format = if state.download_format == "wav" && free { "mp3".to_string() } else { state.download_format.clone() };
        match prepare(clip, &format, state) {
            Ok((command, _)) => {
                state.queue.current = Some(id);
                state.then.push(command);
                return None;
            }
            // The folder can't be written: every other song would fail the same way.
            Err(error) => {
                state.queue.failed.extend(std::iter::once(title).chain(state.queue.waiting.drain(..).map(|c| c.display_title())));
                return Some(say(format!("{} {error}", summary(&state.queue))));
            }
        }
    }
    (state.queue.total > 0).then(|| say(summary(&state.queue)))
}

fn summary(queue: &Queue) -> String {
    let mut said = tf("Downloaded {0} of {1}.", &[&queue.saved, &plural(queue.total as i64, "{0} song", "{0} songs")]);
    if !queue.failed.is_empty() {
        let named = if queue.failed.len() <= 3 { queue.failed.join(", ") } else { plural(queue.failed.len() as i64, "{0} song", "{0} songs") };
        said = format!("{said} {}", tf("Couldn't download: {0}.", &[&named]));
    }
    said
}

/// One of the queue's songs is done: what to say with it (halfway through a long list, or the summary at
/// the end), and the next one starts.
fn queued_done(state: &mut State, saved: bool, title: String) -> String {
    let queue = &mut state.queue;
    if saved {
        queue.saved += 1;
    } else {
        queue.failed.push(title);
    }
    let done = queue.saved + queue.failed.len();
    let halfway = (queue.total >= HALFWAY_FROM && done == queue.total / 2).then(|| tf("Halfway: {0} saved.", &[&queue.saved]));
    match next(state) {
        Some(summary) => summary["said"].as_str().unwrap_or_default().to_string(),
        None => halfway.unwrap_or_default(),
    }
}

/// A list this long hears a line halfway through, as on the desktop.
const HALFWAY_FROM: usize = 10;

fn is_queued(state: &State, clip: &SunoClip) -> bool {
    state.queue.current.as_deref() == Some(clip.id.as_str())
}

/// Suno's own download, after the question `failed` asks: the format asked for, whatever the free file was.
pub fn download_through_suno(clip: SunoClip, format: &str, state: &mut State, network: &Network) -> Result<Value, Error> {
    let format = if format == "wav" { "wav" } else { "mp3" };
    let said = tf("Downloading {0} through Suno.", &[&clip.display_title()]);
    if state.downloading.contains(&clip.id) {
        return Ok(say(said));
    }
    let path = fresh_folder(state, &clip)?.join(files::for_song(clip.title.as_deref(), &clip.id, format));
    let studio = state.billing.as_ref().is_some_and(BillingInfo::has_studio);
    state.downloading.insert(clip.id.clone());
    let clean = crate::cleaning::for_download(format, state);
    if clean.is_some() {
        state.cleaning_ids.insert(clip.id.clone());
    }
    network.send(Command::DownloadThroughSuno { clip: Box::new(clip), format: format.into(), path, extras: state.extras, studio, clean });
    Ok(say(said))
}

/// A download finished: the files in its folder, for the app to put with the phone's music.
pub fn saved(clip: &SunoClip, through_suno: bool, state: &mut State) -> Value {
    state.downloading.remove(&clip.id);
    if through_suno {
        // One fewer download left on the plan.
        state.then.push(Command::Account { say: None });
    }
    let dir = folder(state, clip);
    let files: Vec<Value> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_file())
        .map(|entry| json!({ "path": entry.path(), "name": entry.file_name().to_string_lossy() }))
        .collect();
    // One of many is said only halfway and at the end, not each time.
    let said = if is_queued(state, clip) { queued_done(state, true, clip.display_title()) } else { tf("Saved {0}.", &[&clip.display_title()]) };
    json!({ "event": "saved", "dir": dir, "files": files, "said": said, "level": "quiet" })
}

/// A download didn't work. When the free file was refused, Suno's own download is offered, with what it costs.
pub fn failed(clip: SunoClip, format: &str, error: &Error, offer: bool, state: &mut State) -> Option<Value> {
    state.downloading.remove(&clip.id);
    state.cleaning_ids.remove(&clip.id);
    let _ = std::fs::remove_dir_all(folder(state, &clip));
    if is_queued(state, &clip) {
        // Signed out, or nowhere to write: every other song would fail the same way. What did save is said too.
        if matches!(error, Error::SignInRequired(_) | Error::Io(_)) {
            let waiting = state.queue.waiting.drain(..).map(|c| c.display_title());
            state.queue.failed.extend(std::iter::once(clip.display_title()).chain(waiting));
            state.queue.current = None;
            // A sign-in that's needed goes as it came, so the app asks for one.
            if matches!(error, Error::SignInRequired(_)) {
                return Some(failure("failed", error, json!({})));
            }
            return Some(failure("failed", &Error::api(format!("{error} {}", summary(&state.queue))), json!({})));
        }
        let said = queued_done(state, false, clip.display_title());
        return (!said.is_empty()).then(|| say(said));
    }
    // Suno's own download gives the song, not its video.
    if !offer || format == "mp4" {
        return Some(failure("failed", error, json!({})));
    }
    let left = state.billing.as_ref().and_then(|b| b.download_usage.as_ref()).and_then(DownloadUsage::remaining);
    let cost = match (clip.is_download_unlocked == Some(true), left) {
        (true, _) => t("You've downloaded this song before, so it won't count against your downloads."),
        (false, Some(left)) => tf("Suno counts it as 1 of your {0} downloads left.", &[&left]),
        (false, None) => t("Suno counts it against your downloads."),
    };
    let problem = tf("The free file didn't download: {0}", &[&error]);
    let question = tf("{0} Use Suno's own download for \"{1}\" instead? {2}", &[&problem, &clip.display_title(), &cost]);
    Some(json!({ "event": "confirm", "text": question, "ok": t("Download"), "request": { "op": "download_suno", "format": format, "clip": clip } }))
}

// ── Suno's watermark ────────────────────────────────────────────────

/// Check or Strip Suno watermark, on a song file chosen on the phone (a download, which has left Tin Pan's
/// own folders by now). A stripped copy is saved with the downloads, named as the desktop names it.
pub fn watermark(request: &Value, strip: bool, state: &State) -> Result<Option<Command>, Error> {
    let picked = PathBuf::from(request["path"].as_str().unwrap_or(""));
    if !picked.is_file() {
        return Ok(None);
    }
    if !strip {
        return Ok(Some(Command::CheckWatermark { path: picked }));
    }
    // Under the file's own name, so the stripped copy is "Rain (no watermark).m4a".
    let (path, title) = take_in(request, &picked, "watermark", state)?;
    Ok(Some(Command::StripWatermark { title, path }))
}

/// Strip Suno watermark finished, `path` the chosen file in its own folder: the copy without the watermark goes
/// with the downloads, or why there's none is said.
pub fn stripped(title: &str, path: &Path, copy: Result<Option<PathBuf>, Error>) -> Value {
    let dir = path.parent().unwrap_or(path);
    let nothing_saved = |event: Value| {
        let _ = std::fs::remove_dir_all(dir);
        event
    };
    match copy {
        Ok(Some(copy)) => {
            // The original stays where it was on the phone; only the copy without the watermark is kept.
            let _ = std::fs::remove_file(path);
            let name = copy.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
            json!({ "event": "saved", "dir": dir, "files": [{ "path": copy, "name": name }], "said": tf("Removed Suno watermark from {0}.", &[&title]) })
        }
        Ok(None) => nothing_saved(say(t("No Suno watermark found."))),
        Err(e) => nothing_saved(failure("failed", &e, json!({}))),
    }
}

/// What Suno's checker said, in the desktop's words.
pub fn checked(verdict: Result<tinpan_core::c2pa::WatermarkVerdict, Error>) -> Value {
    use tinpan_core::c2pa::WatermarkVerdict;
    match verdict {
        Ok(WatermarkVerdict::VerifiedSuno) => say(t("Made with Suno: Suno's content credentials are present.")),
        Ok(WatermarkVerdict::NoSunoProvenance) => say(t("No Suno watermark found.")),
        Ok(WatermarkVerdict::Inconclusive) => say(t("Suno's checker could not tell if the song has a watermark.")),
        Err(e) => failure("failed", &e, json!({})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stripped_copy_is_saved_under_the_files_own_name() {
        let state = state("watermark");
        let picked = state.download_dir.parent().unwrap().join("picked-1.m4a");
        std::fs::create_dir_all(picked.parent().unwrap()).unwrap();
        std::fs::write(&picked, [1]).unwrap();
        let request = json!({ "path": picked, "name": "Rain (abc).m4a" });
        let Ok(Some(Command::StripWatermark { title, path })) = watermark(&request, true, &state) else { panic!("not sent") };
        assert_eq!(title, "Rain (abc)");
        // A second one started before the first is done has a folder of its own, and leaves the first alone.
        std::fs::write(&picked, [2]).unwrap();
        let Ok(Some(Command::StripWatermark { title: again, path: second })) = watermark(&request, true, &state) else { panic!("not sent") };
        assert!(path.is_file() && second.is_file() && path.parent() != second.parent());

        let copy = path.with_file_name("Rain (abc) (no watermark).m4a");
        std::fs::write(&copy, [1]).unwrap();
        let saved = stripped(&title, &path, Ok(Some(copy.clone())));
        assert_eq!((&saved["event"], &saved["files"][0]["name"]), (&json!("saved"), &json!("Rain (abc) (no watermark).m4a")));
        assert_eq!(saved["files"].as_array().unwrap().len(), 1, "the original isn't saved twice");
        assert!(copy.is_file() && !path.exists() && second.is_file());

        assert_eq!(stripped(&again, &second, Ok(None))["event"], "say");
        assert!(!second.parent().unwrap().exists() && copy.is_file(), "nothing to save: its folder goes, and only its own");
        assert_eq!(stripped(&again, &second, Err(Error::Io("full".into())))["event"], "failed");
        let _ = std::fs::remove_dir_all(state.download_dir.parent().unwrap());
    }

    fn rain() -> SunoClip {
        SunoClip::from_value(&json!({ "id": "abc", "title": "Rain", "status": "complete" })).unwrap()
    }

    #[test]
    fn a_wav_is_asked_about_first_and_sent_again_on_a_yes() {
        let state = state("wav-ask");
        let request = json!({ "op": "download", "format": "wav", "id": "abc" });
        let question = ask_before_wav(&request, &rain(), &state).expect("asked");
        assert_eq!(question["event"], "confirm");
        assert!(question["text"].as_str().unwrap().contains("Rain"));
        assert_eq!(question["request"]["sure"], true);
        assert!(ask_before_wav(&question["request"], &rain(), &state).is_none(), "answered");
        assert!(ask_before_wav(&json!({ "format": "mp3" }), &rain(), &state).is_none(), "only a WAV");
    }

    #[test]
    fn a_wav_question_says_what_it_costs() {
        assert!(tinpan_core::billing::wav_question("Rain", false, Some(3)).contains('3'));
        assert_ne!(tinpan_core::billing::wav_question("Rain", true, Some(3)), tinpan_core::billing::wav_question("Rain", false, Some(3)));
        assert!(tinpan_core::billing::wav_batch_cost(2, Some(9)).contains('9'));
    }

    fn state(name: &str) -> State {
        let dir = std::env::temp_dir().join(format!("tinpan-mobile-{name}-{}", std::process::id()));
        State::new(dir.join("songs"), dir.join("downloads"))
    }

    #[test]
    fn a_finished_download_lists_the_files_in_its_own_folder() {
        let mut state = state("saved");
        let dir = fresh_folder(&state, &rain()).unwrap();
        std::fs::write(dir.join("Rain (abc).m4a"), [1]).unwrap();
        let event = saved(&rain(), true, &mut state);
        assert_eq!((&event["event"], &event["files"][0]["name"]), (&json!("saved"), &json!("Rain (abc).m4a")));
        assert_eq!(event["files"].as_array().unwrap().len(), 1);
        assert!(event["said"].as_str().unwrap().contains("Rain"));
        assert!(matches!(state.then[..], [Command::Account { say: None }]), "a download through Suno changes how many are left");
        // The next download of the song starts from an empty folder.
        assert_eq!(std::fs::read_dir(fresh_folder(&state, &rain()).unwrap()).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(state.download_dir.parent().unwrap());
    }

    #[test]
    fn a_refused_free_file_offers_sunos_own_download_and_other_failures_are_just_said() {
        let mut state = state("failed");
        let offer = failed(rain(), "mp3", &Error::api("Refused."), true, &mut state).unwrap();
        assert_eq!(offer["event"], "confirm");
        assert!(offer["text"].as_str().unwrap().contains("Refused.") && offer["text"].as_str().unwrap().contains("Rain"));
        assert_eq!((&offer["request"]["op"], &offer["request"]["clip"]["id"]), (&json!("download_suno"), &json!("abc")));
        assert_eq!(failed(rain(), "mp3", &Error::api("No disk."), false, &mut state).unwrap()["event"], "failed");
        assert_eq!(failed(rain(), "mp4", &Error::api("Refused."), true, &mut state).unwrap()["event"], "failed", "there's no other way to a video");
    }

    fn song(id: &str, status: &str) -> SunoClip {
        SunoClip::from_value(&json!({ "id": id, "title": id, "status": status })).unwrap()
    }

    #[test]
    fn many_songs_download_one_after_another_and_are_summed_up_at_the_end() {
        let mut state = state("many");
        assert!(download_many(vec![song("x", "streaming")], false, &mut state).is_err(), "nothing finished");
        let asked = download_many(vec![song("a", "complete"), song("x", "streaming"), song("b", "complete")], false, &mut state).unwrap();
        assert_eq!(asked["event"], "confirm");
        assert!(asked["text"].as_str().unwrap().contains('2'), "only the finished ones");
        assert!(download_many_go(&mut state)["said"].as_str().unwrap().contains('2'));
        assert!(matches!(&state.then[..], [Command::Download { .. }]), "one at a time");
        assert_eq!(state.queue.current.as_deref(), Some("a"));
        let first = saved(&song("a", "complete"), false, &mut state);
        assert_eq!(first["said"], "", "nothing said between songs");
        assert_eq!(state.queue.current.as_deref(), Some("b"));
        let last = failed(song("b", "complete"), "mp3", &Error::api("Refused."), true, &mut state).unwrap();
        let said = last["said"].as_str().unwrap();
        // Another test may have switched the language: the numbers and the title are there whatever it is.
        assert!(said.contains('1') && said.contains('2') && said.contains('b'), "{said}");
        assert!(state.queue.current.is_none());
        assert_eq!(download_many_go(&mut state), json!({}), "asked once");
        let _ = std::fs::remove_dir_all(state.download_dir.parent().unwrap());
    }
}
