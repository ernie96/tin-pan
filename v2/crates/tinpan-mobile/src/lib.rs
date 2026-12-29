//! What Tin Pan's phone apps call. The work is done by the same network thread as the desktop app
//! (tinpan-net): the app sends a request as JSON, `{"op": "...", ...}`, which comes back at once, and
//! reads what happened later from `events`, each `{"event": "...", ...}` with a sentence to say where there
//! is one.
//!
//! The app shows what this crate describes and knows nothing about Suno: a list is rows of text, a song
//! row carries the song itself (`clip`, handed back with a request about it) and its actions, each a label
//! and the request to send; the app's menu comes the same way. So a new feature is written once, here,
//! for every phone. The texts are Tin Pan's own, from the same translations as the desktop app.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tinpan_core::Error;
use tinpan_core::api::LibraryQuery;
use tinpan_core::billing::BillingInfo;
use tinpan_core::clip::SunoClip;
use tinpan_core::i18n::{self, plural, t, tf};
use tinpan_core::playlist::Playlist;
use tinpan_net::{AccountText, Change, Command, CoverSource, FormId, Network, Response};

mod any_audio;
mod cleaning;
mod exploring;
mod filters;
mod finding;
mod from_song;
mod helping;
mod listening;
mod making;
mod native_sign_in;
mod parts;
mod personas;
mod playing;
mod playlists;
mod rows;
mod saving;
mod several;
mod tools;
mod updating;
mod uploading;
mod writing;

#[cfg(target_os = "android")]
mod android;

#[cfg(target_os = "ios")]
mod ios;

struct Bridge {
    network: Network,
    state: State,
    asked: Asked,
}

/// The requests that may still be answered with a list, newest last, each under the number the commands sent for it
/// carry. A list says which request it answers, so Refresh sends that one again, whatever was asked for since.
#[derive(Default)]
struct Asked {
    last: u64,
    requests: VecDeque<(u64, Value)>,
}

impl Asked {
    /// Requests that never bring a list; the first ones hold a sign-in or a key, the others come often.
    const NO_LIST: [&'static str; 9] = ["start", "log", "sign_in", "oauth_finish", "any_audio_key", "row", "play", "fetch_ahead", "timed_lyrics"];
    /// More than anyone waits for at once.
    const KEPT: usize = 50;

    /// A request came: the number its commands carry. A form's isn't kept, since Refresh would send it again, and it
    /// makes or uploads something.
    fn keep(&mut self, request: &Value) -> u64 {
        if request["op"].as_str().is_none_or(|op| Self::NO_LIST.contains(&op)) || request["values"].is_object() {
            return 0;
        }
        self.last += 1;
        self.requests.push_back((self.last, request.clone()));
        if self.requests.len() > Self::KEPT {
            self.requests.pop_front();
        }
        self.last
    }

    /// Puts the request a list answers in it. One read again after a change goes in place of a list that has its own.
    fn name(&self, asked: u64, event: &mut Value) {
        if event["event"] != "list" || event["refresh"] == true {
            return;
        }
        if let Some((_, request)) = self.requests.iter().find(|(number, _)| *number == asked) {
            event["request"] = request.clone();
        }
    }
}

/// What has to be remembered between a request and what comes back for it.
struct State {
    /// Where fetched songs are written for the app's player.
    song_dir: PathBuf,
    /// Songs with a change on its way to Suno, as they were when it was asked for, for saying what happened to which.
    changing: HashMap<String, SunoClip>,
    /// The user's own handle on Suno, from the songs in their library: it tells their songs in other lists.
    own_handle: Option<String>,
    /// Where downloads are written, each in a folder of its own, before the app puts them with the
    /// phone's music.
    download_dir: PathBuf,
    /// The user's playlists, as last read.
    playlists: Vec<Playlist>,
    /// The songs (their ids, and how they're named) to put in one of the playlists, once those are read.
    picking_for: Option<(Vec<String>, String)>,
    /// Songs with a download running: one at a time for a song, as each has one folder to be written in.
    downloading: HashSet<String>,
    /// The playlists opened (by id) and their songs in order, for moving and removing them.
    playlist_songs: HashMap<String, Vec<SunoClip>>,
    /// The plan as last read: its models, and what a download costs.
    billing: Option<BillingInfo>,
    /// The request for a form that was asked for before the plan was known.
    wanted_form: Option<Value>,
    /// The user's personas and workspaces, for the forms that offer them.
    personas: Vec<tinpan_core::create::Persona>,
    workspaces: Vec<tinpan_core::api::Workspace>,
    /// The Library filters, which the library and its search follow.
    library: tinpan_core::config::LibraryConfig,
    /// Songs downloading one after another (Download all, the marked songs).
    queue: saving::Queue,
    /// Songs being fetched ahead, and the one of them asked to play meanwhile.
    fetching_ahead: HashSet<String>,
    play_when_fetched: Option<SunoClip>,
    /// The song whose timed lyrics were last asked for, and whether with the lines Suno didn't time.
    timed_for: Option<(SunoClip, bool)>,
    /// The phone's system, for a report ("Android 15 (API 35)"), and Settings' format for downloading many songs.
    system: String,
    download_format: String,
    /// Settings, Also save next to each download.
    extras: tinpan_net::Extras,
    /// Make a voice from your singing, waiting for the recording of the phrase.
    voice: Option<tools::Waiting>,
    log_path: PathBuf,
    /// Who is signed in: the name Suno gave (empty when none), or None when signed out.
    signed_in_as: Option<String>,
    /// The Listen for Credits task being rated.
    rating: Option<listening::Rating>,
    /// The persona list, and the custom models, to read again after a change to one of them.
    refresh_personas: Option<tinpan_core::personas::PersonaList>,
    refresh_models: bool,
    /// Explore's shelves as last read, each opened as a list of its own.
    shelves: Vec<tinpan_core::discover::ExploreShelf>,
    /// The marked songs a question or the form to edit them together is about, until its answer.
    several: Vec<SunoClip>,
    /// The Library filters form is waiting for the workspaces.
    filters_asked: bool,
    /// The workspace last made songs in from Create, chosen again when it opens.
    create_workspace: Option<String>,
    /// The persona last made songs with from Create, chosen again when it opens.
    create_persona: Option<String>,
    /// Lyrics drafts as last listed.
    drafts: Vec<tinpan_core::create::LyricsDraft>,
    /// The Create form as last sent, and its model, for the next time it opens.
    create_values: Value,
    /// Each Create form's Lyrics box before Write lyrics or Rewrite replaced it, for Back to my words. Several can
    /// be open, each a tab of the main page.
    words_before: HashMap<FormId, String>,
    /// The Cover forms that asked for a rewrite: theirs is undone by Back to the original words.
    cover_forms: HashSet<FormId>,
    last_model: String,
    /// Songs Suno is still making, and since when each is followed.
    watching: HashMap<String, Instant>,
    checking: bool,
    last_check: Instant,
    watch_failures: u8,
    /// Requests to send once the answers in hand have been read.
    then: Vec<Command>,
    /// Songs Suno wants a captcha for before it makes them, first come first.
    captcha_waiting: Vec<making::Waiting>,
    /// The search of the library and the trash, as far as each has been read, and how many such pages
    /// have been asked for.
    found: HashMap<&'static str, finding::Found>,
    lists_asked: u32,
    /// Settings' clean-up; the downloads to clean up once saved, by id; and the clean-ups on their way.
    cleanup: tinpan_core::config::CleanupConfig,
    /// The app's own files folder: what's kept for good (the clean-up's reference song).
    files_dir: PathBuf,
    cleaning_ids: HashSet<String>,
    clean_jobs: cleaning::Jobs,
    /// The version declined at start, the last message shown, a check asked for and not answered yet, and
    /// whether the checks at start have gone.
    skipped_version: String,
    seen_message: i64,
    update_checking: bool,
    startup_checked: bool,
    any_audio: any_audio::AnyAudio,
}

impl State {
    fn new(song_dir: PathBuf, download_dir: PathBuf) -> Self {
        Self {
            song_dir,
            download_dir,
            changing: HashMap::new(),
            own_handle: None,
            playlists: Vec::new(),
            picking_for: None,
            downloading: HashSet::new(),
            playlist_songs: HashMap::new(),
            billing: None,
            wanted_form: None,
            personas: Vec::new(),
            workspaces: Vec::new(),
            library: tinpan_core::config::LibraryConfig::default(),
            queue: saving::Queue::default(),
            several: Vec::new(),
            shelves: Vec::new(),
            system: String::new(),
            download_format: "mp3".into(),
            extras: saving::NO_EXTRAS,
            voice: None,
            log_path: PathBuf::new(),
            signed_in_as: None,
            rating: None,
            refresh_personas: None,
            refresh_models: false,
            timed_for: None,
            fetching_ahead: HashSet::new(),
            play_when_fetched: None,
            filters_asked: false,
            create_workspace: None,
            create_persona: None,
            drafts: Vec::new(),
            create_values: Value::Null,
            words_before: HashMap::new(),
            cover_forms: HashSet::new(),
            last_model: String::new(),
            watching: HashMap::new(),
            checking: false,
            last_check: Instant::now(),
            watch_failures: 0,
            then: Vec::new(),
            captcha_waiting: Vec::new(),
            found: HashMap::new(),
            lists_asked: 0,
            cleanup: tinpan_core::config::CleanupConfig::default(),
            files_dir: PathBuf::new(),
            cleaning_ids: HashSet::new(),
            clean_jobs: cleaning::Jobs::new(),
            skipped_version: String::new(),
            seen_message: 0,
            update_checking: false,
            startup_checked: false,
            any_audio: any_audio::AnyAudio::default(),
        }
    }

    /// Whether a song found outside the library is the user's own all the same, and so theirs to change.
    fn owns(&self, clip: &SunoClip) -> bool {
        self.own_handle.is_some() && clip.handle == self.own_handle
    }

