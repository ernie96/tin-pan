//! Upload to AnyAudio, as the desktop's (Song menu, Sharing): a form with everything AnyAudio lets an upload say, then
//! the song goes up and its link is copied. The app keeps the API key, sealed, as it keeps the sign-in: it hands it
//! over at the start and stores what an `any_audio_key` event brings.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tinpan_core::Error;
use tinpan_core::anyaudio::{self, ApiKey, NewClip, Privacy, Question, Tags, parse_publish_date, publish_date_text};
use tinpan_core::clip::SunoClip;
use tinpan_core::i18n::{t, tf};
use tinpan_net::{AnyAudioUpload, Command};

use crate::from_song::{Sent, check, choice, finished, lines, text};
use crate::{State, failure, plain, say};

/// The requests that aren't about a song: a key given (the song waiting for it comes with it), and the key removed.
pub const OPS: [&str; 2] = ["any_audio_key", "any_audio_forget"];

/// Where the app puts a file chosen in the form, in its own files; and where one being sent waits, in the downloads.
const FOLDER: &str = "anyaudio";

/// It's the phone's, not the Suno account's: a sign-out leaves it as it is.
#[derive(Default)]
pub struct AnyAudio {
    key: Option<ApiKey>,
    /// The last song asked for, by id: its form opens, once, when AnyAudio's tags are here.
    wanted: Option<String>,
    /// Uploads that didn't work, by song: the form opens with them the next time.
    unsent: HashMap<String, AnyAudioUpload>,
}

/// The app starts: the key it has kept. Nothing is on its way yet, so files chosen before can go.
pub fn start(key: &str, state: &mut State) {
    state.any_audio.key = ApiKey::parse(key);
    clear(&state.files_dir);
    clear(&state.download_dir);
}

fn clear(own: &Path) {
    if !own.as_os_str().is_empty() {
        let _ = std::fs::remove_dir_all(own.join(FOLDER));
    }
}

pub fn asked(op: &str, request: &Value, state: &mut State) -> Result<Value, Error> {
    if op == "any_audio_forget" {
        if state.any_audio.key.take().is_none() {
            return Err(no_key());
        }
        return Ok(json!({ "event": "any_audio_key", "any_audio_key": "", "said": t("AnyAudio API key removed from Tin Pan. It still works until you delete it on anyaud.io.") }));
    }
    // From the key's own form, or typed into Settings' question.
    let typed = request["key"].as_str().or(request["values"]["key"].as_str()).unwrap_or("");
    let key = ApiKey::parse(typed).ok_or_else(|| Error::api(t("That isn't an API key. Copy it from anyaud.io and paste it here.")))?;
    let mut kept = json!({ "event": "any_audio_key", "any_audio_key": key.as_str() });
    state.any_audio.key = Some(key);
    // Its upload form comes next, and says enough.
    match crate::clip(request) {
        Ok(clip) => ask_for_tags(clip, state),
        Err(_) => kept["said"] = json!(t("AnyAudio API key saved.")),
    }
    Ok(kept)
}

fn no_key() -> Error {
    Error::api(t("There's no AnyAudio API key. Set one in Settings, under AnyAudio."))
}

/// Upload to AnyAudio, in a song's actions: its form comes with AnyAudio's tags, after the key's when there's none yet.
pub fn wanted(clip: SunoClip, state: &mut State) -> Result<Value, Error> {
    finished(&clip)?;
    if state.any_audio.key.is_none() {
        return Ok(key_form(&clip));
    }
    ask_for_tags(clip, state);
    Ok(json!({}))
}

fn ask_for_tags(clip: SunoClip, state: &mut State) {
    state.any_audio.wanted = Some(clip.id.clone());
    state.then.push(Command::AnyAudioTags { clip: Box::new(clip) });
}

fn how_to_get_a_key() -> String {
    t("Tin Pan uploads to AnyAudio (anyaud.io) with an API key you make there. Sign in on their site, go to Services from your home page, then the API tab, and make a new key. When it asks for the scope, choose only audio.upload, then press Copy to clipboard and paste the key here. Tin Pan keeps it encrypted on this phone and sends it only to AnyAudio.")
}

