//! Upload a song, as the desktop's (Library menu): the app has the user choose a file on the phone and
//! copies it where this code can read it; then the form names it and confirms the rights, and it's sent.
//! The new song goes to the top of the library and is followed until Suno has it ready.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tinpan_core::Error;
use tinpan_core::billing::BillingInfo;
use tinpan_core::clip::SunoClip;
use tinpan_core::i18n::{t, tf};
use tinpan_net::Command;

use crate::{State, making, plain};

/// The longest title the form takes, as on the desktop.
const LONGEST_TITLE: usize = 100;

fn methods() -> Vec<String> {
    vec![t("Normal upload"), t("Premier upload (requires Suno Premier, takes longer)")]
}

/// The form for the file just chosen; `name` is the file's own name on the phone.
pub fn form(path: &str, name: &str) -> Result<Value, Error> {
    if !Path::new(path).is_file() {
        return Err(Error::api(t("Tin Pan can't read that file as audio.")));
    }
    let stem = Path::new(name).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let fields = json!([
        { "id": "title", "label": plain(t("_Title")), "kind": "text", "value": stem },
        { "id": "lyrics", "label": plain(t("_Lyrics (optional)")), "kind": "lines", "value": "" },
        { "id": "method", "label": plain(t("Upload _method")), "kind": "choice", "choices": methods(), "value": 0 },
        { "id": "rights", "label": plain(t("I _own this audio or have the rights to upload it, and I accept Suno's terms for uploads (suno.com/terms)")), "kind": "check", "value": false },
        { "kind": "button", "label": t("Upload"), "request": { "op": "upload", "path": path, "name": stem } },
    ]);
    let intro = tf("Uploads {0} to your Suno account, where it becomes a song you can play, extend, cover and remaster. Suno takes MP3, M4A, WAV, FLAC, OGG and AAC files, and checks each upload; it may refuse music it finds is copyrighted.", &[&name]);
    Ok(json!({ "event": "form", "title": t("Upload a song"), "intro": intro, "fields": fields }))
}

/// The form came back: sent once the rights are confirmed and the plan allows the method.
pub fn upload(request: &Value, state: &mut State) -> Result<Value, Error> {
    let values = &request["values"];
    if values["rights"].as_bool() != Some(true) {
        return Err(Error::api(t("Nothing was uploaded. Suno needs you to confirm the rights first.")));
    }
    let path = PathBuf::from(request["path"].as_str().unwrap_or(""));
    if !path.is_file() {
        return Err(Error::api(t("Tin Pan can't read that file as audio.")));
    }
    let premier = values["method"].as_u64() == Some(1);
    if premier && state.billing.as_ref().is_some_and(|billing| !billing.is_premier()) {
        return Err(Error::api(t("Premier upload requires a Suno Premier plan.")));
    }
    let typed: String = values["title"].as_str().unwrap_or("").trim().chars().take(LONGEST_TITLE).collect();
    let title = if typed.is_empty() { request["name"].as_str().unwrap_or("").to_string() } else { typed };
    let said = if premier { tf("Uploading {0} with Premier upload. This takes a few minutes.", &[&title]) } else { tf("Uploading {0}.", &[&title]) };
    let limits = state.billing.as_ref().and_then(|billing: &BillingInfo| billing.audio_upload_limits);
    let lyrics = values["lyrics"].as_str().unwrap_or("").trim().to_string();
    state.then.push(Command::UploadSong { path, title, lyrics, limits, premier });
    Ok(crate::say(said))
}

/// The new song goes to the top of the library and is followed until Suno has it ready.
pub fn uploaded(clip: &SunoClip, title: &str, details_saved: bool, state: &mut State) -> Value {
    let mut added = making::started(std::slice::from_ref(clip), true, state);
    if details_saved {
        added["said"] = json!(tf("Uploaded {0}. It's at the top of your library.", &[&title]));
    } else {
        added["said"] = json!(tf("Uploaded {0}, but Suno didn't save its title and lyrics. Use Edit title and lyrics to set them.", &[&title]));
        added["level"] = json!("error");
    }
    added
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_upload_needs_the_rights_confirmed() {
        let file = std::env::temp_dir().join(format!("tinpan-upload-test-{}.mp3", std::process::id()));
        std::fs::write(&file, [1]).unwrap();
        let path = file.to_string_lossy().to_string();
        assert!(form("nowhere.mp3", "nowhere.mp3").is_err());
        let form = form(&path, "My Song.mp3").unwrap();
        assert_eq!(form["fields"][0]["value"], "My Song");
        let mut request = form["fields"][4]["request"].clone();
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        request["values"] = json!({ "title": "", "rights": false });
        assert!(upload(&request, &mut state).is_err());
        assert!(state.then.is_empty());
        request["values"] = json!({ "title": " ", "rights": true, "method": 0 });
        upload(&request, &mut state).unwrap();
        assert!(matches!(state.then.pop(), Some(Command::UploadSong { title, premier: false, .. }) if title == "My Song"));
        let _ = std::fs::remove_file(file);
    }
}
