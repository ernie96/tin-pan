//! The Any Audio Network (anyaud.io), a site for sharing audio: its tags, and sending a song there with your own API
//! key. The API is described at anyaud.io/help/api (version 1.0, read in December 2026).

use std::fmt;
use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use reqwest::blocking::{Client, RequestBuilder, multipart};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::{Error, Result};
use crate::i18n::{t, tf};

const SITE: &str = "https://anyaud.io";

/// The files AnyAudio takes, by how their names end; it goes by the name.
pub const EXTENSIONS: [&str; 2] = ["mp3", "flac"];

/// For the short requests. An upload gets `UPLOAD_LIMIT`: a premium clip can be 750 MB, and AnyAudio answers only once
/// it has made its MP3 of a FLAC.
const REQUEST_LIMIT: Duration = Duration::from_secs(30);
const UPLOAD_LIMIT: Duration = Duration::from_secs(2 * 60 * 60);

/// The longest message from AnyAudio that's read out.
const MAX_MESSAGE: usize = 300;

/// Your API key. It isn't shown when printed, so it can't end up in the log.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    /// The key as pasted, without the spaces around it; None for something that can't be one.
    pub fn parse(text: &str) -> Option<Self> {
        let key = text.trim();
        (!key.is_empty() && key.bytes().all(|b| b.is_ascii_graphic())).then(|| Self(key.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(hidden)")
    }
}

/// One of AnyAudio's tags, in its own words.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Tag {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Set by the site itself ("lossless audio", say), so not one to choose.
    #[serde(default)]
    system_only: bool,
}

impl Tag {
    fn is_called(&self, name: &str) -> bool {
        self.name.trim().replace('-', " ").eq_ignore_ascii_case(name)
    }

    /// The tag for "Content generated using AI tools", which every song made with Suno is.
    pub fn is_ai_generated(&self) -> bool {
        self.is_called("AI generated")
    }

    /// The tag's name, and what it's for.
    pub fn label(&self) -> String {
        if self.description.is_empty() { self.name.clone() } else { format!("{} ({})", self.name, self.description) }
    }
}

/// The tags you can choose, and the id of the paid "promoted" tag, which is asked about on its own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tags {
    pub choices: Vec<Tag>,
    pub promoted: Option<i64>,
}

impl Tags {
    /// The tags in AnyAudio's answer; None when there are none to choose.
    pub fn read(body: &str) -> Option<Self> {
        #[derive(Deserialize)]
        struct Reply {
            tags: Vec<Tag>,
        }
        let all = serde_json::from_str::<Reply>(body).ok()?.tags;
        let promoted = all.iter().find(|tag| tag.is_called("promoted")).map(|tag| tag.id);
        let choices: Vec<Tag> = all.into_iter().filter(|tag| !tag.system_only && Some(tag.id) != promoted).collect();
        (!choices.is_empty()).then_some(Self { choices, promoted })
    }
}

/// Who can open a clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Privacy {
    /// Not listed anywhere; anyone with its link can play it.
    Unlisted,
    Public,
    /// People signed in to AnyAudio.
    SignedIn,
}

impl Privacy {
    /// In the order a form offers them.
    pub const ALL: [Privacy; 3] = [Privacy::Unlisted, Privacy::Public, Privacy::SignedIn];

    pub fn label(self) -> String {
        match self {
            Privacy::Unlisted => t("Anyone with the link; it isn't listed"),
            Privacy::Public => t("Everyone; it's listed on AnyAudio"),
            Privacy::SignedIn => t("Only people signed in to AnyAudio"),
        }
    }

    fn as_sent(self) -> &'static str {
        match self {
            Privacy::Unlisted => "private",
            Privacy::Public => "public",
            Privacy::SignedIn => "authenticated",
        }
    }
}

/// Everything an upload says about its clip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewClip {
    pub title: String,
    /// In basic Markdown.
    pub description: String,
    /// At least one.
    pub tags: Vec<i64>,
    pub privacy: Privacy,
    pub comments: bool,
    pub likes: bool,
    pub show_views: bool,
    pub show_downloads: bool,
    /// Your own codes for it, separated by commas.
    pub identifiers: String,
    /// When it says it was published; None is now.
    pub publish_at: Option<i64>,
    /// Spends a premium clip credit, for a bigger file.
    pub premium: bool,
    /// The promoted tag's id, to spend a promotion credit now and one more each day.
    pub promoted: Option<i64>,
}

