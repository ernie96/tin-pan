//! Clean-up with sunscreen, as on the desktop: Settings' Clean-up steps, a download cleaned up after it's
//! saved (when Settings says so), and Clean up download on a song file chosen on the phone (downloads have
//! left Tin Pan's folders). sunscreen is built into the app here (tinpan-core's cleanup.rs).

use std::collections::VecDeque;
use std::path::PathBuf;

use serde_json::{Value, json};
use tinpan_core::Error;
use tinpan_core::clip::SunoClip;
use tinpan_core::config::CleanupConfig;
use tinpan_core::i18n::{t, tf};
use tinpan_net::Command;

use crate::{State, failure, plain};

/// A clean-up on its way: a download that waits for it before it's saved, or a song file chosen on the phone.
pub enum Job {
    Download { clip: Box<SunoClip>, through_suno: bool },
    /// The folder the chosen file was copied to, its own for each clean-up.
    Picked { dir: PathBuf },
}

/// The clean-up settings as the app keeps them, by key; numbers may come back as text.
const CHECKS: [&str; 9] = [
    "cleanup_after_download",
    "cleanup_keep_original",
    "cleanup_debuzz",
    "cleanup_gate",
    "cleanup_smooth",
    "cleanup_widen",
    "cleanup_excite",
    "cleanup_match",
    "cleanup_master",
];

/// The desktop's slider ranges: smoothing in milliseconds, widening in tenths, excite and loudness in dB.
const SMOOTH_MS: (f64, f64) = (20.0, 300.0);
const WIDEN_TENTHS: (f64, f64) = (0.0, 20.0);
const EXCITE_DB: (f64, f64) = (-12.0, 0.0);
const MASTER_LUFS: (f64, f64) = (-23.0, -6.0);

fn number(kept: &Value, key: &str) -> Option<f64> {
    kept[key].as_f64().or_else(|| kept[key].as_str().and_then(|s| s.trim().replace(',', ".").parse().ok()))
}

/// Where the app keeps the reference song chosen in Settings, under its files folder.
pub const REFERENCE_FOLDER: &str = "reference";

/// The clean-up settings from what the app keeps; sunscreen's own values where nothing is kept yet. The
/// reference song is kept by its name, in `files_dir`'s reference folder.
pub fn config(kept: &Value, files_dir: &std::path::Path) -> CleanupConfig {
    let mut c = CleanupConfig::default();
    let flag = |key: &str, default: bool| kept[key].as_bool().unwrap_or(default);
    c.after_download = flag("cleanup_after_download", c.after_download);
    c.keep_original = flag("cleanup_keep_original", c.keep_original);
    c.debuzz = flag("cleanup_debuzz", c.debuzz);
    c.gate = flag("cleanup_gate", c.gate);
    c.smooth = flag("cleanup_smooth", c.smooth);
    c.widen = flag("cleanup_widen", c.widen);
    c.excite = flag("cleanup_excite", c.excite);
    c.matching = flag("cleanup_match", c.matching);
    c.master = flag("cleanup_master", c.master);
    let within = |v: f64, (low, high): (f64, f64)| v.clamp(low, high).round();
    c.smooth_ms = number(kept, "cleanup_smooth_ms").map_or(c.smooth_ms, |v| within(v, SMOOTH_MS));
    c.widen_amount = number(kept, "cleanup_widen_tenths").map_or(c.widen_amount, |v| within(v, WIDEN_TENTHS) / 10.0);
    c.excite_db = number(kept, "cleanup_excite_db").map_or(c.excite_db, |v| within(v, EXCITE_DB));
    c.master_lufs = number(kept, "cleanup_master_lufs").map_or(c.master_lufs, |v| within(v, MASTER_LUFS));
    // A plain name only (the app keeps it under that name): never a way out of the folder.
    let reference = kept["cleanup_match_reference"].as_str().unwrap_or("").trim();
    if !reference.is_empty() && !reference.contains(['/', '\\']) && reference != ".." && reference != "." {
        c.match_reference = files_dir.join(REFERENCE_FOLDER).join(reference).display().to_string();
    }
    c
}