fn key_form(clip: &SunoClip) -> Value {
    json!({
        "event": "form",
        "title": t("AnyAudio API key"),
        "intro": how_to_get_a_key(),
        "fields": [
            // `kind` "key": typed or pasted as it is, with nothing corrected or suggested.
            { "id": "key", "label": plain(t("AnyAudio API _key")), "kind": "key", "value": "" },
            { "kind": "button", "label": t("Save"), "request": { "op": "any_audio_key", "clip": clip } },
        ],
    })
}

/// Settings' part: what the key is for, and the buttons that set and remove it. Both act at once, without Save.
pub fn settings_fields() -> [Value; 4] {
    [
        json!({ "kind": "heading", "label": t("AnyAudio") }),
        json!({ "kind": "note", "label": how_to_get_a_key() }),
        json!({
            "kind": "button",
            "label": plain(t("Set the AnyAudio API key...")),
            "stay": true,
            "request": { "op": "any_audio_key" },
            "ask": { "field": "key", "kind": "key", "title": t("AnyAudio API key"), "ok": t("Save") },
        }),
        json!({ "kind": "button", "label": t("Remove the AnyAudio API key"), "stay": true, "request": { "op": "any_audio_forget" } }),
    ]
}

/// AnyAudio's tags came: the form opens, as it was left if AnyAudio didn't take this song before.
pub fn tags_read(clip: &SunoClip, tags: Result<Tags, Error>, state: &mut State) -> Option<Value> {
    state.any_audio.wanted.take_if(|wanted| *wanted == clip.id)?;
    let tags = match tags {
        Ok(tags) => tags,
        Err(error) => return Some(failure("failed", &error, json!({}))),
    };
    if !tags.choices.iter().any(|tag| tag.is_ai_generated()) {
        log::warn!("AnyAudio has no AI generated tag now; nothing is ticked by itself");
    }
    // A file chosen in a form that was closed again isn't this one's.
    clear(&state.files_dir);
    Some(match state.any_audio.unsent.get(&clip.id) {
        Some(before) => form(clip, &before.details, before.file.as_deref(), &tags),
        None => form(clip, &NewClip::for_song(&clip.display_title(), &tags), None, &tags),
    })
}

/// A box that's asked about before it changes to `to`: the app leaves it as it was until the answer is yes.
fn asking(mut check: Value, to: bool, (title, question): Question, ok: String) -> Value {
    check["ask"] = json!({ "to": to, "title": title, "text": question, "ok": ok });
    check
}