impl NewClip {
    /// What a song's upload starts from: the AI generated tag, and only for people who have the link.
    pub fn for_song(title: &str, tags: &Tags) -> Self {
        Self {
            title: title.to_string(),
            description: String::new(),
            tags: tags.choices.iter().filter(|tag| tag.is_ai_generated()).map(|tag| tag.id).collect(),
            privacy: Privacy::Unlisted,
            comments: false,
            likes: true,
            show_views: true,
            show_downloads: true,
            identifiers: String::new(),
            publish_at: None,
            premium: false,
            promoted: None,
        }
    }

    /// The same clip with nothing that costs a credit, for trying again: an upload that failed may have spent one.
    pub fn without_credits(self) -> Self {
        Self { premium: false, promoted: None, ..self }
    }

    /// What AnyAudio needs and isn't here yet, as a sentence to show.
    pub fn whats_missing(&self) -> Option<String> {
        if self.title.is_empty() {
            return Some(t("AnyAudio needs a title."));
        }
        if self.description.is_empty() {
            return Some(t("AnyAudio needs a description. A few words are enough."));
        }
        self.tags.is_empty().then(|| t("AnyAudio needs at least one tag."))
    }

    /// The form's fields besides the file, as AnyAudio names them. `tags` comes once for each tag, as its own page's
    /// tick boxes send it. What costs a credit is only named when it was asked for.
    fn fields(&self) -> Vec<(&'static str, String)> {
        let features = json!({ "views": self.show_views, "downloads": self.show_downloads, "likes": self.likes });
        let mut fields = vec![
            ("title", self.title.clone()),
            ("description", self.description.clone()),
            ("privacy", self.privacy.as_sent().to_string()),
            ("comments", self.comments.to_string()),
            ("features", features.to_string()),
        ];
        fields.extend(self.tags.iter().chain(&self.promoted).map(|id| ("tags", id.to_string())));
        if self.promoted.is_some() {
            fields.push(("confirm_promotion", true.to_string()));
        }
        if self.premium {
            fields.push(("use_premium_clip", true.to_string()));
        }
        if !self.identifiers.is_empty() {
            fields.push(("identifiers", self.identifiers.clone()));
        }
        fields.extend(self.publish_at.map(|at| ("publish_date", at.to_string())));
        fields
    }
}

/// Whether it's a file AnyAudio takes, by its name's ending.
pub fn takes(file: &Path) -> bool {
    file.is_file() && file.extension().is_some_and(|ending| EXTENSIONS.iter().any(|taken| ending.eq_ignore_ascii_case(taken)))
}

/// What a form asks before a box changes: its title, and the question.
pub type Question = (String, String);

/// Before the AI generated tag comes off.
pub fn ai_tag_warning() -> Question {
    (
        t("Warning: this may break AnyAudio's terms"),
        t("Songs made with Suno are AI generated. AnyAudio's terms make you responsible for tagging your clips honestly: where a tag describes your clip, you have to use it. If you upload an AI generated song without the AI generated tag, you may be breaking those terms. AnyAudio can change or delete the clip, and can suspend or ban your account.\n\nTake the AI generated tag off anyway?"),
    )
}

/// Before `NewClip::premium` is chosen.
pub fn premium_warning() -> Question {
    (t("This uses a credit"), t("This spends one of your premium clip credits on AnyAudio, for a file bigger than your account can usually send. Use one for this song?"))
}

/// Before `NewClip::promoted` is chosen.
pub fn promotion_warning() -> Question {
    (
        t("This uses credits every day"),
        t("Promoting spends one of your promotion credits on AnyAudio as soon as the song is up, and one more every day until you stop it on their site or run out. Promote this song?"),
    )
}

const PUBLISH_FORMAT: &str = "%Y-%m-%d %H:%M";