/// The settings to keep, from the form's values; a number that isn't one keeps what was kept.
pub fn saved(values: &Value, current: &Value) -> Value {
    let mut out = json!({});
    for key in CHECKS {
        out[key] = json!(values[key] == true);
    }
    out["cleanup_match_reference"] = json!(values["cleanup_match_reference"].as_str().unwrap_or("").trim());
    let nowhere = std::path::Path::new("");
    let was = config(current, nowhere);
    let chosen = config(values, nowhere);
    let numbers = [
        ("cleanup_smooth_ms", values, chosen.smooth_ms, was.smooth_ms),
        ("cleanup_widen_tenths", values, chosen.widen_amount * 10.0, was.widen_amount * 10.0),
        ("cleanup_excite_db", values, chosen.excite_db, was.excite_db),
        ("cleanup_master_lufs", values, chosen.master_lufs, was.master_lufs),
    ];
    for (key, given, value, kept) in numbers {
        out[key] = json!(if number(given, key).is_some() { value } else { kept }.to_string());
    }
    out
}

/// Settings' Clean-up section, in the desktop's order and words. The reference song is chosen on the phone and
/// kept by the app; its name shows in the box, which Clear empties.
pub fn fields(current: &Value) -> Vec<Value> {
    let c = config(current, std::path::Path::new(""));
    let reference = current["cleanup_match_reference"].as_str().unwrap_or("");
    let check = |id: &str, label: &str, value: bool| json!({ "id": id, "label": plain(t(label)), "kind": "check", "value": value });
    let amount = |id: &str, label: &str, value: f64| json!({ "id": id, "label": plain(t(label)), "kind": "number", "signed": true, "value": value.round().to_string() });
    let recommended = CleanupConfig { after_download: c.after_download, keep_original: c.keep_original, ..CleanupConfig::default() };
    let fill = json!({
        "fields": {
            "cleanup_debuzz": recommended.debuzz, "cleanup_gate": recommended.gate, "cleanup_smooth": recommended.smooth,
            "cleanup_smooth_ms": recommended.smooth_ms.to_string(), "cleanup_widen": recommended.widen,
            "cleanup_widen_tenths": (recommended.widen_amount * 10.0).to_string(), "cleanup_excite": recommended.excite,
            "cleanup_excite_db": recommended.excite_db.to_string(), "cleanup_match": recommended.matching,
            "cleanup_match_reference": recommended.match_reference,
            "cleanup_master": recommended.master, "cleanup_master_lufs": recommended.master_lufs.to_string(),
        },
        "if_empty": {},
        "said": t("Clean-up steps set to sunscreen's recommended ones."),
    });
    vec![
        json!({ "kind": "heading", "label": t("Clean-up (sunscreen)") }),
        json!({ "kind": "note", "label": tf("sunscreen {0}, by Alan Bradburne (MIT license), cleans up on this phone; nothing is uploaded. The result is always a 24-bit WAV, named like the download with (clean) added.", &[&tinpan_core::cleanup::VERSION]) }),
        check("cleanup_after_download", "Clean up after Download MP3, Download WAV and Download all", c.after_download),
        check("cleanup_keep_original", "Keep the downloaded file next to the cleaned-up WAV", c.keep_original),
        json!({ "kind": "heading", "label": t("Clean-up steps:") }),
        check("cleanup_debuzz", "Remove the decoder buzz", c.debuzz),
        check("cleanup_gate", "Only remove haze you can hear (hearing model)", c.gate),
        check("cleanup_smooth", "Steady the flutter of what is left", c.smooth),
        amount("cleanup_smooth_ms", "Flutter smoothing window, milliseconds (sunscreen uses 85)", c.smooth_ms),
        check("cleanup_widen", "Widen the highs", c.widen),
        amount("cleanup_widen_tenths", "Widening amount in tenths (10 matches the rest of the track, 5 is half)", c.widen_amount * 10.0),
        check("cleanup_excite", "Rebuild the top octave above the MP3 cut-off (excite)", c.excite),
        amount("cleanup_excite_db", "Top octave level, dB below the natural slope (sunscreen uses -3)", c.excite_db),
        check("cleanup_match", "Match the tone of commercial masters", c.matching),
        json!({ "id": "cleanup_match_reference", "label": plain(t("Or match this song instead (MP3 or WAV; empty uses the average of 12 pop masters)")), "kind": "text", "read_only": true, "value": reference }),
        json!({ "kind": "button", "label": plain(t("Choose reference...")), "pick": { "mime": "audio/*", "folder": REFERENCE_FOLDER, "field": "cleanup_match_reference", "said": t("Clean-up matches the tone of {0}.") } }),
        json!({ "kind": "button", "label": plain(t("Clear")), "stay": true, "fill": { "fields": { "cleanup_match_reference": "" }, "if_empty": {}, "said": t("Clean-up matches the average of commercial pop masters.") }, "request": {} }),
        check("cleanup_master", "Master the loudness", c.master),
        amount("cleanup_master_lufs", "Loudness target, LUFS (-14 is the streaming standard, -9 is loud like a single)", c.master_lufs),
        json!({ "kind": "button", "label": plain(t("Use the recommended clean-up steps")), "stay": true, "fill": fill, "request": {} }),
    ]
}