fn form(clip: &SunoClip, details: &NewClip, file: Option<&Path>, tags: &Tags) -> Value {
    let heading = |label: String| json!({ "kind": "heading", "label": label });
    let file_name = file.and_then(Path::file_name).map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
    // The boxes come last, under their headings: a screen reader moves by those, and what follows one belongs to it.
    let mut fields = vec![
        text("title", "_Title", &details.title),
        lines("description", "_Description", &details.description),
        choice("who", "_Who can open it", Privacy::ALL.map(Privacy::label).to_vec(), Privacy::ALL.iter().position(|p| *p == details.privacy).unwrap_or(0)),
        json!({ "id": "file", "label": plain(t("MP3 or FLAC _file to send (empty sends the song as an MP3)")), "kind": "text", "read_only": true, "value": file_name }),
        json!({ "kind": "button", "label": t("Choose the file to send to AnyAudio"), "pick": { "mime": "audio/*", "folder": FOLDER, "field": "file" } }),
        json!({ "kind": "button", "label": t("Send the song itself"), "stay": true, "fill": { "fields": { "file": "" }, "if_empty": {}, "said": t("The song is sent as an MP3.") }, "request": {} }),
        text("codes", "Your own _codes for it, separated by commas (optional)", &details.identifiers),
        text("publish", "_Publish date, like 2026-12-31 18:00 (empty is now)", &publish_date_text(details.publish_at)),
        heading(t("Tags")),
    ];
    fields.extend(tags.choices.iter().map(|tag| {
        // In AnyAudio's own words, whatever is in them.
        let tick = json!({ "id": tag_box(tag.id), "label": tag.label(), "kind": "check", "value": details.tags.contains(&tag.id) });
        if tag.is_ai_generated() { asking(tick, false, anyaudio::ai_tag_warning(), t("Take it off")) } else { tick }
    }));
    fields.extend([
        heading(t("On its page")),
        check("comments", "Comments are allowed", details.comments),
        check("likes", "Likes are allowed", details.likes),
        check("show_views", "Everyone sees how often it was played", details.show_views),
        check("show_downloads", "Everyone sees how often it was downloaded", details.show_downloads),
        heading(t("Paid options")),
        asking(check("premium", "Use a premium clip credit, for a bigger file", details.premium), true, anyaudio::premium_warning(), t("Use a credit")),
    ]);
    if tags.promoted.is_some() {
        let promote = check("promote", "Promote it, for a promotion credit now and one more each day", details.promoted.is_some());
        fields.push(asking(promote, true, anyaudio::promotion_warning(), t("Promote it")));
    }
    let offered: Vec<i64> = tags.choices.iter().map(|tag| tag.id).collect();
    fields.push(json!({ "kind": "button", "label": t("Upload"), "request": { "op": "any_audio_upload", "clip": clip, "tags": offered, "promoted": tags.promoted } }));
    let intro = tf(
        "Uploads {0} to your AnyAudio account and copies its link. Only upload songs you have the right to share, and tick every tag that fits: AnyAudio's terms ask for honest tags. The description can use basic Markdown.",
        &[&clip.display_title()],
    );
    json!({ "event": "form", "title": t("Upload to AnyAudio"), "intro": intro, "fields": fields })
}

fn tag_box(id: i64) -> String {
    format!("tag_{id}")
}

/// The form came back: sent once nothing is missing.
pub fn upload(request: &Value, clip: SunoClip, state: &mut State) -> Result<Value, Error> {
    let sent = Sent { request, values: &request["values"] };
    let details = NewClip {
        title: sent.text("title"),
        description: sent.text("description"),
        tags: request["tags"].as_array().into_iter().flatten().filter_map(Value::as_i64).filter(|id| sent.ticked(&tag_box(*id))).collect(),
        privacy: Privacy::ALL.get(sent.chosen("who")).copied().unwrap_or(Privacy::Unlisted),
        comments: sent.ticked("comments"),
        likes: sent.ticked("likes"),
        show_views: sent.ticked("show_views"),
        show_downloads: sent.ticked("show_downloads"),
        identifiers: sent.text("codes"),
        publish_at: parse_publish_date(&sent.text("publish")).map_err(Error::api)?,
        premium: sent.ticked("premium"),
        promoted: request["promoted"].as_i64().filter(|_| sent.ticked("promote")),
    };
    if let Some(missing) = details.whats_missing() {
        return Err(Error::api(missing));
    }
    let key = state.any_audio.key.clone().ok_or_else(no_key)?;
    let file = file_to_send(&sent.text("file"), &clip, state)?;
    if let Some(before) = state.any_audio.unsent.remove(&clip.id).filter(|before| before.file != file) {
        let_go(&before);
    }
    let said = tf("Uploading {0} to AnyAudio.", &[&details.title]);
    state.then.push(Command::UploadToAnyAudio { upload: Box::new(AnyAudioUpload { clip, file, details }), key });
    Ok(say(said))
}

/// The file the form names, None for the song itself: the one just chosen, moved out of the next form's way, or the one
/// this song's last try kept.
fn file_to_send(named: &str, clip: &SunoClip, state: &State) -> Result<Option<PathBuf>, Error> {
    let Some(name) = Path::new(named).file_name() else { return Ok(None) };
    let chosen = state.files_dir.join(FOLDER).join(name);
    let kept = state.any_audio.unsent.get(&clip.id).and_then(|before| before.file.clone()).filter(|file| file.file_name() == Some(name));
    if anyaudio::takes(&chosen) {
        return crate::saving::take_in(&json!({}), &chosen, FOLDER, state).map(|(file, _)| Some(file));
    }
    match kept {
        Some(file) if !chosen.is_file() && anyaudio::takes(&file) => Ok(Some(file)),
        _ => Err(Error::api(t("AnyAudio only takes MP3 and FLAC files. Choose one of those, or send the song itself."))),
    }
}