/// A typed publish date, "2026-12-31 18:00" or "2026-12-31", in this computer's time zone; empty is None. The error is a
/// sentence to show.
pub fn parse_publish_date(text: &str) -> std::result::Result<Option<i64>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let typed = NaiveDateTime::parse_from_str(text, PUBLISH_FORMAT).ok().or_else(|| NaiveDate::parse_from_str(text, "%Y-%m-%d").ok().map(|day| day.and_time(NaiveTime::MIN)));
    // An hour the clocks skip in spring isn't a time at all.
    typed
        .and_then(|at| Local.from_local_datetime(&at).earliest())
        .map(|at| Some(at.timestamp()))
        .ok_or_else(|| t("Write the publish date like 2026-12-31 18:00, or leave it empty."))
}

/// A publish date as `parse_publish_date` reads it.
pub fn publish_date_text(at: Option<i64>) -> String {
    at.and_then(|at| DateTime::from_timestamp(at, 0)).map(|at| at.with_timezone(&Local).format(PUBLISH_FORMAT).to_string()).unwrap_or_default()
}

/// AnyAudio's tags. They're public, so this needs no key.
pub fn tags() -> Result<Tags> {
    tags_from(SITE)
}

fn tags_from(site: &str) -> Result<Tags> {
    let (status, body) = answer(client().get(format!("{site}/api/tags"))).map_err(|_| cant_reach())?;
    match Tags::read(&body) {
        Some(tags) if status == 200 => Ok(tags),
        _ => Err(Error::api_status(t("AnyAudio's tags didn't load. Try again later."), status)),
    }
}

/// Sends the file and returns the new clip's link. AnyAudio is asked first whether it takes a file of this size from you
/// now, so one it won't take isn't sent.
pub fn upload(key: &ApiKey, file: &Path, clip: &NewClip) -> Result<String> {
    upload_to(SITE, key, file, clip)
}

fn upload_to(site: &str, key: &ApiKey, file: &Path, clip: &NewClip) -> Result<String> {
    let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let cant_read = |e: std::io::Error| Error::Io(tf("Tin Pan couldn't read {0}: {1}", &[&name, &e]));
    let size = std::fs::metadata(file).map_err(cant_read)?.len();
    let client = client();

    let question = json!({ "file_name": name, "file_size": size, "use_premium_clip": clip.premium });
    let (status, body) = answer(client.post(format!("{site}/api/upload/preflight")).bearer_auth(key.as_str()).json(&question)).map_err(|_| cant_reach())?;
    // The wrong kind of file, a key it doesn't know, a file too big, or too many uploads lately. A key that may only
    // upload isn't promised this question, so any other answer is left to the upload itself.
    if matches!(status, 400 | 401 | 413 | 429) {
        return Err(refused(status, &body));
    }

    let mime = if name.to_lowercase().ends_with(".flac") { "audio/flac" } else { "audio/mpeg" };
    let part = multipart::Part::file(file).map_err(cant_read)?.file_name(name.clone()).mime_str(mime).map_err(|e| Error::api(e.to_string()))?;
    let form = clip.fields().into_iter().fold(multipart::Form::new(), |form, (field, value)| form.text(field, value)).part("audiofile", part);
    let request = client.post(format!("{site}/api/upload?progress=0")).bearer_auth(key.as_str()).timeout(UPLOAD_LIMIT).multipart(form);
    let (status, body) = answer(request).map_err(|e| {
        log::warn!("AnyAudio upload broke off: {e}");
        if e.is_connect() { cant_reach() } else { Error::api(t("The connection to AnyAudio broke off during the upload. Look at your clips on anyaud.io before you try again: the song may be there already.")) }
    })?;
    let reply: Value = serde_json::from_str(&body).unwrap_or_default();
    if status != 200 || reply["success"] != true {
        return Err(refused(status, &body));
    }
    match reply["audio_id"].as_str().map(str::trim).filter(|id| !id.is_empty()) {
        Some(id) => Ok(format!("{SITE}/listen?audio={}", crate::api::escape(id))),
        None => Err(Error::api(t("AnyAudio took the song but didn't give its link. It's with your clips on anyaud.io."))),
    }
}