/// Settings saved: the reference songs chosen and not kept (another chosen since, or cleared) are removed.
pub fn tidy_references(files_dir: &std::path::Path, kept: &Value) {
    if files_dir.as_os_str().is_empty() {
        return;
    }
    let keep = kept["cleanup_match_reference"].as_str().unwrap_or("");
    for entry in std::fs::read_dir(files_dir.join(REFERENCE_FOLDER)).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy() != keep {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Settings' clean-up for a download, when it's to be cleaned up after it's saved: not for a video.
pub fn for_download(format: &str, state: &State) -> Option<CleanupConfig> {
    (format != "mp4" && state.cleanup.after_download).then(|| state.cleanup.clone())
}

/// A download finished that's to be cleaned up: it waits for the clean-up, which the network thread runs next.
/// None when it isn't one of those.
pub fn downloaded(clip: &SunoClip, through_suno: bool, state: &mut State) -> Option<()> {
    state.cleaning_ids.remove(&clip.id).then(|| state.clean_jobs.push_back(Job::Download { clip: Box::new(clip.clone()), through_suno }))
}

/// Clean up download, on a song file chosen on the phone: copied under its own name into a folder of its own
/// (two can run at once) and cleaned up there; only the cleaned-up WAV is kept (the chosen file stays where it was).
pub fn picked(request: &Value, state: &mut State) -> Result<Option<Command>, Error> {
    let chosen = PathBuf::from(request["path"].as_str().unwrap_or(""));
    if !chosen.is_file() {
        return Ok(None);
    }
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let dir = state.download_dir.join("cleanup").join(format!("{stamp}-{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).map_err(|e| Error::Io(e.to_string()))?;
    let path = dir.join(crate::saving::own_name(request, &chosen));
    std::fs::rename(&chosen, &path).or_else(|_| std::fs::copy(&chosen, &path).map(drop)).map_err(|e| Error::Io(e.to_string()))?;
    let title = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let options = CleanupConfig { keep_original: false, ..state.cleanup.clone() };
    state.clean_jobs.push_back(Job::Picked { dir });
    Ok(Some(Command::Clean { title, path, options }))
}

/// A clean-up finished, `path` the file it cleaned: the download that waited for it is saved, cleaned-up WAV and
/// all (and the download, when Settings keeps it), or the chosen file's cleaned-up WAV is; or why it didn't work.
pub fn cleaned(title: &str, path: &std::path::Path, result: Result<PathBuf, Error>, state: &mut State) -> Value {
    // The job whose folder the cleaned file is in.
    let folder = path.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
    let at = state.clean_jobs.iter().position(|job| match job {
        Job::Download { clip, .. } => crate::saving::folder(state, clip) == folder,
        Job::Picked { dir } => *dir == folder,
    });
    match at.and_then(|at| state.clean_jobs.remove(at)) {
        Some(Job::Download { clip, through_suno }) => {
            let saved_line = tf("Saved {0}.", &[&clip.display_title()]);
            let mut saved = crate::saving::saved(&clip, through_suno, state);
            // A song of Download all keeps what that says (halfway, or the summary at the end).
            let said = saved["said"].as_str().unwrap_or("").to_string();
            let said = match &result {
                Ok(_) if said == saved_line => tf("Cleaned up {0}.", &[&title]),
                Ok(_) => said,
                Err(error) => format!("{said} {error}"),
            };
            saved["said"] = json!(said.trim());
            if result.is_err() {
                saved["level"] = json!("error");
            }
            saved
        }
        Some(Job::Picked { dir }) => {
            match result {
                Ok(path) => {
                    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    json!({ "event": "saved", "dir": dir, "files": [{ "path": path, "name": name }], "said": tf("Cleaned up {0}.", &[&title]), "level": "quiet" })
                }
                Err(error) => {
                    let _ = std::fs::remove_dir_all(&dir);
                    failure("failed", &error, json!({}))
                }
            }
        }
        None => match result {
            Ok(_) => crate::quiet(tf("Cleaned up {0}.", &[&title])),
            Err(error) => failure("failed", &error, json!({})),
        },
    }
}

/// Jobs waiting, for the State.
pub type Jobs = VecDeque<Job>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back_within_the_desktops_ranges() {
        let kept = json!({ "cleanup_after_download": true, "cleanup_smooth_ms": "500", "cleanup_widen_tenths": 5, "cleanup_master_lufs": "-9" });
        let c = config(&kept, std::path::Path::new("files"));
        assert!(c.after_download && c.keep_original, "kept, and sunscreen's own where nothing is kept");
        assert!(c.match_reference.is_empty(), "the pop masters' average");
        let chosen = config(&json!({ "cleanup_match_reference": "Song.mp3" }), std::path::Path::new("files"));
        assert_eq!(std::path::PathBuf::from(chosen.match_reference), std::path::Path::new("files").join(REFERENCE_FOLDER).join("Song.mp3"));
        assert!(config(&json!({ "cleanup_match_reference": "../x" }), std::path::Path::new("files")).match_reference.is_empty(), "no way out of the folder");
        assert_eq!(saved(&json!({ "cleanup_match_reference": " Song.mp3 " }), &kept)["cleanup_match_reference"], "Song.mp3");
        assert_eq!((c.smooth_ms, c.widen_amount, c.master_lufs, c.excite_db), (300.0, 0.5, -9.0, -3.0));
        let values = json!({ "cleanup_after_download": false, "cleanup_debuzz": true, "cleanup_smooth_ms": "nonsense", "cleanup_excite_db": "-6" });
        let out = saved(&values, &kept);
        assert_eq!((&out["cleanup_after_download"], &out["cleanup_smooth_ms"], &out["cleanup_excite_db"]), (&json!(false), &json!("300"), &json!("-6")));
        let form = fields(&kept);
        assert!(form.iter().all(|f| !f["label"].as_str().unwrap_or("").contains('_')));
        assert_eq!(form.last().unwrap()["fill"]["fields"]["cleanup_smooth_ms"], "85");
    }

    #[test]
    fn a_download_to_clean_up_waits_for_it_and_a_chosen_file_keeps_only_the_cleaned_one() {
        let dir = std::env::temp_dir().join(format!("tinpan-cleaning-{}", std::process::id()));
        let mut state = State::new(dir.join("songs"), dir.join("downloads"));
        let clip = SunoClip::from_value(&json!({ "id": "abc", "title": "Rain", "status": "complete" })).unwrap();
        assert!(downloaded(&clip, false, &mut state).is_none(), "not one to clean up");
        state.cleaning_ids.insert("abc".into());
        assert!(downloaded(&clip, false, &mut state).is_some());
        // Two clean-ups at once, the chosen file named like the song: each answer goes to its own by its folder.
        std::fs::create_dir_all(&dir).unwrap();
        let chosen = dir.join("picked.m4a");
        std::fs::write(&chosen, [1]).unwrap();
        let Ok(Some(Command::Clean { title, path, options })) = picked(&json!({ "path": chosen, "name": "Rain" }), &mut state) else { panic!("not sent") };
        assert_eq!((title.as_str(), options.keep_original), ("Rain", false));
        assert_eq!(path.file_name().unwrap(), "Rain.m4a", "a name without an extension takes the file's");
        let song_file = crate::saving::folder(&state, &clip).join("Rain.m4a");
        let saved = cleaned("Rain", &song_file, Ok(PathBuf::from("x")), &mut state);
        assert_eq!((&saved["event"], &saved["said"]), (&json!("saved"), &json!(tf("Cleaned up {0}.", &[&"Rain"]))));
        assert!(saved["files"].as_array().unwrap().is_empty(), "the download's own folder, not the chosen file's");
        let out = path.with_file_name("Rain (clean).wav");
        std::fs::write(&out, [1]).unwrap();
        let saved = cleaned("Rain", &path, Ok(out), &mut state);
        assert_eq!(saved["files"].as_array().unwrap().len(), 1);
        assert!(state.clean_jobs.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