/// The file chosen for an upload, in a folder of its own (`take_in`), isn't needed any more.
fn let_go(upload: &AnyAudioUpload) {
    if let Some(folder) = upload.file.as_deref().and_then(Path::parent) {
        let _ = std::fs::remove_dir_all(folder);
    }
}

/// The upload is over: its link is copied, or it's said why it didn't work and the form is kept for another try, except
/// what costs credits: that's asked about again.
pub fn uploaded(upload: AnyAudioUpload, link: Result<String, Error>, state: &mut State) -> Value {
    match link {
        Ok(link) => {
            let_go(&upload);
            json!({ "event": "copy", "text": link, "said": tf("Uploaded {0} to AnyAudio. Link copied.", &[&upload.details.title]) })
        }
        Err(error) => {
            let upload = AnyAudioUpload { details: upload.details.without_credits(), ..upload };
            // Two tries at one song can be on their way together: the last to fail is the one kept.
            if let Some(before) = state.any_audio.unsent.insert(upload.clip.id.clone(), upload) {
                let_go(&before);
            }
            failure("failed", &error, json!({}))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags() -> Tags {
        Tags::read(
            r#"{"tags":[
            {"description":"Content generated using AI tools","id":12,"name":"AI generated","system_only":false},
            {"description":"","id":7,"name":"R & B_music","system_only":false},
            {"description":"Promoted or marketed content","id":14,"name":"promoted","system_only":true}]}"#,
        )
        .unwrap()
    }

    fn rain() -> SunoClip {
        SunoClip::from_value(&json!({ "id": "abc", "title": "Rain", "status": "complete" })).unwrap()
    }

    /// A state with a key, and folders of its own.
    fn state(test: &str) -> State {
        let dir = std::env::temp_dir().join(format!("tinpan-mobile-anyaudio-{test}-{}", std::process::id()));
        let mut state = State::new(dir.join("songs"), dir.join("downloads"));
        state.files_dir = dir.join("files");
        start("a-key", &mut state);
        state
    }

    /// Opens the song's form as the app would.
    fn opened(state: &mut State) -> Value {
        assert_eq!(wanted(rain(), state).unwrap(), json!({}));
        assert!(matches!(state.then.pop(), Some(Command::AnyAudioTags { .. })));
        tags_read(&rain(), Ok(tags()), state).unwrap()
    }

    fn field<'a>(form: &'a Value, id: &str) -> &'a Value {
        form["fields"].as_array().unwrap().iter().find(|field| field["id"] == id).unwrap()
    }

    /// The form's request with every field's value, some of them changed: what the app sends.
    fn filled(form: &Value, changed: Value) -> Value {
        let fields = form["fields"].as_array().unwrap();
        let mut request = fields.last().unwrap()["request"].clone();
        let mut values = json!({ "description": "Made with Suno" });
        for field in fields.iter().filter(|field| field["id"].is_string() && field["value"] != "") {
            values[field["id"].as_str().unwrap()] = field["value"].clone();
        }
        values.as_object_mut().unwrap().extend(changed.as_object().unwrap().clone());
        request["values"] = values;
        request
    }

    fn sent(state: &mut State) -> (AnyAudioUpload, ApiKey) {
        match state.then.pop() {
            Some(Command::UploadToAnyAudio { upload, key }) => (*upload, key),
            _ => panic!("nothing was sent"),
        }
    }

    /// A file chosen in the form, as the app leaves it.
    fn choose(state: &State, name: &str, holding: &str) {
        let folder = state.files_dir.join(FOLDER);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(name), holding).unwrap();
    }

    #[test]
    fn the_first_upload_asks_for_a_key_the_app_then_keeps() {
        let mut state = state("key");
        start("", &mut state);
        let form = wanted(rain(), &mut state).unwrap();
        assert_eq!((&form["fields"][0]["kind"], state.then.len()), (&json!("key"), 0));
        let mut request = form["fields"][1]["request"].clone();
        request["values"] = json!({ "key": "two words" });
        assert!(asked("any_audio_key", &request, &mut state).is_err() && state.then.is_empty());
        request["values"] = json!({ "key": " k-1\n" });
        let kept = asked("any_audio_key", &request, &mut state).unwrap();
        assert_eq!((&kept["any_audio_key"], &kept["said"]), (&json!("k-1"), &Value::Null));
        assert!(matches!(state.then.pop(), Some(Command::AnyAudioTags { clip }) if clip.id == "abc"), "the song it was asked for goes on");
        assert!(tags_read(&rain(), Ok(tags()), &mut state).is_some());
    }

    #[test]
    fn settings_sets_the_key_and_removes_it() {
        let mut state = state("settings");
        let fields = settings_fields();
        let mut request = fields[2]["request"].clone();
        request[fields[2]["ask"]["field"].as_str().unwrap()] = json!("k-2");
        request["values"] = json!({ "language": 0 });
        let kept = asked("any_audio_key", &request, &mut state).unwrap();
        assert_eq!((&kept["any_audio_key"], &kept["said"]), (&json!("k-2"), &json!("AnyAudio API key saved.")));
        assert!(state.then.is_empty());
        let forgotten = asked("any_audio_forget", &fields[3]["request"], &mut state).unwrap();
        assert_eq!(forgotten["any_audio_key"], "");
        assert!(asked("any_audio_forget", &fields[3]["request"], &mut state).is_err(), "there's none left");
        assert_eq!(wanted(rain(), &mut state).unwrap()["fields"][0]["kind"], "key");
    }

    /// Only the last song asked for gets its form, once.
    #[test]
    fn a_form_opens_once_and_only_for_the_song_still_wanted() {
        let mut state = state("once");
        let snow = SunoClip { id: "def".into(), ..rain() };
        wanted(snow.clone(), &mut state).unwrap();
        wanted(rain(), &mut state).unwrap();
        assert!(tags_read(&snow, Ok(tags()), &mut state).is_none());
        assert!(tags_read(&rain(), Ok(tags()), &mut state).is_some());
        assert!(tags_read(&rain(), Ok(tags()), &mut state).is_none());
        wanted(rain(), &mut state).unwrap();
        assert_eq!(tags_read(&rain(), Err(Error::api("No.")), &mut state).unwrap()["error"], "No.");
        let unfinished = SunoClip { status: Some("streaming".into()), ..rain() };
        assert!(wanted(unfinished, &mut state).is_err());
    }

    /// Taking the AI generated tag off warns; no other tag does. What costs credits asks when it's ticked.
    #[test]
    fn the_boxes_that_matter_ask_first() {
        let mut state = state("asks");
        let form = opened(&mut state);
        let (ai, other) = (field(&form, "tag_12"), field(&form, "tag_7"));
        assert_eq!((&ai["value"], &ai["ask"]["to"]), (&json!(true), &json!(false)));
        assert!(ai["ask"]["text"].as_str().unwrap().contains("breaking those terms"));
        assert_eq!((&other["value"], &other["ask"], &other["label"]), (&json!(false), &Value::Null, &json!("R & B_music")));
        for id in ["premium", "promote"] {
            assert_eq!((&field(&form, id)["value"], &field(&form, id)["ask"]["to"]), (&json!(false), &json!(true)), "{id}");
        }
        for id in ["comments", "likes", "show_views", "show_downloads"] {
            assert_eq!(field(&form, id)["ask"], Value::Null, "{id}");
        }
    }

    #[test]
    fn everything_the_form_says_is_sent() {
        let mut state = state("all");
        let form = opened(&mut state);
        let changed = json!({
            "title": " Rain again ", "tag_12": false, "tag_7": true, "who": 2, "comments": true, "likes": false, "show_views": false,
            "codes": "a-1, b-2", "publish": "2020-01-02 03:04", "premium": true, "promote": true,
        });
        let said = upload(&filled(&form, changed), rain(), &mut state).unwrap();
        assert_eq!(said["said"], "Uploading Rain again to AnyAudio.");
        let (upload, key) = sent(&mut state);
        assert_eq!((key.as_str(), upload.clip.id.as_str(), &upload.file), ("a-key", "abc", &None));
        assert_eq!(
            upload.details,
            NewClip {
                title: "Rain again".into(),
                description: "Made with Suno".into(),
                tags: vec![7],
                privacy: Privacy::SignedIn,
                comments: true,
                likes: false,
                show_views: false,
                show_downloads: true,
                identifiers: "a-1, b-2".into(),
                publish_at: parse_publish_date("2020-01-02 03:04").unwrap(),
                premium: true,
                promoted: Some(14),
            }
        );
    }

    #[test]
    fn whats_missing_or_wrong_is_said_and_nothing_is_sent() {
        let mut state = state("missing");
        let form = opened(&mut state);
        choose(&state, "notes.txt", "words");
        for (changed, problem) in [
            (json!({ "title": " " }), "AnyAudio needs a title."),
            (json!({ "description": "" }), "AnyAudio needs a description. A few words are enough."),
            (json!({ "tag_12": false }), "AnyAudio needs at least one tag."),
            (json!({ "publish": "tomorrow" }), "Write the publish date like 2026-12-31 18:00, or leave it empty."),
            (json!({ "file": "notes.txt" }), "AnyAudio only takes MP3 and FLAC files. Choose one of those, or send the song itself."),
            (json!({ "file": "../gone.mp3" }), "AnyAudio only takes MP3 and FLAC files. Choose one of those, or send the song itself."),
        ] {
            assert_eq!(upload(&filled(&form, changed), rain(), &mut state).unwrap_err().to_string(), problem);
        }
        state.any_audio.key = None;
        assert!(upload(&filled(&form, json!({})), rain(), &mut state).is_err(), "no key");
        assert!(state.then.is_empty());
        let _ = std::fs::remove_dir_all(state.files_dir.parent().unwrap());
    }

    /// One that didn't work comes back in the form with its file, but not with what costs credits.
    #[test]
    fn an_upload_that_failed_can_be_tried_again() {
        let mut state = state("again");
        let form = opened(&mut state);
        choose(&state, "Mine.FLAC", "one");
        upload(&filled(&form, json!({ "title": "Mine", "file": "Mine.FLAC", "premium": true })), rain(), &mut state).unwrap();
        let (first, _) = sent(&mut state);
        let file = first.file.clone().unwrap();
        assert!(!state.files_dir.join(FOLDER).join("Mine.FLAC").exists(), "out of the next form's way");
        assert_eq!(uploaded(first, Err(Error::api("Busy.")), &mut state)["event"], "failed");

        let form = opened(&mut state);
        assert_eq!((&field(&form, "title")["value"], &field(&form, "file")["value"], &field(&form, "premium")["value"]), (&json!("Mine"), &json!("Mine.FLAC"), &json!(false)));
        upload(&filled(&form, json!({})), rain(), &mut state).unwrap();
        let (second, _) = sent(&mut state);
        assert_eq!(second.file.as_ref(), Some(&file), "the file it kept");
        assert!(file.exists());
        let second_file = file;
        uploaded(second, Err(Error::api("Busy.")), &mut state);

        // Another one of the same name, chosen since, is the one that's sent.
        let form = opened(&mut state);
        choose(&state, "Mine.FLAC", "two");
        upload(&filled(&form, json!({})), rain(), &mut state).unwrap();
        let (third, _) = sent(&mut state);
        let file = third.file.clone().unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "two");
        assert!(!second_file.exists(), "nothing needs the one it replaced");
        let done = uploaded(third, Ok("https://anyaud.io/listen?audio=a1".into()), &mut state);
        assert_eq!((&done["event"], &done["text"], &done["said"]), (&json!("copy"), &json!("https://anyaud.io/listen?audio=a1"), &json!("Uploaded Mine to AnyAudio. Link copied.")));
        assert!(!file.exists(), "sent, so it goes");
        assert_eq!(field(&opened(&mut state), "title")["value"], "Rain", "a new form starts over");
        let _ = std::fs::remove_dir_all(state.files_dir.parent().unwrap());
    }
}