    /// The library's songs are the user's, so the handle they all have is too. Not with only liked or only disliked
    /// songs shown, which could all be one other person's.
    fn learn_handle(&mut self, library: &[SunoClip]) {
        let only = tinpan_core::api::ONLY;
        if self.library.disliked == only || self.library.show.get("liked").is_some_and(|show| show == only) {
            return;
        }
        let mut handles = library.iter().filter_map(|clip| clip.handle.as_ref()).filter(|handle| !handle.trim().is_empty());
        if self.own_handle.is_none() && let Some(first) = handles.next() && handles.all(|handle| handle == first) {
            self.own_handle = Some(first.clone());
        }
    }
}

/// Set when the network thread has something to read; `events` waits on it.
static WAKE: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

/// Events from work done off the app's main thread but outside the network thread (the phone's own
/// sign-in sheet); `events` hands them over with the rest.
static OUTSIDE: Mutex<Vec<Value>> = Mutex::new(Vec::new());

/// Hands an event to the next `events` call, and wakes it.
pub(crate) fn post(event: Value) {
    OUTSIDE.lock().unwrap_or_else(PoisonError::into_inner).push(event);
    *WAKE.0.lock().unwrap_or_else(PoisonError::into_inner) = true;
    WAKE.1.notify_all();
}

fn bridge() -> MutexGuard<'static, Bridge> {
    static BRIDGE: OnceLock<Mutex<Bridge>> = OnceLock::new();
    let bridge = BRIDGE.get_or_init(|| {
        let network = Network::start_with(|| {
            *WAKE.0.lock().unwrap_or_else(PoisonError::into_inner) = true;
            WAKE.1.notify_all();
        });
        Mutex::new(Bridge { network, state: State::new(std::env::temp_dir(), std::env::temp_dir().join("tinpan-downloads")), asked: Asked::default() })
    });
    bridge.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Takes one request. It never waits on Suno: the answer is `{}`, something that needed no waiting (an
/// event), or `{"error": "..."}` for a request that can't be done. Never panics across the boundary.
pub fn request(json: &str) -> String {
    let answer = std::panic::catch_unwind(|| answer(json)).unwrap_or_else(|_| {
        log::error!("A request panicked");
        Err(Error::api(t("Something went wrong. Details are in the log.")))
    });
    answer.unwrap_or_else(|e| json!({ "error": e.to_string() })).to_string()
}

/// What has happened since the last call, as a JSON array, waiting up to `wait_ms` for something. The
/// app calls it in a loop on one background thread.
pub fn events(wait_ms: u64) -> String {
    // Songs being made are asked about every few seconds, so the wait is no longer than that.
    let following = !bridge().state.watching.is_empty();
    let wait = if following { making::CHECK_EVERY.min(Duration::from_millis(wait_ms)) } else { Duration::from_millis(wait_ms) };
    let (woken, signal) = &WAKE;
    let mut ready = woken.lock().unwrap_or_else(PoisonError::into_inner);
    if !*ready {
        ready = signal.wait_timeout(ready, wait).unwrap_or_else(PoisonError::into_inner).0;
    }
    *ready = false;
    drop(ready);
    let events = std::panic::catch_unwind(|| {
        let mut bridge = bridge();
        let Bridge { network, state, asked } = &mut *bridge;
        let mut events: Vec<Value> = std::mem::take(&mut *OUTSIDE.lock().unwrap_or_else(PoisonError::into_inner));
        while let Some((number, response)) = network.next_answer() {
            // What has to be asked next is still for the same request.
            network.sending_for(number);
            for mut event in happened(response, state) {
                asked.name(number, &mut event);
                events.push(event);
            }
            for command in state.then.drain(..) {
                network.send(command);
            }
        }
        network.sending_for(0);
        if let Some(check) = making::check_due(state) {
            network.send(check);
        }
        events
    });
    Value::Array(events.unwrap_or_else(|_| {
        log::error!("Reading what happened panicked");
        vec![say(t("Something went wrong. Details are in the log."))]
    }))
    .to_string()
}

fn answer(json: &str) -> Result<Value, Error> {
    let request: Value = serde_json::from_str(json).map_err(|e| Error::api(format!("Bad request: {e}")))?;
    let mut bridge = bridge();
    let Bridge { network, state, asked } = &mut *bridge;
    let number = asked.keep(&request);
    network.sending_for(number);
    let mut answer = answer_to(&request, state, network);
    for command in state.then.drain(..) {
        network.send(command);
    }
    network.sending_for(0);
    if let Ok(event) = &mut answer {
        asked.name(number, event);
    }
    answer
}

fn answer_to(request: &Value, state: &mut State, network: &Network) -> Result<Value, Error> {
    let text = |name: &str| request.get(name).and_then(Value::as_str).unwrap_or("");
    let flag = |name: &str| request.get(name).and_then(Value::as_bool).unwrap_or(false);
    match text("op") {
        "start" => {
            i18n::use_language(text("language"), text("system_language"));
            if !text("song_dir").is_empty() {
                state.song_dir = PathBuf::from(text("song_dir"));
            }
            if !text("download_dir").is_empty() {
                state.download_dir = PathBuf::from(text("download_dir"));
            }
            state.system = text("system").to_string();
            // The log, in the app's own files, for problem reports.
            if !text("log_dir").is_empty() {
                state.log_path = PathBuf::from(text("log_dir")).join("tinpan.log");
                tinpan_core::logging::init(&state.log_path);
                log::info!("Tin Pan {} started on {}", tinpan_core::version(), state.system);
            }
            state.download_format = if text("download_format") == "wav" { "wav" } else { "mp3" }.into();
            state.extras = saving::extras(request);
            state.files_dir = PathBuf::from(text("files_dir"));
            state.cleanup = cleaning::config(request, &state.files_dir);
            updating::kept(request, state);
            any_audio::start(text("any_audio_key"), state);
            if !text("library_filters").is_empty() {
                state.library = filters::kept(text("library_filters"));
            }
            return Ok(json!({ "texts": texts(), "menu": menu() }));
        }
        "sign_in" => network.send(Command::SignIn { cookies: text("cookies").into(), device_id: text("device_id").into(), fresh: flag("fresh") }),
        // Google through the phone's own sign-in sheet; its cookies then sign in as above.
        "oauth_start" => native_sign_in::start(text("strategy")),
        "oauth_finish" => native_sign_in::finish(text("came_back")),
        "oauth_cancel" => native_sign_in::cancel(text("why")),
        "sign_out" => {
            network.send(Command::SignOut);
            // The filters are the app's, not the account's: they stay, as on the desktop.
            // So are the phone's own settings and its name for reports.
            let library = std::mem::take(&mut state.library);
            let (system, format, log_path, extras) = (std::mem::take(&mut state.system), std::mem::take(&mut state.download_format), std::mem::take(&mut state.log_path), state.extras);
            // As are the clean-up, the update check and the message shown, and clean-ups still running.
            let old = std::mem::replace(state, State::new(PathBuf::new(), PathBuf::new()));
            *state = State::new(old.song_dir, old.download_dir);
            state.library = library;
            (state.system, state.download_format, state.log_path, state.extras) = (system, format, log_path, extras);
            (state.cleanup, state.files_dir, state.cleaning_ids, state.clean_jobs) = (old.cleanup, old.files_dir, old.cleaning_ids, old.clean_jobs);
            (state.skipped_version, state.seen_message, state.update_checking, state.startup_checked) = (old.skipped_version, old.seen_message, old.update_checking, old.startup_checked);
            // AnyAudio is another site: its key and uploads don't go with Suno's sign-in.
            state.any_audio = old.any_audio;
            // Suno ended the sign-in: the app has said why, and shows itself signed out.
            return Ok(if flag("ended") { json!({}) } else { json!({ "event": "signed_out", "said": t("Signed out.") }) });
        }
        // What went wrong in the app's own code, for problem reports.
        "log" => {
            log::warn!("{}", text("line"));
            return Ok(json!({}));
        }
        // One of the app's rows, with the change a "row" event brought made to it.
        "row" => return rows::redrawn(&request["row"], &request["change"]).ok_or_else(|| Error::api("The request has no song.")),
        "library" => {
            let cursor = Some(text("cursor")).filter(|c| !c.is_empty()).map(str::to_string);
            let search = Some(text("search").trim()).filter(|s| !s.is_empty()).map(str::to_string);
            network.send(Command::LoadLibrary { query: LibraryQuery { cursor, search, library: state.library.clone() }, more: flag("more") });
        }
        // The workspaces are read first, as on the desktop, so the form lists them as they are now.
        "filters_form" => {
            // Asked once: a second tap before the workspaces are in would open a second form.
            if !state.filters_asked {
                state.filters_asked = true;
                network.send(Command::Workspaces { for_filters: true });
            }
        }
        "filters" => return filters::apply(request, state),
        "library_search" => {
            let term = text("term").trim();
            return Ok(if term.is_empty() { json!({}) } else { finding::ask(finding::SEARCH, term, flag("more"), state, network) });
        }
        "trash_list" => return Ok(finding::ask(finding::TRASH, "", flag("more"), state, network)),
        "trashed_playlists" => network.send(Command::TrashedPlaylists),
        "restore_playlist" => network.send(Command::RestorePlaylist { playlist_id: text("id").into(), name: text("name").into() }),
        "playlists" => {
            state.picking_for = None;
            network.send(Command::Playlists { asked: true });
        }
        "playlist" => network.send(Command::PlaylistSongs { playlist_id: text("id").into(), announce: true }),
        "trending" => network.send(Command::Trending { announce: true }),
        "following" => network.send(Command::Following { announce: true }),
        "history" => network.send(Command::ListenHistory),
        "hooks" => network.send(Command::Hooks { liked: flag("liked") }),
        "search_suno" => {
            let term = text("term").trim();
            if term.is_empty() {
                return Ok(json!({}));
            }
            network.send(Command::SearchSuno { term: term.into() });
            return Ok(say(t("Searching.")));
        }
        "search_styles" => {
            let term = text("term").trim();
            if !term.is_empty() {
                network.send(Command::SearchStyles { term: term.chars().take(100).collect() });
            }
        }
        "account" => network.send(Command::Account { say: Some(if text("say") == "plan" { AccountText::Plan } else { AccountText::Credits }) }),
        "new_playlist" => {
            if !text("name").trim().is_empty() {
                network.send(Command::NewPlaylist { name: text("name").trim().into() });
            }
        }
        "rename_playlist" | "trash_playlist" => {
            let Some(playlist) = state.playlists.iter().find(|p| p.id == text("id")) else { return Err(Error::api(t("Choose a playlist first."))) };
            if text("op") == "trash_playlist" {
                network.send(Command::TrashPlaylist { playlist_id: playlist.id.clone(), name: playlist.display_name() });
            } else if !text("name").trim().is_empty() {
                network.send(Command::RenamePlaylist { playlist_id: playlist.id.clone(), name: text("name").trim().into(), description: playlist.description.clone() });
            }
        }
        // Sent by the main page once it's there to show what comes: the message, and the quiet update check.
        "startup_checks" => {
            if !state.startup_checked {
                state.startup_checked = true;
                for command in updating::at_start(request) {
                    network.send(command);
                }
            }
        }
        "check_updates" => match updating::check(state) {
            Ok(Some(command)) => {
                network.send(command);
                return Ok(say(t("Checking for updates.")));
            }
            Ok(None) => {}
            Err(already) => return Ok(say(already)),
        },
        "skip_update" => return Ok(updating::skip(text("version"), state)),
        "clean_picked" => {
            if let Some(command) = cleaning::picked(request, state)? {
                let title = match &command {
                    Command::Clean { title, .. } => title.clone(),
                    _ => String::new(),
                };
                network.send(command);
                return Ok(quiet(tf("Cleaning up {0}.", &[&title])));
            }
        }
        "check_watermark" | "strip_watermark" => {
            if let Some(command) = saving::watermark(request, text("op") == "strip_watermark", state)? {
                network.send(command);
            }
        }
        "playlist_cover" => {
            let path = PathBuf::from(text("path"));
            if !path.is_file() {
                return Ok(json!({}));
            }
            network.send(Command::PlaylistCover { id: text("id").into(), name: text("name").into(), path });
            return Ok(say(t("Sending the picture.")));
        }
        "album_form" => {
            let Some(playlist) = state.playlists.iter().find(|p| p.id == text("id")) else { return Err(Error::api(t("Choose a playlist first."))) };
            return Ok(playlists::album_form(playlist));
        }
        "make_album" => {
            if let Some(command) = playlists::make_album(request) {
                network.send(command);
            }
        }
        "add_to" => {
            let playlist = state.playlists.iter().find(|p| p.id == text("playlist")).cloned();
            let new_name = text("name").trim().to_string();
            if playlist.is_none() && new_name.is_empty() {
                return Err(Error::api(t("Give the new playlist a name.")));
            }
            let clip_ids: Vec<String> = request["clip_ids"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
            network.send(Command::AddToPlaylist { playlist, new_name, clip_ids });
        }
        // Several songs at once: the marked ones, or every one in a list.
        op if several::OPS.contains(&op) => return several::asked(op, request, state),
        "batch_edit" => return several::batch_edit(request, state),
        op if exploring::OPS.contains(&op) => return exploring::asked(op, request, state),
        "playback_menu" => return Ok(playing::menu(cfg!(target_os = "ios"))),
        "speeds" => return Ok(playing::speeds(request["now"].as_u64())),
        "sleep_times" => return Ok(playing::sleep_times(request["left"].as_u64(), flag("song_end"))),
        op if personas::OPS.contains(&op) => return personas::asked(op, request, state),
        op if any_audio::OPS.contains(&op) => return any_audio::asked(op, request, state),
        op if listening::OPS.contains(&op) => return listening::asked(op, request, state),
        op if helping::OPS.contains(&op) => return helping::asked(op, request, state),
        op if tools::OPS.contains(&op) => return tools::asked(op, request, state),
        // Join the marked songs in Studio, and My taste.
        op if parts::LIST_OPS.contains(&op) => return parts::list_asked(op, request, state),
        // A list ended and Settings allows it: songs Suno picks after the last one played.
        "autoplay" => network.send(Command::Autoplay { seed_id: text("seed").into() }),
        "mashup_form" => return Ok(personas::mashup_form()),
        "notifications" => network.send(Command::Notifications { say: true }),
        "notifications_read" => network.send(Command::MarkNotificationsRead),
        "listen_stats" => network.send(Command::ListenStats),
        // A page a row carries (About this creator).
        "page" => return Ok(page(text("title").into(), text("text").into())),
        "upload_form" => return uploading::form(text("path"), text("name")),
        "upload" => return uploading::upload(request, state),
        "create_form" => {
            if state.billing.is_some() {
                return Ok(making::form(state));
            }
            state.wanted_form = Some(request.clone());
            network.send(Command::Account { say: None });
        }
        "create" => return making::start(request, state, network),
        "captcha_done" => return Ok(making::captcha_passed(text("token"), state, network)),
        "captcha_failed" => return Ok(making::captcha_failed(state)),
        // Style and lyrics help in an open form, which stays open.
        op if writing::OPS.contains(&op) => return writing::asked(op, request, state),
        // Everything below is about one song, which the request carries.
        op => {
            let clip = clip(request)?;
            let id = clip.id.clone();
            let mut remember = |clip: SunoClip| state.changing.insert(clip.id.clone(), clip);
            match op {
                "play" => {
                    // Fetched before and still there: it plays without asking Suno again.
                    if let Some(path) = fetched_song(&state.song_dir, &clip) {
                        return Ok(song_event(&clip, &path));
                    }
                    // Being fetched ahead already: it plays when that's in, rather than being fetched twice.
                    if state.fetching_ahead.contains(&id) {
                        state.play_when_fetched = Some(clip);
                        return Ok(json!({}));
                    }
                    state.play_when_fetched = None;
                    network.send(Command::FetchSong { clip: Box::new(clip), ahead: false });
                }
                // The song after the playing one, so it starts at once when its turn comes.
                "fetch_ahead" => {
                    // One Suno is still making would only be fetched again when it plays.
                    if clip.is_complete() && fetched_song(&state.song_dir, &clip).is_none() && state.fetching_ahead.insert(id) {
                        network.send(Command::FetchSong { clip: Box::new(clip), ahead: true });
                    }
                }
                "react" => {
                    let reaction = match text("reaction") {
                        "LIKE" => Some("LIKE"),
                        "DISLIKE" => Some("DISLIKE"),
                        _ => None,
                    };
                    network.send(Command::React { clip_id: id, reaction });
                    remember(clip);
                }
                "lyrics" => network.send(Command::Lyrics { clip: Box::new(clip) }),
                "details" => return Ok(page(tf("Details: {0}", &[&clip.display_title()]), clip.details_text())),
                "information" => return Ok(page(tf("Information: {0}", &[&clip.display_title()]), clip.info_lines().join("\n"))),
                "similar" => network.send(Command::Similar { clip: Box::new(clip) }),
                "remixes" => network.send(Command::Remixes { clip: Box::new(clip) }),
                "original" => network.send(Command::Original { clip: Box::new(clip) }),
                "creator" => match clip.handle.as_deref().map(str::trim).filter(|handle| !handle.is_empty()) {
                    Some(handle) => network.send(Command::Creator { handle: handle.to_string() }),
                    None => return Err(Error::api(t("Suno didn't say who made this song."))),
                },
                "copy_link" => return Ok(json!({ "event": "copy", "text": clip.web_link(), "said": t("Link copied.") })),
                "share_link" => network.send(Command::ShareLink { clip_id: id }),
                "any_audio_form" => return any_audio::wanted(clip, state),
                "any_audio_upload" => return any_audio::upload(request, clip, state),
                "public" => {
                    network.send(Command::Change { clip_id: id, change: Change::Public(flag("public")) });
                    remember(clip);
                }
                "not_interested" => {
                    network.send(Command::Change { clip_id: id, change: Change::NotInterested(true) });
                    remember(clip);
                }
                "trash" | "restore" => {
                    network.send(Command::Trash { clip_ids: vec![id], trashed: op == "trash" });
                    remember(clip);
                }
                "delete_forever" => {
                    network.send(Command::DeleteForever { clip_ids: vec![id] });
                    remember(clip);
                }
                "cover_picture" => return Ok(cover_sources(&clip)),
                // The playing song's lines, for reading them as they're sung.
                "timed_lyrics" => {
                    playing::ask(clip, flag("all_lines"), state);
                    return Ok(json!({}));
                }
                "remix_allowed" => {
                    network.send(Command::Change { clip_id: id, change: Change::RemixAllowed(flag("allowed")) });
                    remember(clip);
                }
                op if exploring::SONG_OPS.contains(&op) => return exploring::song_asked(op, request, clip, flag("mine"), state),
                "song_cover" => {
                    let (source, said) = match text("source") {
                        "file" => {
                            let path = PathBuf::from(text("path"));
                            if !path.is_file() {
                                return Ok(json!({}));
                            }
                            (CoverSource::File(path), say(t("Sending the picture.")))
                        }
                        "drawn" | "visual" if text("description").trim().is_empty() => return Err(Error::api(t("Describe the picture first."))),
                        "drawn" => (CoverSource::Drawn(text("description").trim().into()), say(t("Suno is drawing the picture."))),
                        "visual" => (CoverSource::Visual { prompt: text("description").trim().into(), model: text("model").into() }, say(t("Suno is drawing the picture."))),
                        _ => (CoverSource::SunosOwn, json!({})),
                    };
                    network.send(Command::SongCover { clip_id: id, title: clip.display_title(), source });
                    return Ok(said);
                }
                "pick_playlist" => {
                    state.picking_for = Some((vec![id], clip.display_title()));
                    network.send(Command::Playlists { asked: true });
                }
                "remove_from" => network.send(Command::RemoveFromPlaylist { playlist_id: text("playlist").into(), clip_ids: vec![id] }),
                "move_in" => return Ok(playlists::move_song(state, network, text("playlist"), &id, request.get("by").and_then(Value::as_i64).unwrap_or(0))),
                "download" => {
                    from_song::finished(&clip)?;
                    if let Some(question) = saving::ask_before_wav(request, &clip, state) {
                        return Ok(question);
                    }
                    return saving::download(clip, text("format"), state, network);
                }
                "download_suno" => {
                    from_song::finished(&clip)?;
                    return saving::download_through_suno(clip, text("format"), state, network);
                }
                other => return from_song::asked(other, request, clip, state),
            }
        }
    }
    Ok(json!({}))
}

/// A form that waited for the plan, now that the plan is in.
fn wanted_form(request: &Value, state: &mut State) -> Result<Value, Error> {
    match request["op"].as_str().unwrap_or("") {
        "create_form" => Ok(making::form(state)),
        op if tools::NEEDS_PLAN.contains(&op) => tools::asked(op, request, state),
        op => from_song::asked(op, request, clip(request)?, state),
    }
}

/// What the app is told for one thing the network thread reported.
fn happened(response: Response, state: &mut State) -> Vec<Value> {
    match response {
        Response::SongsChecked(result) => making::checked(result, state),
        other => event(other, state).into_iter().collect(),
    }
}

/// One thing the network thread reported, as the app reads it; None for what the app has no use for yet.
fn event(response: Response, state: &mut State) -> Option<Value> {
    if let Response::Account { info: Ok(info), .. } = &response {
        state.billing = Some((**info).clone());
    }
    Some(match response {
        Response::SignedIn { user_name, fresh } => {
            // What the forms offer: the plan's models, the personas and the workspaces.
            state.then.extend([Command::Account { say: None }, Command::Personas, Command::Workspaces { for_filters: false }]);
            // For About; a sign-out starts State over, so it's gone then.
            state.signed_in_as = Some(user_name.clone());
            json!({ "event": "signed_in", "said": signed_in_text(&user_name), "user_name": user_name, "cookies": fresh })
        }
        Response::Personas(list) => {
            state.personas = list;
            return None;
        }
        Response::Workspaces { list, for_filters } => {
            // A list that didn't load comes back empty, and keeps the one already here.
            if !list.is_empty() {
                state.workspaces = list;
            }
            if !for_filters {
                return None;
            }
            state.filters_asked = false;
            filters::form(state)
        }
        Response::StyleBoosted { style, form } => writing::boosted(&style, form),
        Response::StyleIdeas { ideas, form } => writing::ideas(&ideas, form),
        Response::WatermarkChecked { verdict } => saving::checked(verdict),
        Response::WatermarkStripped { title, path, copy } => saving::stripped(&title, &path, copy),
        Response::VoicePhrase { singing, phrase, details, attempt } => tools::phrase(singing, phrase, details, attempt, state),
        // Browse community styles, said as the desktop says it.
        Response::CommunityStyles { term, styles } if styles.is_empty() => say(tf("No community styles found for {0}.", &[&term])),
        Response::CommunityStyles { term, styles } => say(tf("Community styles for {0}: {1}", &[&term, &styles.join(", ")])),
        Response::LyricsWritten { title, text, form } => writing::written(title, &text, form),
        Response::MyTaste(summary) => parts::my_taste(summary),
        Response::Cowritten { text, form } => writing::cowritten(&text, form, state),
        Response::LyricsDrafts { drafts, form } => writing::drafts(drafts, form, state),
        Response::DraftText { draft, text, form } => writing::draft_text(&draft, text, form),
        Response::CoverLyrics { clip, lyrics } => from_song::cover_form(&clip, lyrics.as_deref(), state).unwrap_or_else(|error| failure("failed", &error, json!({}))),
        Response::VideoReady { clip_id, url } => {
            let said = tf("The video for {0} is ready. Download video saves it.", &[&state.changing.get(&clip_id)?.display_title()]);
            let mut ready = rows::changed(state, &clip_id, json!({ "video_url": url }), said);
            ready["level"] = json!("quiet");
            ready
        }
        Response::SignInFailed { error, fresh } => {
            log::info!("Sign-in not accepted{}: {error}", if fresh { " (new cookies)" } else { "" });
            failure("sign_in_failed", &error, json!({ "fresh": fresh }))
        }
        // Clerk rotates the sign-in cookies now and then; the app saves these in place of the old ones.
        Response::CookiesRotated(cookies) => json!({ "event": "cookies", "cookies": cookies }),
        Response::Library { page, more } => {
            state.learn_handle(&page.clips);
            json!({
                "event": "library",
                "rows": page.clips.iter().map(|clip| song(clip, true)).collect::<Vec<_>>(),
                "next_cursor": page.next_cursor.as_ref().filter(|_| page.has_more.unwrap_or(true)),
                "more": more,
            })
        }
        // Why follows, as "failed"; this only says that no page is on its way any more.
        Response::LibraryFailed { more } => json!({ "event": "library_failed", "more": more }),
        Response::ListPage { page, tag } => return finding::answered(page, &tag, state),
        Response::Song { clip, data, ahead } => {
            let path = song_path(&state.song_dir, &clip, &data);
            // Asked to play while it was being fetched ahead: it plays now.
            let wanted = ahead && state.fetching_ahead.remove(&clip.id) && state.play_when_fetched.as_ref().is_some_and(|waiting| waiting.id == clip.id);
            if wanted {
                state.play_when_fetched = None;
            }
            match write_song(&state.song_dir, &path, &data) {
                // Fetched ahead: it waits in its file for its turn.
                Ok(()) if ahead && !wanted => return None,
                Ok(()) => song_event(&clip, &path),
                Err(e) if ahead && !wanted => {
                    log::warn!("A song fetched ahead wasn't written: {e}");
                    return None;
                }
                Err(e) => failure("song_failed", &Error::Io(e.to_string()), json!({ "id": clip.id })),
            }
        }
        // Fetching ahead didn't work; a play that waited for it asks for the song itself, so a failure is said.
        Response::AheadFailed { clip } => {
            state.fetching_ahead.remove(&clip.id);
            if state.play_when_fetched.take_if(|waiting| waiting.id == clip.id).is_some() {
                state.then.push(Command::FetchSong { clip, ahead: false });
            }
            return None;
        }
        Response::SongFailed { clip, error } => failure("song_failed", &error, json!({ "id": clip.id })),
        Response::Reacted { clip_id, state: reaction, asked } => {
            let clip = state.changing.get_mut(&clip_id)?;
            let title = clip.display_title();
            let said = match (asked, clip.is_liked) {
                (Some("LIKE"), _) => tf("Liked {0}.", &[&title]),
                (Some(_), _) => tf("Disliked {0}.", &[&title]),
                (None, true) => tf("Like removed from {0}.", &[&title]),
                (None, false) => tf("Dislike removed from {0}.", &[&title]),
            };
            clip.set_reaction(reaction.as_deref());
            let change = json!({ "is_liked": clip.is_liked, "reaction": clip.reaction });
            rows::changed(state, &clip_id, change, said)
        }
        Response::Changed { clip_id, change } => {
            let title = state.changing.get(&clip_id)?.display_title();
            match change {
                Change::Public(public) => {
                    let said = if public { tf("{0} is public.", &[&title]) } else { tf("{0} is private.", &[&title]) };
                    rows::changed(state, &clip_id, json!({ "is_public": public }), said)
                }
                Change::NotInterested(true) => say(tf("Suno will suggest fewer songs like {0}.", &[&title])),
                Change::RemixAllowed(allowed) => {
                    let said = if allowed { t("Others may now cover and remix it.") } else { t("Others can no longer cover or remix it.") };
                    rows::changed(state, &clip_id, json!({ "metadata": { "can_remix": allowed } }), said)
                }
                Change::Details { title: new_title, lyrics } => {
                    let mut change = json!({});
                    if let Some(new_title) = new_title {
                        change["title"] = json!(new_title);
                    }
                    if let Some(lyrics) = lyrics {
                        change["metadata"] = json!({ "prompt": lyrics });
                    }
                    rows::changed(state, &clip_id, change, t("Saved."))
                }
                _ => return None,
            }
        }
        // Into the trash or out of it, the song leaves the list it was in.
        Response::Trashed { clip_ids, trashed } => {
            let named = left(state, &clip_ids);
            let said = if trashed { tf("Moved {0} to trash.", &[&named]) } else { tf("Restored {0} from the trash.", &[&named]) };
            // `gone`: one that's playing stops. A song restored plays on.
            json!({ "event": "removed", "ids": clip_ids, "gone": trashed, "said": said })
        }
        Response::DeletedForever { clip_ids } => {
            let named = left(state, &clip_ids);
            json!({ "event": "removed", "ids": clip_ids, "gone": true, "said": tf("Deleted {0} for good.", &[&named]) })
        }
        // The large picture Suno gave before is the old cover's.
        Response::SongCovered { clip_id, url: Some(url), said } => rows::changed(state, &clip_id, json!({ "image_url": url, "image_large_url": null }), said),
        Response::SongCovered { said, .. } => say(said),
        Response::TrashedPlaylists(list) => playlists::trashed(&list),
        Response::PlaylistRestored { name } => say(tf("Restored {0}.", &[&name])),
        Response::Playlists { list, asked } => {
            state.playlists = list;
            playlists::read(asked, state)
        }
        Response::PlaylistSongs { playlist_id, songs, announce } => playlists::opened(state, playlist_id, songs, announce),
        Response::PlaylistMade(playlist) => playlists::changed(state, tf("Made playlist {0}.", &[&playlist.display_name()])),
        Response::PlaylistRenamed => playlists::changed(state, t("Saved.")),
        Response::PlaylistTrashed { name, .. } => playlists::changed(state, tf("Moved {0} to trash.", &[&name])),
        Response::AddedToPlaylist { playlist, .. } => playlists::changed(state, tf("Added to {0}.", &[&playlist.display_name()])),
        Response::RemovedFromPlaylist { playlist_id, clip_ids } => return playlists::removed(state, &playlist_id, &clip_ids),
        // One to clean up waits for the clean-up, which comes next, before it's saved.
        Response::Downloaded { clip, through_suno } => match cleaning::downloaded(&clip, through_suno, state) {
            Some(()) => return None,
            None => saving::saved(&clip, through_suno, state),
        },
        Response::Cleaned { title, path, result } => return cleaning::cleaned(&title, &path, result, state),
        Response::UpdateChecked { result, manual } => return updating::checked(result, manual, state),
        Response::MessageChecked(result) => return updating::message(result, state),
        Response::DownloadFailed { clip, format, error, offer, .. } => return saving::failed(*clip, &format, &error, offer, state),
        Response::AnyAudioTags { clip, tags } => return any_audio::tags_read(&clip, tags, state),
        Response::AnyAudioUploaded { upload, link } => any_audio::uploaded(*upload, link, state),
        Response::Uploaded { clip, title, details_saved } => uploading::uploaded(&clip, &title, details_saved, state),
        // The library is read again with the changes, as on the desktop.
        Response::BatchMetadataEdited { updated } if updated > 0 => json!({ "event": "reload_library", "said": tf("Updated {0}.", &[&plural(updated as i64, "{0} song", "{0} songs")]) }),
        Response::SongsStarted { clips, job } => making::started(&clips, job, state),
        Response::CaptchaNeeded { request, provider, model_takes_voice, job } => return making::captcha_needed(making::Waiting { request, provider, takes_voice: model_takes_voice, job }, state),
        Response::Account { info, say: None, .. } if state.wanted_form.is_some() => {
            let request = state.wanted_form.take()?;
            match info.and_then(|_| wanted_form(&request, state)) {
                // Nothing to show yet: a cover's form comes once the song's words are in.
                Ok(form) if form.as_object().is_some_and(serde_json::Map::is_empty) => return None,
                Ok(form) => form,
                Err(error) => failure("failed", &error, json!({})),
            }
        }
        Response::Trending { songs, .. } if songs.is_empty() => say(t("Nothing trending came back.")),
        Response::Trending { songs, .. } => list(t("Trending"), &songs, state),
        Response::Following { songs, .. } if songs.is_empty() => say(t("Nothing new from the people you follow.")),
        Response::Following { songs, .. } => list(t("From people you follow"), &songs, state),
        Response::ResultList { title, songs, creator: Some(page), .. } => exploring::creator_songs(title, &songs, &page, state),
        Response::ResultList { title, songs, .. } => list(title, &songs, state),
        Response::TimedLyrics { clip_id, words } => return playing::lines(&clip_id, &words, state),
        Response::ReportSent { kind, number } => helping::report_sent(kind, number),
        Response::Autoplay(result) => helping::picks(result, state),
        Response::ListenProfile(known) => listening::profile_form(known.map(|p| *p)),
        Response::ListenTask { task, songs, check_due, said } => listening::task(*task, songs, check_due, &said, state),
        Response::ListenCheck { task_id, answers, listened } => listening::check_needed(&task_id, answers, listened, state),
        Response::PersonaList { list, personas } => personas::listed(list, &personas, state),
        Response::PendingModels(pending) => personas::models(&pending, state),
        Response::ModelBases(bases) => personas::train_form(&bases, state),
        Response::TooFewSongs(count) => personas::too_few(count),
        Response::Mashup { text, form } => personas::mashed(&text, form),
        Response::Notifications { list, .. } if list.is_empty() => say(t("No notifications.")),
        // Read on Suno too by the first line; the others are what Suno says.
        Response::Notifications { list, .. } => {
            let mut rows = vec![json!({ "id": "", "text": plain(t("Mark _notifications as read")), "open": { "op": "notifications_read" }, "once": true })];
            rows.extend(list.iter().map(|n| json!({ "id": "", "text": n.spoken_text() })));
            json!({ "event": "list", "title": plain(t("_Notifications")), "rows": rows, "said": plural(list.len() as i64, "{0} notification.", "{0} notifications.") })
        }
        Response::NotificationsRead => say(t("Notifications marked as read.")),
        Response::ListenStats(stats) => {
            let lines = stats.lines();
            if lines.is_empty() { say(t("Suno has no Listen for Credits numbers for you yet.")) } else { page(t("Listen for credits stats"), lines.join("\n")) }
        }
        Response::Explore { shelves, .. } => exploring::explored(shelves, state),
        Response::Contests { contests, songs, .. } => exploring::contests(&contests, &songs, state),
        Response::Family { clip, family } => exploring::family(&clip, &family),
        Response::Credits { clip, sources, count, capped } => exploring::credits(&clip, &sources, count, capped),
        Response::CreatorPlaylists(page) => exploring::creator_playlists(&page),
        Response::Comments { clip, comments } => exploring::comments(&clip, &comments),
        Response::TempoAndKey { title, found } => say(found.line(&title)),
        Response::ShowRemixes { clip_id, show } => exploring::remixes_shown(&clip_id, show, state),
        Response::Lyrics { text, .. } if text.trim().is_empty() => say(t("This song has no lyrics.")),
        Response::Lyrics { clip, text } => page(tf("Lyrics: {0}", &[&clip.display_title()]), text),
        Response::ShareLink(link) => json!({ "event": "copy", "text": link, "said": t("Share link copied.") }),
        Response::Account { info: Ok(info), say: Some(AccountText::Credits), .. } => say(info.credits_text()),
        Response::Account { info: Ok(info), personalization, say: Some(AccountText::Plan) } => page(t("Account"), info.subscription_text(personalization)),
        Response::Account { info: Err(error), say: Some(_), .. } => failure("failed", &error, json!({})),
        Response::Say(said) => say(said),
        Response::SayError(said) => always(said),
        Response::Progress(said) => quiet(said),
        Response::Failed(error) => failure("failed", &error, json!({})),
        _ => return None,
    })
}

/// Songs that left where they were, named for saying so; they leave the lists kept here too.
fn left(state: &mut State, clip_ids: &[String]) -> String {
    finding::gone(state, clip_ids);
    let songs: Vec<SunoClip> = clip_ids.iter().filter_map(|id| state.changing.remove(id)).collect();
    several::named(&songs)
}

/// Something that didn't work: the sentence to say, and whether Suno wants a new sign-in.
fn failure(event: &str, error: &Error, mut more: Value) -> Value {
    more["event"] = json!(event);
    more["error"] = json!(error.to_string());
    more["sign_in_needed"] = json!(matches!(error, Error::SignInRequired(_)));
    more
}

fn say(said: String) -> Value {
    json!({ "event": "say", "said": said })
}

/// Background news (songs ready, progress), as the desktop's say_quietly: held back unless the speech
/// level is Everything.
fn quiet(said: String) -> Value {
    json!({ "event": "say", "said": said, "level": "quiet" })
}

/// Said whatever the speech level, as the desktop's say_error.
fn always(said: String) -> Value {
    json!({ "event": "say", "said": said, "level": "error" })
}

/// A page of text to read: lyrics, a song's details, the plan.
fn page(title: String, text: String) -> Value {
    json!({ "event": "page", "title": title, "text": text })
}

/// A list of anyone's songs to open on top of the one showing.
fn list(title: String, songs: &[SunoClip], state: &State) -> Value {
    json!({ "event": "list", "title": title, "rows": songs.iter().map(|clip| song(clip, state.owns(clip))).collect::<Vec<_>>() })
}

fn song_event(clip: &SunoClip, path: &Path) -> Value {
    // The title, creator and picture are for the phone's own player controls (the lock screen, a headset).
    json!({
        "event": "song",
        "id": clip.id,
        "path": path,
        "title": clip.display_title(),
        "artist": clip.creator_name.as_deref().or(clip.handle.as_deref()).unwrap_or_default(),
        "image": clip.image_large_url.as_deref().or(clip.image_url.as_deref()),
        "said": tf("Playing: {0}.", &[&clip.display_title()]),
    })
}

fn signed_in_text(name: &str) -> String {
    if name.is_empty() { t("Signed in.") } else { tf("Signed in as {0}.", &[&name]) }
}

fn clip(request: &Value) -> Result<SunoClip, Error> {
    request.get("clip").and_then(SunoClip::from_value).ok_or_else(|| Error::api("The request has no song."))
}

/// A song as a row: what to say for it, what can be done with it, and the song itself to hand back
/// (with `mine`) in a request about it. `mine`: from the user's own library, so theirs to change.
fn song(clip: &SunoClip, mine: bool) -> Value {
    json!({
        "id": clip.id,
        "text": if mine { clip.spoken_text() } else { clip.spoken_with_creator() },
        "can_play": clip.can_play(),
        "mine": mine,
        "clip": clip,
        "actions": actions(clip, mine),
    })
}

/// What can be done with a song besides playing it, in the desktop's words. A screen reader goes through them one by
/// one, so what's done most comes first: liking, playing next, reading about it, making from it and downloading;
/// then sharing it, and changing or removing it.
fn actions(clip: &SunoClip, mine: bool) -> Vec<Value> {
    let action = |label: &str, request: Value| json!({ "label": plain(t(label)), "request": request });
    let mut actions = vec![
        if clip.is_liked { action("Remove your like", json!({ "op": "react" })) } else { action("Like it", json!({ "op": "react", "reaction": "LIKE" })) },
        if clip.is_disliked() { action("Remove d_islike", json!({ "op": "react" })) } else { action("D_islike", json!({ "op": "react", "reaction": "DISLIKE" })) },
        // Up next is the app's own, as the player is.
        action("Play ne_xt", json!({ "op": "queue_next" })),
        action("Add to _queue", json!({ "op": "queue_add" })),
        action("_Lyrics", json!({ "op": "lyrics" })),
        action("_Details, with the lyrics", json!({ "op": "details" })),
        action("Song in_formation", json!({ "op": "information" })),
        action("_Comments", json!({ "op": "comments_list" })),
        // Similar songs, the creator's, the original, covers, the family tree and credits, as the desktop's
        // submenu: one action, so a row keeps fewer than a screen reader's actions menu can hold.
        action("Related so_ngs", json!({ "op": "related" })),
    ];
    // Extend, Cover, Remaster and the rest, as a list to pick from. `marks`: the app sends the list's marked
    // songs with it, for Mashup with the marked song.
    let mut make_from = action("_Make from it", json!({ "op": "make_from" }));
    make_from["marks"] = json!(true);
    actions.push(make_from);
    actions.push(action("Download MP_3", json!({ "op": "download", "format": "mp3" })));
    actions.push(action("Download _WAV", json!({ "op": "download", "format": "wav" })));
    if clip.video_url.as_deref().is_some_and(|url| !url.is_empty()) {
        actions.push(action("Download _video", json!({ "op": "download", "format": "mp4" })));
    }
    actions.push(action("Add to playli_st...", json!({ "op": "pick_playlist" })));
    actions.push(action("Copy l_ink", json!({ "op": "copy_link" })));
    actions.push(action("Copy Suno share lin_k", json!({ "op": "share_link" })));
    actions.push(action("Upload to _AnyAudio...", json!({ "op": "any_audio_form" })));
    if mine && clip.is_trashed == Some(true) {
        actions.push(action("Restore from tr_ash", json!({ "op": "restore" })));
        let mut delete = action("Delete fo_rever...", json!({ "op": "delete_forever" }));
        delete["confirm"] = json!({ "text": tf("Delete \"{0}\" for good? This can't be undone.", &[&clip.display_title()]), "ok": t("Delete forever") });
        actions.push(delete);
    } else if mine {
        actions.push(if clip.is_public { action("Make p_rivate", json!({ "op": "public", "public": false })) } else { action("Make p_ublic", json!({ "op": "public", "public": true })) });
        let can_remix = clip.metadata.as_ref().and_then(|m| m.can_remix) != Some(false);
        actions.push(if can_remix { action("Stop remi_xes", json!({ "op": "remix_allowed", "allowed": false })) } else { action("Allow remi_xes", json!({ "op": "remix_allowed", "allowed": true })) });
        let listed = clip.metadata.as_ref().and_then(|m| m.show_remix) == Some(true);
        actions.push(action(if listed { "Hide the list of re_mixes" } else { "Show the list of re_mixes" }, json!({ "op": "show_remixes" })));
        actions.push(action("Edit title and l_yrics...", json!({ "op": "edit_form" })));
        actions.push(action("Co_ver picture...", json!({ "op": "cover_picture" })));
        // Asked about first, as on the desktop.
        let mut trash = action("Move to tr_ash", json!({ "op": "trash" }));
        trash["confirm"] = json!({ "text": tf("Move {0} to your Suno trash?", &[&clip.display_title()]), "ok": t("Move to trash") });
        actions.push(trash);
    } else {
        actions.push(action("Not interes_ted: fewer like this", json!({ "op": "not_interested" })));
    }
    actions
}

/// Where a song's new cover picture comes from: a picture on the phone (`pick` has the app choose one and
/// put its path in the request), one Suno draws from a description, or Suno's own again.
fn cover_sources(clip: &SunoClip) -> Value {
    let source = |source: &str| json!({ "op": "song_cover", "source": source, "clip": clip });
    let mut rows = vec![
        json!({ "id": "", "text": t("A picture from this phone"), "open": source("file"), "pick": { "field": "path", "mime": "image/*", "types": ["image/jpeg", "image/png", "image/webp"] }, "once": true }),
        json!({
            "id": "",
            "text": t("A picture Suno draws from your description"),
            "open": source("drawn"),
            "ask": { "field": "description", "title": plain(t("_Description, for a picture Suno draws")), "ok": t("Change") },
            "once": true,
        }),
        json!({ "id": "", "text": t("Suno's own cover again"), "open": source("own"), "once": true }),
    ];
    rows.extend(tinpan_core::pictures::QUALITIES.iter().map(|(model, words)| {
        let mut open = source("visual");
        open["model"] = json!(model);
        json!({ "id": "", "text": t(words), "open": open, "ask": { "field": "description", "title": plain(t("_Description, for a picture Suno draws")), "ok": t("Change") }, "once": true })
    }));
    json!({ "event": "list", "title": tf("Cover picture of {0}", &[&clip.display_title()]), "rows": rows })
}

/// Suno's ids are letters, digits and dashes; anything else is left out of a file or folder name.
fn id_part(id: &str) -> String {
    id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect()
}

/// Writes a song's file whole, so a player already reading the old one isn't cut short, and a write cut off (the
/// app closed) never leaves half a song to play later.
fn write_song(dir: &Path, path: &Path, data: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    tinpan_core::files::write_whole(path, |file| file.write_all(data))
}

/// What a song's file is, for its name: iOS's player goes by it.
fn extension(data: &[u8]) -> &'static str {
    match tinpan_core::drm::detect_container(data) {
        "unknown" => "m4a",
        known => known,
    }
}

/// Where a song's file goes. What there is so far of a song Suno is still making has a name of its own, so it's
/// never taken for the finished song.
fn song_path(dir: &Path, clip: &SunoClip, data: &[u8]) -> PathBuf {
    let so_far = if clip.is_complete() { "" } else { "-unfinished" };
    dir.join(format!("{}{so_far}.{}", id_part(&clip.id), extension(data)))
}

/// The finished song's file, when it was fetched before and is still there.
fn fetched_song(dir: &Path, clip: &SunoClip) -> Option<PathBuf> {
    if !clip.is_complete() {
        return None;
    }
    let name = id_part(&clip.id);
    ["wav", "m4a", "mp3", "webm"].iter().map(|kind| dir.join(format!("{name}.{kind}"))).find(|path| path.metadata().is_ok_and(|m| m.len() > 0))
}

/// A desktop menu text as a phone shows it: without the access-key mark and the dots.
fn plain(text: String) -> String {
    text.replace('_', "").trim_end_matches("...").to_string()
}

/// The app's three menus, each in its own order: every entry's text and the request it sends; `ask` is a line to type
/// first, which goes in the request under `field`.
fn menu() -> Value {
    let entry = |label: &str, request: Value| json!({ "label": plain(t(label)), "request": request });
    let mut search = entry("_Search Suno...", json!({ "op": "search_suno" }));
    search["ask"] = json!({ "field": "term", "title": t("Search Suno"), "ok": t("Search") });
    let mut new_playlist = entry("_New playlist...", json!({ "op": "new_playlist" }));
    new_playlist["ask"] = json!({ "field": "name", "title": t("New playlist"), "ok": t("Make playlist") });
    let mut search_library = entry("Search your songs", json!({ "op": "library_search" }));
    search_library["ask"] = json!({ "field": "term", "title": t("Search your songs"), "ok": t("Search") });
    // `list`: the app sends the songs of the list showing with it; `marks`: its marked songs. "mark_all"
    // and "clear_marks" are the app's own, as the marks are.
    let with = |mut entry: Value, flag: &str| {
        entry[flag] = json!(true);
        entry
    };
    // A line to type first: what goes in the request's `field`, and the dialog's title and button.
    let asking = |mut entry: Value, field: &str, title: &str, ok: &str| {
        entry["ask"] = json!({ "field": field, "title": t(title), "ok": t(ok) });
        entry
    };
    let mut styles = entry("_Browse community styles...", json!({ "op": "search_styles" }));
    styles["ask"] = json!({ "field": "term", "title": t("Community styles"), "intro": t("Finds styles other people on Suno use, for a word such as rock or synthwave."), "label": plain(t("_Search for")), "ok": t("Search") });
    // On a downloaded song's file, chosen on the phone: downloads have left Tin Pan's folders.
    let watermark = |label: &str, op: &str| {
        let mut entry = entry(label, json!({ "op": op }));
        entry["pick"] = json!({ "field": "path", "mime": "audio/*", "name": "name" });
        entry
    };
    // The recording is chosen first, then the form names the voice, as with an upload.
    let mut voice = entry("Make a _voice from your singing...", json!({ "op": "voice_form" }));
    voice["pick"] = json!({ "field": "path", "mime": "audio/*" });
    let mut upload = entry("_Upload a song...", json!({ "op": "upload_form" }));
    upload["pick"] = json!({ "field": "path", "mime": "audio/*", "name": "name" });
    // Navigation, at the top left: your own songs and lists, Suno's, and finding something. The app puts Library first.
    let places = vec![
        search_library,
        entry("Library filters", json!({ "op": "filters_form" })),
        entry("Playlists", json!({ "op": "playlists" })),
        entry("Listen _history", json!({ "op": "history" })),
        entry("Songs in the _trash", json!({ "op": "trash_list" })),
        entry("Playl_ists in the trash", json!({ "op": "trashed_playlists" })),
        entry("_Trending", json!({ "op": "trending" })),
        entry("From people I _follow", json!({ "op": "following" })),
        entry("_Explore", json!({ "op": "explore" })),
        entry("_Contests", json!({ "op": "contests" })),
        entry("_Your hooks", json!({ "op": "hooks" })),
        entry("Hooks you li_ked", json!({ "op": "hooks", "liked": true })),
        search,
        asking(entry("Find a c_reator...", json!({ "op": "find_creator" })), "handle", "Find a creator", "Find"),
        asking(entry("Open a Suno _link...", json!({ "op": "open_link" })), "link", "Open a Suno link", "Open"),
        entry("_Notifications", json!({ "op": "notifications" })),
    ];
    // Make: the desktop's Create menu, then what's done to a song's file.
    let make = vec![
        entry("Create a song", json!({ "op": "create_form" })),
        upload,
        entry("Make spee_ch...", json!({ "op": "speech_form" })),
        entry("Ma_ke sounds...", json!({ "op": "sounds_form" })),
        entry("Lyrics mas_hup...", json!({ "op": "mashup_form" })),
        entry("_Personas", json!({ "op": "personas" })),
        voice,
        entry("Custom mo_dels", json!({ "op": "custom_models" })),
        styles,
        new_playlist,
        watermark("Clean up download (remove ha_ze)", "clean_picked"),
        watermark("_Check Suno watermark", "check_watermark"),
        watermark("_Strip Suno watermark", "strip_watermark"),
    ];
    // More options, in sections: Playback, the marked songs, the whole list, the account, Settings and Help. The app
    // adds Refresh and Sign out.
    let more = vec![
        entry("Playback", json!({ "op": "playback_menu" })),
    ];
    let marks = vec![
        entry("Mark the _whole list", json!({ "op": "mark_all" })),
        entry("Cl_ear marks", json!({ "op": "clear_marks" })),
        with(entry("Download marked songs", json!({ "op": "download_many", "marked": true })), "marks"),
        with(entry("Add marked songs to a playlist", json!({ "op": "playlist_marked" })), "marks"),
        with(entry("Edit the marked songs _together...", json!({ "op": "batch_edit_form" })), "marks"),
        with(entry("_Join the marked songs in Studio...", json!({ "op": "join_studio_form" })), "marks"),
        with(entry("Move marked songs to trash", json!({ "op": "trash_marked" })), "marks"),
    ];
    let whole_list = vec![
        with(entry("Download _all...", json!({ "op": "download_many" })), "list"),
        // `marks_or_list`: the marked songs, or the whole list when none are marked.
        with(entry("_Export catalog to CSV...", json!({ "op": "export" })), "marks_or_list"),
        with(entry("Export catalog to _JSON...", json!({ "op": "export", "json": true })), "marks_or_list"),
    ];
    let account = vec![
        entry("_Credits left", json!({ "op": "account", "say": "credits" })),
        entry("_Plan and downloads", json!({ "op": "account", "say": "plan" })),
        entry("My _taste", json!({ "op": "my_taste" })),
        entry("_Listen for credits...", json!({ "op": "listen_start" })),
        entry("Listen for credits _stats", json!({ "op": "listen_stats" })),
    ];
    let help = vec![
        // The app sends its settings with this one.
        entry("Settings", json!({ "op": "settings_form" })),
        // Said for the screen showing, as the desktop's F1; the app knows which screen that is.
        entry("_Help for here", json!({ "op": "help_here" })),
        entry("Tin Pan help", json!({ "op": "help" })),
        // Repeat and the history are the app's own, as what's said is.
        entry("_Repeat last message", json!({ "op": "repeat" })),
        entry("_Message history", json!({ "op": "message_history" })),
        entry("Report a _problem...", json!({ "op": "report_form", "kind": "bug" })),
        entry("Suggest a _feature...", json!({ "op": "report_form", "kind": "feature" })),
        entry("_Contact the author", json!({ "op": "contact" })),
        entry("_Donate", json!({ "op": "donate" })),
        entry("Check for _updates", json!({ "op": "check_updates" })),
        entry("_Licenses and notices", json!({ "op": "licenses" })),
        entry("About Tin Pa_n", json!({ "op": "about" })),
    ];
    let sections = [("places", places), ("make", make), ("more", more), ("more", marks), ("more", whole_list), ("more", account), ("more", help)];
    let mut entries = Vec::new();
    for (section, (group, of_section)) in sections.into_iter().enumerate() {
        for mut entry in of_section {
            entry["group"] = json!(group);
            entry["section"] = json!(section);
            entries.push(entry);
        }
    }
    Value::Array(entries)
}

/// The texts on the app's own controls, translated.
fn texts() -> Value {
    let mut texts = json!({
        "library": t("Library"),
        "no_songs": t("No songs."),
        "not_ready": t("That song isn't ready yet."),
        "end_of_library": t("End of library."),
        "sign_in": t("Sign in"),
        "sign_out": t("Sign out"),
        "sign_in_to_suno": t("Sign in to Suno"),
        "not_signed_in": t("Not signed in."),
        "refresh": plain(t("_Refresh")),
        "play": plain(t("_Play")),
        "pause": t("Pause"),
        "stop": t("Stop"),
        "previous": plain(t("Pre_vious song")),
        "next": plain(t("_Next song")),
        "back": plain(t("_Back 10 seconds")),
        "forward": plain(t("_Forward 10 seconds")),
        "playing": t("Playing."),
        "paused": t("Paused."),
        "stopped": t("Stopped."),
        "nothing_playing": t("Nothing playing."),
        // The app's menus and tabs.
        "navigation": t("Navigation"),
        "make": t("Make"),
        "close_tab": t("Close tab"),
        // The iPhone's third menu button; Android's is the phone's own.
        "more_options": t("More options"),
        // Help for here, one line for each kind of screen.
        "help_library": t("Library. Double-tap a song to play it; its actions are in your screen reader's actions menu. The buttons below play, pause, skip and seek. Navigation, at the top left, goes to other lists, Make makes songs, and More options has the rest."),
        "help_list": t("A list opened over your library. Double-tap a song to play it; its actions are in your screen reader's actions menu. Back closes the list."),
        "help_queue": t("Up next: the songs that play after this one. Double-tap one to play it now; Remove from Up next is in its actions. Back closes the list."),
        "help_tab": t("A form in a tab. Fill it in and send it; the tab stays open for another variation. The tabs are in the bar at the bottom, and Close tab is at the end of the form. Back goes to your list."),
        // Said after the playing song in a list, when Settings asks for it.
        "playing_row": t("playing"),
        "cancel": t("Cancel"),
        "close": t("Close"),
        "went_wrong": t("Something went wrong. Details are in the log."),
        // Marks are the app's own, so are their words.
        "mark": plain(t("Mark or _unmark")),
        "marked": t("marked"),
        "marked_now": t("Marked."),
        "unmarked_now": t("Not marked."),
        "count_marked": t("{0} marked."),
        "marks_cleared": t("Marks cleared."),
        "nothing_said": t("Nothing said yet."),
        "no_messages": t("No messages yet."),
        "history_title": t("Message history, newest first"),
    });
    // The player's own words: Up next, Resume, What's playing, live lyrics.
    if let (Some(all), Value::Object(player)) = (texts.as_object_mut(), playing::texts()) {
        all.extend(player);
    }
    // Here, not above: that list is as long as the json! macro allows.
    texts["sign_in_google"] = json!(t("Sign in with Google"));
    // The app keeps the AnyAudio key itself, so it's the one that says when it couldn't.
    texts["key_not_saved"] = json!(t("The key couldn't be saved. Details are in the log."));
    texts["still_copying"] = json!(t("The chosen file is still being copied. Try again in a moment."));
    // An iPhone has no Back button.
    if cfg!(target_os = "ios") {
        texts["help_list"] = json!(t("A list opened over your library. Double-tap a song to play it; its actions are in your screen reader's actions menu. Close, at the top left, closes the list."));
        texts["help_queue"] = json!(t("Up next: the songs that play after this one. Double-tap one to play it now; Remove from Up next is in its actions. Close, at the top left, closes the list."));
        texts["help_tab"] = json!(t("A form in a tab. Fill it in and send it; the tab stays open for another variation. The tabs are in the bar at the bottom, and Close tab is at the end of the form. Close, at the top left, goes to your list."));
    }
    texts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(request: Value) -> Value {
        serde_json::from_str(&super::request(&request.to_string())).unwrap()
    }

    fn rain() -> SunoClip {
        SunoClip::from_value(&json!({ "id": "abc", "title": "Rain", "status": "complete", "is_liked": true, "handle": "ana" })).unwrap()
    }

    fn state() -> State {
        let dir = std::env::temp_dir().join(format!("tinpan-mobile-test-{}", std::process::id()));
        State::new(dir.join("songs"), dir.join("downloads"))
    }

    fn ops(row: &Value) -> Vec<&str> {
        row["actions"].as_array().unwrap().iter().map(|a| a["request"]["op"].as_str().unwrap()).collect()
    }

    /// The whole way round: the request goes to the network thread, and its answer comes back as an event.
    #[test]
    fn the_library_before_signing_in_comes_back_as_a_failure_that_asks_for_a_sign_in() {
        assert_eq!(ask(json!({ "op": "library" })), json!({}));
        let failed = (0..20).find_map(|_| {
            let events: Vec<Value> = serde_json::from_str(&events(500)).unwrap();
            events.into_iter().find(|e| e["event"] == "failed")
        });
        let failed = failed.expect("the network thread answered");
        assert!(!failed["error"].as_str().unwrap().is_empty());
        assert_eq!(failed["sign_in_needed"], true);
    }

    #[test]
    fn a_song_still_being_made_isnt_downloaded() {
        let clip = json!({ "id": "new", "title": "Rain", "status": "streaming" });
        let why = from_song::finished(&SunoClip::from_value(&clip).unwrap()).unwrap_err().to_string();
        for op in ["download", "download_suno"] {
            for format in ["mp3", "wav", "mp4"] {
                assert_eq!(ask(json!({ "op": op, "format": format, "clip": clip }))["error"], why, "{op} {format}");
            }
        }
    }

    #[test]
    fn a_list_names_the_request_it_answers_whatever_was_asked_since() {
        let mut asked = Asked::default();
        let trending = asked.keep(&json!({ "op": "trending" }));
        let following = asked.keep(&json!({ "op": "following" }));
        assert_eq!(asked.keep(&json!({ "op": "sign_in", "cookies": [] })), 0, "a sign-in isn't kept");
        assert_eq!(asked.keep(&json!({ "op": "any_audio_key", "key": "k" })), 0, "nor is a key");
        assert_eq!(asked.keep(&json!({ "op": "voice_singing", "values": { "name": "Me" } })), 0, "a form's request isn't one to send again");
        let named = |asked: &Asked, number: u64, mut event: Value| {
            asked.name(number, &mut event);
            event["request"].clone()
        };
        assert_eq!(named(&asked, trending, json!({ "event": "list" })), json!({ "op": "trending" }));
        assert_eq!(named(&asked, following, json!({ "event": "list" })), json!({ "op": "following" }));
        assert_eq!(named(&asked, 0, json!({ "event": "list" })), Value::Null);
        assert_eq!(named(&asked, trending, json!({ "event": "say" })), Value::Null);
        assert_eq!(named(&asked, trending, json!({ "event": "list", "refresh": true })), Value::Null, "the list it goes in place of has its own");
        for _ in 0..Asked::KEPT {
            asked.keep(&json!({ "op": "library" }));
        }
        assert_eq!(asked.requests.len(), Asked::KEPT);
    }

    #[test]
    fn your_own_songs_are_known_by_their_handle_in_other_lists() {
        let mut state = state();
        assert!(!state.owns(&SunoClip::default()), "no handle is nobody's");
        let bob = SunoClip { handle: Some("bob".into()), ..rain() };
        state.learn_handle(&[rain(), bob.clone()]);
        assert!(!state.owns(&rain()), "two people's songs say nothing");
        state.library.show.insert("liked".into(), "True".into());
        state.learn_handle(&[bob.clone(), bob.clone()]);
        assert!(!state.owns(&bob), "songs you liked can be someone else's");
        state.library.show.clear();
        let shown = std::mem::replace(&mut state.library.disliked, "True".into());
        state.learn_handle(&[bob.clone(), bob.clone()]);
        assert!(!state.owns(&bob), "and so can songs you disliked");
        state.library.disliked = shown;
        state.learn_handle(&[rain(), rain()]);
        let mine = |clip: SunoClip, state: &State| list("Found".into(), &[clip], state)["rows"][0]["mine"].clone();
        assert_eq!((mine(rain(), &state), mine(bob, &state)), (json!(true), json!(false)));
    }

    #[test]
    fn a_bad_or_unknown_request_is_an_error_not_a_crash() {
        assert!(super::request("not json").contains("error"));
        assert!(ask(json!({ "op": "nothing" }))["error"].is_string());
        assert!(ask(json!({ "op": "nothing", "clip": rain() }))["error"].is_string());
        assert!(ask(json!({ "op": "react" }))["error"].is_string());
        assert!(ask(json!({ "op": "play" }))["error"].is_string());
        // A line for the log is taken as it is, before anything else has started too.
        assert_eq!(ask(json!({ "op": "log", "line": "a file {0} wasn't copied: 100%" })), json!({}));
    }

    #[test]
    fn a_song_row_carries_its_spoken_text_and_itself() {
        let row = song(&rain(), true);
        assert!(row["text"].as_str().unwrap().starts_with("Rain"));
        assert_eq!(row["can_play"], true);
        assert_eq!(SunoClip::from_value(&row["clip"]).unwrap(), rain());
    }

    #[test]
    fn only_your_own_songs_can_be_trashed_or_made_public() {
        let mine = song(&rain(), true);
        assert!(ops(&mine).contains(&"trash") && ops(&mine).contains(&"public"));
        assert!(!ops(&mine).contains(&"creator"));
        let trash = mine["actions"].as_array().unwrap().iter().find(|a| a["request"]["op"] == "trash").unwrap();
        assert!(trash["confirm"]["text"].as_str().unwrap().contains("Rain"), "trashing asks first");
        let theirs = song(&rain(), false);
        assert!(!ops(&theirs).contains(&"trash") && !ops(&theirs).contains(&"public"));
        assert!(ops(&theirs).contains(&"related") && ops(&theirs).contains(&"not_interested"));
        assert!(!ops(&theirs).contains(&"remix_allowed"), "only the maker decides who remixes");
        assert!(mine["actions"].as_array().unwrap().iter().all(|a| !a["label"].as_str().unwrap().contains('_')));
        // Every action fits a screen reader's actions menu (24 there), whatever the song.
        let video = SunoClip::from_value(&json!({ "id": "v", "title": "V", "status": "complete", "video_url": "https://x/v.mp4" })).unwrap();
        assert!(ops(&song(&video, true)).len() <= 24, "{}", ops(&song(&video, true)).len());
    }

    #[test]
    fn a_song_file_name_keeps_only_what_an_id_holds() {
        let clip = SunoClip { id: "3f2a-9b/../x".into(), status: Some("complete".into()), ..SunoClip::default() };
        assert_eq!(song_path(Path::new("songs"), &clip, &[1]), Path::new("songs").join("3f2a-9bx.m4a"));
        assert_eq!(song_path(Path::new("songs"), &clip, b"RIFF\0\0\0\0WAVEfmt "), Path::new("songs").join("3f2a-9bx.wav"), "named for what it is");
    }

    #[test]
    fn what_there_is_of_an_unfinished_song_is_never_played_as_the_finished_one() {
        let mut state = state();
        state.song_dir = std::env::temp_dir().join(format!("tinpan-mobile-unfinished-{}", std::process::id()));
        let being_made = SunoClip { status: Some("streaming".into()), ..rain() };
        let playing = event(Response::Song { clip: Box::new(being_made.clone()), data: vec![1], ahead: false }, &mut state).unwrap();
        assert_eq!(playing["event"], "song", "it plays");
        assert!(fetched_song(&state.song_dir, &being_made).is_none(), "and is fetched again next time");
        assert!(fetched_song(&state.song_dir, &rain()).is_none(), "nor is it the finished song");
        event(Response::Song { clip: Box::new(rain()), data: vec![1, 2], ahead: false }, &mut state).unwrap();
        assert_eq!(std::fs::read(fetched_song(&state.song_dir, &rain()).unwrap()).unwrap(), [1, 2]);
        let _ = std::fs::remove_dir_all(state.song_dir);
    }

    #[test]
    fn a_fetched_song_is_written_where_the_app_plays_it_from() {
        let mut state = state();
        state.song_dir = std::env::temp_dir().join(format!("tinpan-mobile-fetched-{}", std::process::id()));
        let event = event(Response::Song { clip: Box::new(rain()), data: vec![1, 2, 3], ahead: false }, &mut state).unwrap();
        assert_eq!(event["event"], "song");
        assert_eq!(event["id"], "abc");
        assert_eq!(std::fs::read(event["path"].as_str().unwrap()).unwrap(), [1, 2, 3]);
        let _ = std::fs::remove_dir_all(state.song_dir);
    }

    #[test]
    fn a_reaction_changes_the_song_it_was_asked_for() {
        let mut state = state();
        state.changing.insert("abc".into(), rain());
        let row = song(&rain(), true);
        let event = event(Response::Reacted { clip_id: "abc".into(), state: None, asked: None }, &mut state).unwrap();
        assert_eq!((&event["event"], &event["id"]), (&json!("row"), &json!("abc")));
        assert!(!event["said"].as_str().unwrap().is_empty());
        // The app has its row drawn again with what changed.
        let ask_row = |row: &Value, event: &Value| ask(json!({ "op": "row", "row": row, "change": event["change"] }));
        let row = ask_row(&row, &event);
        assert_eq!(row["actions"][0]["request"], json!({ "op": "react", "reaction": "LIKE" }), "the like is gone, so it's offered again");
        assert_eq!(row["mine"], true);
        // A second change to the same song, sent before the first came back, finds it too.
        let public = super::event(Response::Changed { clip_id: "abc".into(), change: Change::Public(true) }, &mut state).unwrap();
        let row = ask_row(&row, &public);
        assert_eq!(row["clip"]["is_public"], true);
        assert_eq!(row["actions"][0]["request"], json!({ "op": "react", "reaction": "LIKE" }), "and keeps the first change");
        // One nobody here asked for says nothing.
        assert!(super::event(Response::Reacted { clip_id: "other".into(), state: None, asked: None }, &mut state).is_none());
    }

    #[test]
    fn a_trashed_song_leaves_the_lists_and_is_named() {
        let mut state = state();
        state.changing.insert("abc".into(), rain());
        state.playlist_songs.insert("p1".into(), vec![rain()]);
        let event = event(Response::Trashed { clip_ids: vec!["abc".into()], trashed: true }, &mut state).unwrap();
        assert_eq!((&event["event"], &event["gone"]), (&json!("removed"), &json!(true)), "one that's playing stops");
        assert_eq!(event["ids"], json!(["abc"]));
        assert!(event["said"].as_str().unwrap().contains("Rain"));
        assert!(state.playlist_songs["p1"].is_empty(), "a playlist drawn again doesn't bring it back");
        // Restored or deleted for good, it leaves the trash's list the same way, with its own sentence.
        state.changing.insert("abc".into(), rain());
        let restored = super::event(Response::Trashed { clip_ids: vec!["abc".into()], trashed: false }, &mut state).unwrap();
        assert!(restored["event"] == "removed" && restored["said"] != event["said"] && restored["said"].as_str().unwrap().contains("Rain"));
        assert_eq!(restored["gone"], false, "one that's playing plays on");
        state.changing.insert("abc".into(), rain());
        let deleted = super::event(Response::DeletedForever { clip_ids: vec!["abc".into()] }, &mut state).unwrap();
        assert!(deleted["event"] == "removed" && deleted["gone"] == true && deleted["said"].as_str().unwrap().contains("Rain"));
    }

    #[test]
    fn a_song_fetched_ahead_is_written_and_nothing_is_said() {
        let mut state = state();
        // A folder of its own: the test beside it removes the shared one when it's done.
        state.song_dir = std::env::temp_dir().join(format!("tinpan-mobile-ahead-{}", std::process::id()));
        assert!(event(Response::Song { clip: Box::new(rain()), data: vec![4, 5], ahead: true }, &mut state).is_none());
        assert_eq!(std::fs::read(fetched_song(&state.song_dir, &rain()).unwrap()).unwrap(), [4, 5]);
        let playing = event(Response::Song { clip: Box::new(rain()), data: vec![4, 5], ahead: false }, &mut state).unwrap();
        assert_eq!((&playing["title"], &playing["artist"]), (&json!("Rain"), &json!("ana")));
        let _ = std::fs::remove_dir_all(state.song_dir);
    }

    #[test]
    fn lists_pages_and_links_come_back_as_what_the_app_shows() {
        let mut state = state();
        let found = event(Response::ResultList { title: "Found".into(), songs: vec![rain()], with_creator: true, creator: None }, &mut state).unwrap();
        assert_eq!((&found["event"], &found["title"], &found["rows"][0]["mine"]), (&json!("list"), &json!("Found"), &json!(false)));
        assert_eq!(event(Response::Trending { songs: Vec::new(), announce: true }, &mut state).unwrap()["event"], "say");
        let lyrics = event(Response::Lyrics { clip: Box::new(rain()), text: "La la".into() }, &mut state).unwrap();
        assert_eq!((&lyrics["event"], &lyrics["text"]), (&json!("page"), &json!("La la")));
        assert_eq!(event(Response::Lyrics { clip: Box::new(rain()), text: " ".into() }, &mut state).unwrap()["event"], "say");
        let link = event(Response::ShareLink("https://suno.com/s/x".into()), &mut state).unwrap();
        assert_eq!((&link["event"], &link["text"]), (&json!("copy"), &json!("https://suno.com/s/x")));
    }

    #[test]
    fn a_new_cover_picture_comes_from_the_phone_from_a_description_or_from_suno() {
        let list = cover_sources(&rain());
        let rows = list["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 6);
        assert_eq!((&rows[3]["open"]["model"], &rows[3]["ask"]["field"]), (&json!("image-1"), &json!("description")));
        assert_eq!((&rows[0]["pick"]["field"], &rows[1]["ask"]["field"]), (&json!("path"), &json!("description")));
        assert!(rows.iter().all(|row| row["open"]["clip"]["id"] == "abc" && row["once"] == true));
        assert!(ask(json!({ "op": "song_cover", "source": "drawn", "description": " ", "clip": rain() }))["error"].is_string());
        assert_eq!(ask(json!({ "op": "song_cover", "source": "file", "path": "no such file", "clip": rain() })), json!({}), "a picture that wasn't chosen sends nothing");
        let mut state = state();
        let covered = event(Response::SongCovered { clip_id: "abc".into(), url: Some("https://cdn/x.jpg".into()), said: "Done.".into() }, &mut state).unwrap();
        assert_eq!(covered["event"], "row");
        let old = SunoClip { image_url: Some("https://cdn/old.jpg".into()), image_large_url: Some("https://cdn/old_large.jpg".into()), ..rain() };
        let row = rows::redrawn(&song(&old, true), &covered["change"]).unwrap();
        assert_eq!((&row["clip"]["image_url"], &row["clip"]["image_large_url"]), (&json!("https://cdn/x.jpg"), &Value::Null), "the old cover's large picture goes");
    }

    #[test]
    fn a_song_asked_to_play_while_it_is_fetched_ahead_plays_when_that_is_in() {
        let mut state = state();
        state.song_dir = std::env::temp_dir().join(format!("tinpan-mobile-waiting-{}", std::process::id()));
        state.fetching_ahead.insert("abc".into());
        state.play_when_fetched = Some(rain());
        let played = event(Response::Song { clip: Box::new(rain()), data: vec![7], ahead: true }, &mut state).unwrap();
        assert_eq!((&played["event"], &played["id"]), (&json!("song"), &json!("abc")));
        assert!(state.fetching_ahead.is_empty() && state.play_when_fetched.is_none());
        assert_eq!(std::fs::read_dir(&state.song_dir).unwrap().count(), 1, "the song alone: nothing of the writing is left beside it");
        // Fetching ahead failed: the waiting play asks for the song itself.
        state.fetching_ahead.insert("abc".into());
        state.play_when_fetched = Some(rain());
        assert!(event(Response::AheadFailed { clip: Box::new(rain()) }, &mut state).is_none());
        assert!(matches!(state.then.pop(), Some(Command::FetchSong { ahead: false, .. })));
        let _ = std::fs::remove_dir_all(state.song_dir);
    }

    #[test]
    fn a_failure_says_whether_a_new_sign_in_is_needed() {
        let event = event(Response::Failed(Error::api("No.")), &mut state()).unwrap();
        assert_eq!(event, json!({ "event": "failed", "error": "No.", "sign_in_needed": false }));
    }
}