/// A client of its own that doesn't follow redirects: AnyAudio sends its sign-in page that way, which isn't an answer.
fn client() -> Client {
    crate::clerk::use_ring();
    Client::builder()
        .user_agent(format!("TinPan/{}", crate::version()))
        .timeout(REQUEST_LIMIT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("the HTTP client builds")
}

fn answer(request: RequestBuilder) -> reqwest::Result<(u16, String)> {
    let response = request.send()?;
    let status = response.status().as_u16();
    Ok((status, response.text()?))
}

fn cant_reach() -> Error {
    Error::api(t("Couldn't reach AnyAudio. Check your internet connection and try again."))
}

/// Why AnyAudio didn't take it, in its own words where it gives any.
fn refused(status: u16, body: &str) -> Error {
    let said = said(body);
    log::warn!("AnyAudio answered {status}: {said}");
    let quoted = || tf("AnyAudio says: {0}", &[&said]);
    let why = match (status, said.is_empty()) {
        (401, true) => t("AnyAudio didn't accept your API key. Set a new one in Settings, under AnyAudio."),
        (401, false) => format!("{} {}", t("AnyAudio didn't accept your API key. Set a new one in Settings, under AnyAudio."), quoted()),
        (403, true) => t("AnyAudio didn't allow the upload. The API key needs the audio.upload scope."),
        (429, true) => t("AnyAudio takes no more uploads from you for now. Try again later."),
        (_, true) => tf("AnyAudio didn't take the song (error {0}). Try again later.", &[&status]),
        (_, false) => quoted(),
    };
    Error::api_status(why, status)
}

/// The message in an answer, `error` or `errors`, on one line. Empty when there is none.
fn said(body: &str) -> String {
    let reply: Value = serde_json::from_str(body).unwrap_or_default();
    let messages: Vec<&str> = match &reply["errors"] {
        Value::Array(list) => list.iter().filter_map(Value::as_str).collect(),
        _ => reply["error"].as_str().into_iter().collect(),
    };
    let line = messages.join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(MAX_MESSAGE).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::path::PathBuf;
    use std::sync::mpsc::{Receiver, channel};

    /// What anyaud.io/api/tags gave in December 2026, cut down.
    const TAGS: &str = r#"{"tags":[
        {"autoselect":false,"description":"Content generated using AI tools","id":12,"name":"AI generated","system_only":false},
        {"autoselect":false,"description":"High-quality lossless audio format (FLAC)","id":8,"name":"lossless audio","system_only":true},
        {"autoselect":false,"description":"Contains explicit language or mature themes","id":9,"name":"mature language","system_only":false},
        {"autoselect":true,"description":"Music performances or compositions","id":7,"name":"musical performance","system_only":false},
        {"autoselect":true,"description":"Promoted or marketed content","id":14,"name":"promoted","system_only":true}]}"#;

    /// A site on this computer that gives these answers in turn; each request it gets comes out of the channel.
    fn site(answers: Vec<(u16, &'static str)>) -> (String, Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let (requests, received) = channel();
        std::thread::spawn(move || {
            for (status, body) in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let _ = requests.send(read_request(&mut stream));
                let _ = write!(stream, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        (address, received)
    }

    fn read_request(stream: &mut TcpStream) -> String {
        let (mut data, mut buffer) = (Vec::new(), [0; 4096]);
        loop {
            let text = String::from_utf8_lossy(&data).to_string();
            if let Some((head, body)) = text.split_once("\r\n\r\n") {
                let length = head.lines().find_map(|line| line.to_lowercase().strip_prefix("content-length: ").and_then(|n| n.parse().ok())).unwrap_or(0);
                if body.len() >= length {
                    return text;
                }
            }
            match stream.read(&mut buffer).unwrap() {
                0 => return text,
                n => data.extend_from_slice(&buffer[..n]),
            }
        }
    }

    fn key() -> ApiKey {
        ApiKey::parse("test-key").unwrap()
    }

    /// A song's file, in a folder of its own that goes with it.
    struct SongFile(PathBuf);

    impl std::ops::Deref for SongFile {
        type Target = Path;

        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for SongFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
        }
    }

    fn song_file(name: &str) -> SongFile {
        let folder = std::env::temp_dir().join(format!("tinpan-anyaudio-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("My song.mp3");
        std::fs::write(&file, "ID3 the song").unwrap();
        SongFile(file)
    }

    fn rain() -> NewClip {
        NewClip { description: "Made with Suno".into(), ..NewClip::for_song("Rain", &Tags::read(TAGS).unwrap()) }
    }

    /// The value of each part of a multipart request with this name.
    fn parts(request: &str, name: &str) -> Vec<String> {
        let start = format!("name=\"{name}\"");
        request.split("\r\n--").filter(|part| part.contains(&start)).filter_map(|part| part.split_once("\r\n\r\n").map(|(_, value)| value.to_string())).collect()
    }

    #[test]
    fn the_sites_own_tags_arent_offered_and_only_ai_generated_starts_chosen() {
        let tags = Tags::read(TAGS).unwrap();
        assert_eq!(tags.choices.iter().map(|tag| tag.id).collect::<Vec<_>>(), [12, 9, 7]);
        assert_eq!(tags.promoted, Some(14));
        assert_eq!(NewClip::for_song("Rain", &tags).tags, [12]);
        assert!(Tags::read(r#"{"tags":[]}"#).is_none() && Tags::read("<html>").is_none());
    }

    #[test]
    fn the_warnings_say_what_can_happen() {
        let (title, question) = ai_tag_warning();
        assert!(title.starts_with("Warning") && question.contains("breaking those terms") && question.contains("ban your account"));
        assert!(premium_warning().1.contains("credit") && promotion_warning().1.contains("every day"));
    }

    #[test]
    fn whats_missing_is_named() {
        assert_eq!(rain().whats_missing(), None);
        for (clip, problem) in [
            (NewClip { title: String::new(), ..rain() }, "AnyAudio needs a title."),
            (NewClip { description: String::new(), ..rain() }, "AnyAudio needs a description. A few words are enough."),
            (NewClip { tags: Vec::new(), ..rain() }, "AnyAudio needs at least one tag."),
        ] {
            assert_eq!(clip.whats_missing().unwrap(), problem);
        }
    }

    #[test]
    fn only_mp3_and_flac_files_are_taken() {
        let song = song_file("kinds");
        let folder = song.parent().unwrap();
        for (name, taken) in [("a.FLAC", true), ("a.m4a", false), ("mp3", false)] {
            std::fs::write(folder.join(name), "song").unwrap();
            assert_eq!(takes(&folder.join(name)), taken, "{name}");
        }
        assert!(takes(&song) && !takes(&folder.join("gone.mp3")) && !takes(folder));
    }

    #[test]
    fn tags_are_read_without_a_key() {
        let (address, requests) = site(vec![(200, TAGS)]);
        assert_eq!(tags_from(&address).unwrap().choices.len(), 3);
        let request = requests.recv().unwrap();
        assert!(request.starts_with("GET /api/tags ") && !request.to_lowercase().contains("authorization"), "{request}");
        let (address, _requests) = site(vec![(500, "{}")]);
        assert_eq!(tags_from(&address).unwrap_err().status(), Some(500));
    }

    #[test]
    fn a_song_goes_up_with_everything_the_form_says() {
        let (address, requests) = site(vec![(200, r#"{"message":"ok","success":true}"#), (200, r#"{"audio_id":"a b1","message":"ok","success":true}"#)]);
        let clip = NewClip { tags: vec![12, 7], comments: true, likes: false, identifiers: "s-1,s-2".into(), publish_at: Some(1_700_000_000), ..rain() };
        assert_eq!(upload_to(&address, &key(), &song_file("up"), &clip).unwrap(), "https://anyaud.io/listen?audio=a%20b1");

        let question = requests.recv().unwrap();
        assert!(question.starts_with("POST /api/upload/preflight ") && question.contains(r#""file_size":12"#) && question.contains(r#""use_premium_clip":false"#), "{question}");
        let sent = requests.recv().unwrap();
        assert!(sent.starts_with("POST /api/upload?progress=0 ") && sent.to_lowercase().contains("authorization: bearer test-key"), "{sent}");
        assert!(sent.contains(r#"name="audiofile"; filename="My song.mp3""#), "{sent}");
        for (name, values) in [
            ("title", vec!["Rain"]),
            ("description", vec!["Made with Suno"]),
            ("tags", vec!["12", "7"]),
            ("privacy", vec!["private"]),
            ("comments", vec!["true"]),
            ("features", vec![r#"{"downloads":true,"likes":false,"views":true}"#]),
            ("identifiers", vec!["s-1,s-2"]),
            ("publish_date", vec!["1700000000"]),
            ("audiofile", vec!["ID3 the song"]),
            // Neither costs a credit unless it was asked for.
            ("use_premium_clip", vec![]),
            ("confirm_promotion", vec![]),
        ] {
            assert_eq!(parts(&sent, name), values, "{name}");
        }
    }

    #[test]
    fn credits_are_only_spent_when_asked() {
        let paid = NewClip { premium: true, promoted: Some(14), ..rain() }.fields();
        for field in [("use_premium_clip", "true"), ("confirm_promotion", "true"), ("tags", "12"), ("tags", "14")] {
            assert!(paid.iter().any(|(name, value)| (*name, value.as_str()) == field), "{field:?}");
        }
        assert!(!rain().fields().iter().any(|(name, value)| ["use_premium_clip", "confirm_promotion"].contains(name) || value == "14"));
        assert_eq!(NewClip { premium: true, promoted: Some(14), ..rain() }.without_credits(), rain());
    }

    #[test]
    fn a_file_anyaudio_wont_take_isnt_sent() {
        for (status, body) in [
            (429, r#"{"error":"Upload limit reached. You can only upload 3 clips every 12 hours.","success":false}"#),
            (413, r#"{"error":"File is too large. Maximum size is 80 MB.","success":false}"#),
        ] {
            let (address, requests) = site(vec![(status, body)]);
            let error = upload_to(&address, &key(), &song_file("refused"), &rain()).unwrap_err();
            assert_eq!(error.status(), Some(status));
            assert!(error.to_string().starts_with("AnyAudio says: ") && !error.to_string().contains('{'), "{error}");
            assert_eq!(requests.iter().count(), 1, "only the question");
        }
        let (address, requests) = site(vec![(401, "{}")]);
        assert_eq!(upload_to(&address, &key(), &song_file("refused"), &rain()).unwrap_err().status(), Some(401));
        assert_eq!(requests.iter().count(), 1, "only the question");
    }

    /// A key that may only upload can be turned away from the question before it.
    #[test]
    fn a_key_kept_from_the_question_still_uploads() {
        let (address, _requests) = site(vec![(403, r#"{"error":"Insufficient permissions"}"#), (200, r#"{"audio_id":"a1","success":true}"#)]);
        assert_eq!(upload_to(&address, &key(), &song_file("scoped"), &rain()).unwrap(), "https://anyaud.io/listen?audio=a1");
    }

    #[test]
    fn what_anyaudio_refuses_is_said_and_never_asks_for_suno_again() {
        for (answer, expected) in [
            ((401, "{}"), "AnyAudio didn't accept your API key. Set a new one in Settings, under AnyAudio."),
            ((400, r#"{"errors":["Title is required.","Pick\n a tag."],"success":false}"#), "AnyAudio says: Title is required. Pick a tag."),
            // A refusal can come with status 200.
            ((200, r#"{"errors":["Bad file."],"success":false}"#), "AnyAudio says: Bad file."),
            ((302, "<html>"), "AnyAudio didn't take the song (error 302). Try again later."),
            ((200, r#"{"success":true}"#), "AnyAudio took the song but didn't give its link. It's with your clips on anyaud.io."),
        ] {
            let (address, _requests) = site(vec![(200, r#"{"success":true}"#), answer]);
            let error = upload_to(&address, &key(), &song_file("said"), &rain()).unwrap_err();
            assert_eq!(error.to_string(), expected);
            assert!(!matches!(error, Error::SignInRequired(_)));
        }
    }

    #[test]
    fn a_key_is_cleaned_checked_and_never_printed() {
        let key = ApiKey::parse("  secret-1\r\n").unwrap();
        assert_eq!(key.as_str(), "secret-1");
        assert!(!format!("{key:?}").contains("secret"));
        assert!([" ", "two words", "clé"].iter().all(|bad| ApiKey::parse(bad).is_none()));
    }

    #[test]
    fn a_publish_date_reads_back_as_it_was_typed() {
        assert_eq!(parse_publish_date("  "), Ok(None));
        for (typed, shown) in [("2026-12-31 18:05", "2026-12-31 18:05"), ("2020-01-02", "2020-01-02 00:00")] {
            assert_eq!(publish_date_text(parse_publish_date(typed).unwrap()), shown);
        }
        assert!(parse_publish_date("tomorrow").is_err() && parse_publish_date("2026-13-01").is_err());
        assert_eq!(publish_date_text(None), "");
    }
}
