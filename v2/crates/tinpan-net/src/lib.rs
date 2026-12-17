//! Tin Pan's network thread. The window sends it work; it does the work with the blocking Suno client
//! and sends back what happened, then wakes the window to read it. The window never waits on Suno.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::path::PathBuf;
use std::thread;

use tinpan_core::api::{LibraryQuery, SunoApi};
use tinpan_core::clip::SunoClip;
use tinpan_core::config::CleanupConfig;
use tinpan_core::create::{GenerateRequest, LyricsDraft, Persona, RemasterRequest};
use tinpan_core::discover::{Comment, Contest, ExploreShelf, Notification};
use tinpan_core::i18n::{plural, t, tf};
use tinpan_core::json::FeedPage;
use tinpan_core::playlist::Playlist;
use tinpan_core::{Error, clerk};
use std::cell::Cell;

mod download;
mod upload;
pub mod song_source;
pub mod to_m4a;

/// What a voice persona will be called and say about itself, kept while Suno checks the voice.
#[derive(Debug, Clone)]
pub struct VoiceDetails {
    pub name: String,
    pub description: String,
    pub styles: String,
}

use download::{after_download, clean, download, download_all};
use upload::{rendered_clip, upload_song};

/// One song's batch edit: its id, new title, new styles and public or not (None leaves each as it is).
pub type MetadataUpdate = (String, Option<String>, Option<String>, Option<bool>);

pub enum Command {
    /// Signs in with cookies: saved ones, or `fresh` ones from the sign-in window.
    SignIn { cookies: String, device_id: String, fresh: bool },
    SignOut,
    /// The first library page (no cursor) or the next one.
    LoadLibrary { query: LibraryQuery, more: bool },
    /// A page of the library for a list of its own (a search, the trash), told apart from the library's
    /// own pages by `tag`.
    ListPage { query: LibraryQuery, tag: String },
    /// The song's file, decrypted, for playing it, or `ahead` of time so it starts at once later.
    FetchSong { clip: Box<SunoClip>, ahead: bool },
    /// Like ("LIKE"), dislike ("DISLIKE") or clear (None).
    React { clip_id: String, reaction: Option<&'static str> },
    /// Into Suno's trash, or out of it.
    Trash { clip_ids: Vec<String>, trashed: bool },
    /// Songs already in the trash, deleted for good.
    DeleteForever { clip_ids: Vec<String> },
    /// The song's words: its stored lyrics, or its timed words for songs Suno wrote the words for.
    Lyrics { clip: Box<SunoClip> },
    /// Your workspaces: for the filters, which open with them, or quietly for the making forms' Workspace choice.
    Workspaces { for_filters: bool },
    ShareLink { clip_id: String },
    Change { clip_id: String, change: Change },
    /// Saves a song: the free file for "mp3" (whatever type it is), Suno's WAV, or the video; then the
    /// extras, and a clean-up when `clean` has its options.
    Download { clip: Box<SunoClip>, format: String, path: PathBuf, extras: Extras, clean: Option<CleanupConfig> },
    /// Suno's own download, which spends one of the plan's downloads unless the song was downloaded before
    /// (or the account is a Suno Studio one, which has its own route).
    DownloadThroughSuno { clip: Box<SunoClip>, format: String, path: PathBuf, extras: Extras, studio: bool, clean: Option<CleanupConfig> },
    /// Cleans up a song already downloaded.
    Clean { title: String, path: PathBuf, options: CleanupConfig },
    /// Every song given, to its path, through the free route only (the caller left out those already there).
    DownloadAll { songs: Vec<(SunoClip, PathBuf)>, format: String, dir: PathBuf, extras: Extras, clean: Option<CleanupConfig> },
    /// The plan, credits and downloads; `say` is what to say once they're in (F2, Shift+F2), if anything.
    Account { say: Option<AccountText> },
    /// Your playlists, and a playlist's songs.
    Playlists,
    PlaylistSongs { playlist_id: String, announce: bool },
    Trending { announce: bool },
    /// The Library's fixed lists after your songs: the songs you liked, and the ones you played on Suno.
    LikedSongs { announce: bool },
    RecentSongs { announce: bool },
    NewPlaylist { name: String },
    RenamePlaylist { playlist_id: String, name: String, description: String },
    TrashPlaylist { playlist_id: String, name: String },
    /// Into the playlist given, or a new one with `new_name`.
    AddToPlaylist { playlist: Option<Playlist>, new_name: String, clip_ids: Vec<String> },
    RemoveFromPlaylist { playlist_id: String, clip_ids: Vec<String> },
    MovePlaylistSong { playlist_id: String, clip_id: String, from: usize, to: usize },
    Following { announce: bool },
    Explore { announce: bool },
    Contests { announce: bool },
    /// The lists opened from a song, and a creator's songs.
    Similar { clip: Box<SunoClip> },
    Remixes { clip: Box<SunoClip> },
    Original { clip: Box<SunoClip> },
    Creator { handle: String },
    OpenLink { link: tinpan_core::link::SongLink },
    SearchSuno { term: String },
    ListenStart,
    ListenSaveProfile { profile: Box<tinpan_core::listen::Profile> },
    ListenSend { task_id: String, answers: std::collections::BTreeMap<String, serde_json::Value>, listened: std::collections::BTreeMap<String, u32>, check: Option<String> },
    ListenSkip { task_id: String, listened: std::collections::BTreeMap<String, u32> },
    ListenRelease,
    VoiceSinging { path: PathBuf, seconds: f64, details: Box<VoiceDetails>, language: String },
    VoiceCheck { singing: Box<tinpan_core::voice::Singing>, phrase: Box<tinpan_core::voice::Phrase>, path: PathBuf, details: Box<VoiceDetails>, attempt: u8 },
    Autoplay { seed_id: String },
    Comments { clip: Box<SunoClip> },
    PostComment { clip_id: String, text: String },
    Personas,
    /// Starts songs; first asks whether Suno wants a captcha, unless the request already carries its token.
    /// `job` is a song made from another (extend, cover), which says it started differently.
    Generate { request: Box<GenerateRequest>, model_takes_voice: Option<bool>, job: bool },
    /// Sends a MIDI file to Suno, then makes the song with it (Create, Melody from a MIDI file).
    /// A song's family tree; `known` are the songs loaded, to find the ones made from it.
    Family { clip: Box<SunoClip>, known: Vec<SunoClip> },
    /// Places songs one after another in a Suno Studio project and exports them as one song.
    JoinInStudio { title: String, parts: Vec<(String, f64)> },
    /// Suno's summary of your taste (My taste).
    MyTaste,
    GenerateWithMidi { request: Box<GenerateRequest>, midi: std::path::PathBuf, model_takes_voice: Option<bool> },
    /// `workspace_id`: the workspace the remaster goes in; None for My Workspace.
    Remaster { request: Box<RemasterRequest>, workspace_id: Option<String> },
    /// A song's words for the Cover form: stored, or its timed lyrics.
    CoverLyrics { clip: Box<SunoClip> },
    Notifications { say: bool },
    MarkNotificationsRead,
    /// Makes a new song from a finished one.
    Edit { clip_id: String, job: EditJob },
    /// Starts the song's video and follows it until it's ready (up to 10 minutes).
    MakeVideo { clip: Box<SunoClip> },
    MakePersona { clip_id: String, name: String, description: String, public: bool },
    /// The latest release on GitHub against this version; `manual` from Help, Check for updates.
    CheckForUpdates { manual: bool },
    /// Ernesto's message about Tin Pan (update::MESSAGE_URL), fetched once at start.
    CheckMessage,
    SendReport { report: Box<tinpan_core::report::Report> },
    ExistingStems { clip: Box<SunoClip> },
    Credits { clip: Box<SunoClip> },
    CreditedSong { clip_id: String, title: String },
    CreatorPlaylists { handle: String },
    /// Someone else's playlist: its songs, a like, or saving it to your library.
    OtherPlaylist { id: String, name: String, change: PlaylistChange },
    ShowRemixes { clip_id: String, show: bool },
    SongCover { clip_id: String, title: String, source: CoverSource },
    PlaylistCover { id: String, name: String, path: PathBuf },
    MakeAlbum { playlist_id: String, name: String, description: String, kind: String, publish: bool },
    PersonaList { list: tinpan_core::personas::PersonaList },
    PersonaSongs { id: String, name: String },
    PersonaSource { clip_id: String, name: String },
    LovePersona { id: String, name: String },
    /// `said` is what to say once it's done.
    EditPersona { id: String, name: String, description: String, public: bool, said: String },
    TrashPersona { id: String, undo: bool, said: String },
    PendingModels,
    ModelBases,
    RenameModel { id: String, name: String, said: String },
    ArchiveModel { id: String, said: String },
    /// Trains a custom model on the finished songs of yours in the playlist.
    TrainModel { playlist_id: String, name: String, base: Option<String> },
    Mashup { first: String, second: String },
    /// The playing song's timed lyrics, for reading them as they're sung.
    TimedLyrics { clip_id: String },
    /// `limits` are the plan's, checked again after a file is converted.
    UploadSong { path: PathBuf, title: String, lyrics: String, limits: Option<tinpan_core::billing::UploadLimits>, premier: bool },
    /// The saved song for Resume, when it isn't in a list here.
    ResumeSong { clip_id: String },
    /// Downloads the update and checks its signature.
    DownloadUpdate { update: Box<tinpan_core::update::UpdateInfo> },
    WriteLyrics { topic: String },
    /// How songs Suno is making are doing.
    CheckSongs { ids: Vec<String> },
    /// `to_form`: for the open Extend or Cover form, not the Create window.
    BoostStyle { style: String, lyrics: Option<String>, instrumental: bool, to_form: bool },
    StyleIdeas { to_form: bool },
    Cowrite { lyrics: String, instruction: String, title: String, style: String, to_form: bool },
    LyricsDrafts,
    DraftText { draft: LyricsDraft },
    NewDraft { title: String, lyrics: String },
    SaveDraft { draft: LyricsDraft, lyrics: String },
    RenameDraft { draft: LyricsDraft, title: String },
    DeleteDraft { draft: LyricsDraft },
    /// Detects BPM from downbeats analysis
    DetectBpm { clip_id: String, title: String },
    /// Checks C2PA credentials on a file
    CheckWatermark { path: PathBuf },
    /// Losslessly strips C2PA credentials from a file
    StripWatermark { title: String, path: PathBuf },
    /// Searches top community tags
    SearchStyles { term: String },
    /// Batch edits metadata on marked songs: (id, title, tags, public)
    BatchEditMetadata { updates: Vec<MetadataUpdate> },
    /// Songs you played on Suno.
    ListenHistory,
    /// Your Hooks, or the Hooks you liked.
    Hooks { liked: bool },
    TrashedPlaylists,
    RestorePlaylist { playlist_id: String, name: String },
    ListenStats,
}

/// What to do with someone else's playlist.
pub enum PlaylistChange {
    Songs,
    Like(bool),
    Save(bool),
}

/// Where a song's new cover comes from.
pub enum CoverSource {
    File(PathBuf),
    Drawn(String),
    /// Suno's newer pictures: the description and the quality's model (tinpan_core::pictures::QUALITIES).
    Visual { prompt: String, model: String },
    SunosOwn,
}

/// The edits Suno makes into a new song.
pub enum EditJob {
    Speed { multiplier: f64, keep_pitch: bool, title: String },
    Reverse { title: String },
    Crop { start: f64, end: f64, remove: bool, title: String },
    Fade { fade_in: Option<f64>, fade_out: Option<f64>, title: String },
    WholeSong,
    Stems,
}

#[derive(Clone, Copy)]
pub enum AccountText {
    Credits,
    Plan,
}

/// The files chosen in Settings to sit next to each download.
#[derive(Clone, Copy)]
pub struct Extras {
    pub lyrics: bool,
    pub timed_lyrics: bool,
    pub details: bool,
    pub cover: bool,
}

/// Something about a song that Suno changes and Tin Pan then shows.
#[derive(Clone)]
pub enum Change {
    /// The new title and lyrics, each only when it changed.
    Details { title: Option<String>, lyrics: Option<String> },
    Public(bool),
    RemixAllowed(bool),
    NotInterested(bool),
}

pub enum Response {
    /// `fresh` cookies worked and should be saved.
    SignedIn { user_name: String, fresh: Option<String> },
    SignInFailed { error: Error, fresh: bool },
    Library { page: FeedPage, more: bool },
    ListPage { page: Result<FeedPage, Error>, tag: String },
    Song { clip: Box<SunoClip>, data: Vec<u8>, ahead: bool },
    /// The song asked for couldn't be fetched to play here.
    SongFailed { clip: Box<SunoClip>, error: Error },
    /// A song fetched ahead that couldn't be; only the log hears about it.
    AheadFailed { clip_id: String },
    /// Suno's reaction now: "L", "D" or none.
    Reacted { clip_id: String, state: Option<String>, asked: Option<&'static str> },
    Trashed { clip_ids: Vec<String>, trashed: bool },
    DeletedForever { clip_ids: Vec<String> },
    Lyrics { clip: Box<SunoClip>, text: String },
    /// Empty when they didn't load; the filters still open, as in Tin Pan 1.
    Workspaces { list: Vec<tinpan_core::api::Workspace>, for_filters: bool },
    Changed { clip_id: String, change: Change },
    ShareLink(String),
    Downloaded { clip: Box<SunoClip>, through_suno: bool },
    /// A clean-up finished: the cleaned file, or why it didn't work.
    /// `path` is the file that was cleaned up, which says which clean-up this is when several run at once.
    Cleaned { title: String, path: PathBuf, result: Result<PathBuf, Error> },
    /// Something to say while a long job runs (Download all's halfway point), and when it ends.
    Progress(String),
    /// The plan as it is now, or the reason it didn't load.
    Account { info: Result<Box<tinpan_core::billing::BillingInfo>, Error>, personalization: Option<bool>, say: Option<AccountText> },
    /// The free route didn't work; `offer` says whether Suno's own download may (a refused file, not a
    /// sign-in or disk problem, which would fail that way too).
    DownloadFailed { clip: Box<SunoClip>, format: String, path: PathBuf, error: Error, offer: bool, clean: Option<CleanupConfig> },
    /// Clerk rotated the sign-in cookies; save these.
    CookiesRotated(String),
    Playlists(Vec<Playlist>),
    PlaylistSongs { playlist_id: String, songs: Vec<SunoClip>, announce: bool },
    Trending { songs: Vec<SunoClip>, announce: bool },
    /// The liked songs, or with `recent` the listen history, for the Library's list of that name.
    LibraryList { recent: bool, songs: Vec<SunoClip>, announce: bool },
    PlaylistMade(Playlist),
    PlaylistRenamed,
    PlaylistTrashed { playlist_id: String, name: String },
    TrashedPlaylists(Vec<Playlist>),
    PlaylistRestored { name: String },
    ListenStats(Box<tinpan_core::listen::Stats>),
    AddedToPlaylist { playlist: Playlist, clip_ids: Vec<String> },
    RemovedFromPlaylist { playlist_id: String, clip_ids: Vec<String> },
    /// Suno took a move the list had made already.
    MovedInPlaylist,
    Following { songs: Vec<SunoClip>, announce: bool },
    Explore { shelves: Vec<ExploreShelf>, announce: bool },
    Contests { contests: Vec<Contest>, songs: Vec<SunoClip>, announce: bool },
    Autoplay(Result<Vec<SunoClip>, tinpan_core::Error>),
    ListenProfile(Option<Box<tinpan_core::listen::Profile>>),
    ListenTask { task: Box<tinpan_core::listen::Task>, songs: Vec<Vec<u8>>, check_due: bool },
    ListenCheck { task_id: String, answers: std::collections::BTreeMap<String, serde_json::Value>, listened: std::collections::BTreeMap<String, u32> },
    VoicePhrase { singing: Box<tinpan_core::voice::Singing>, phrase: Box<tinpan_core::voice::Phrase>, details: Box<VoiceDetails>, attempt: u8 },
    /// A list to open in the Discover tab; a creator's songs bring who they are.
    ResultList { title: String, songs: Vec<SunoClip>, with_creator: bool, creator: Option<Box<tinpan_core::discover::CreatorPage>> },
    Credits { clip: Box<SunoClip>, sources: Vec<tinpan_core::discover::CreditedSong>, count: Option<i64>, capped: bool },
    CreatorPlaylists(Box<tinpan_core::discover::CreatorPage>),
    ShowRemixes { clip_id: String, show: bool },
    SongCovered { clip_id: String, url: Option<String>, said: String },
    Comments { clip: Box<SunoClip>, comments: Vec<Comment> },
    /// Something to say, such as why a list has nothing to open.
    Say(String),
    Personas(Vec<Persona>),
    CaptchaNeeded { request: Box<GenerateRequest>, provider: i32, model_takes_voice: Option<bool>, job: bool },
    SongsStarted { clips: Vec<SunoClip>, job: bool },
    CoverLyrics { clip: Box<SunoClip>, lyrics: String },
    BpmDetected { title: String, bpm: Option<u32> },
    WatermarkChecked { verdict: Result<tinpan_core::c2pa::WatermarkVerdict, Error> },
    WatermarkStripped { title: String, removed: bool },
    CommunityStyles { term: String, styles: Vec<String> },
    BatchMetadataEdited { updated: usize },
    Notifications { list: Vec<Notification>, say: bool },
    NotificationsRead,
    VideoReady { clip_id: String, url: String },
    UpdateChecked { result: Result<Option<tinpan_core::update::UpdateInfo>, String>, manual: bool },
    MessageChecked(Result<Option<(i64, String)>, String>),
    ReportSent { kind: &'static str, number: i64 },
    TimedLyrics { clip_id: String, words: Vec<tinpan_core::lyrics::AlignedWord> },
    PersonaList { list: tinpan_core::personas::PersonaList, personas: Vec<tinpan_core::personas::PersonaDetails> },
    PendingModels(Vec<tinpan_core::personas::PendingModel>),
    ModelBases(Vec<tinpan_core::personas::ModelBase>),
    TooFewSongs(usize),
    Mashup(String),
    Uploaded { clip: Box<SunoClip>, title: String },
    /// Something to say whatever the speech level, such as why a report wasn't sent.
    SayError(String),
    ResumeSong(Box<SunoClip>),
    /// The verified file and its version, or what to say.
    UpdateDownloaded(Result<(PathBuf, String), String>),
    LyricsWritten { title: Option<String>, text: String },
    Family { clip: Box<SunoClip>, family: tinpan_core::family::Family },
    /// Suno's summary of your taste; None when it has none yet.
    MyTaste(Option<String>),
    SongsChecked(Result<Vec<SunoClip>, Error>),
    StyleBoosted { style: String, to_form: bool },
    StyleIdeas { ideas: Vec<String>, to_form: bool },
    Cowritten { text: String, to_form: bool },
    LyricsDrafts(Vec<LyricsDraft>),
    DraftText { draft: LyricsDraft, text: Option<String> },
    Failed(Error),
}

pub struct Network {
    commands: Sender<Command>,
    responses: Receiver<(u64, Response)>,
    generation: Cell<u64>,
}

/// Where the network thread and its long jobs put what happened.
#[derive(Clone)]
struct Outbox {
    responses: Sender<(u64, Response)>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Outbox {
    fn send(&self, generation: u64, response: Response) {
        if self.responses.send((generation, response)).is_ok() {
            (self.wake)();
        }
    }
}

/// Long jobs (song fetches, downloads, clean-ups, creating) running on their own threads right now.
static LONG_JOBS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Counts one long job for as long as it lives, even if it panics.
struct LongJob;

impl LongJob {
    fn start() -> Self {
        LONG_JOBS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self
    }
}

impl Drop for LongJob {
    fn drop(&mut self) {
        LONG_JOBS.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Whether a song is being fetched, a download or clean-up is running, or anything else long is under way.
pub fn long_jobs_running() -> bool {
    LONG_JOBS.load(std::sync::atomic::Ordering::Relaxed) > 0
}

impl Network {
    pub fn start() -> Self {
        Self::start_with(|| {})
    }

    /// As `start`, and calls `wake` after each response is ready to read. The phone apps wait on it; the
    /// desktop window looks for responses on its own.
    pub fn start_with(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (commands, inbox) = mpsc::channel::<Command>();
        let (outbox, responses) = mpsc::channel();
        let outbox = Outbox { responses: outbox, wake: Arc::new(wake) };
        let mut generation = 0u64;
        thread::spawn(move || {
            let client = clerk::http_client();
            let mut api = Arc::new(SunoApi::new(client.clone()));
            for command in inbox {
                if matches!(command, Command::SignOut) {
                    generation += 1;
                    api.sign_out();
                    api = Arc::new(SunoApi::new(client.clone()));
                    continue;
                }
                // The message check gets a thread of its own too, but doesn't count as something loading.
                if matches!(command, Command::CheckMessage) {
                    let (api, outbox) = (api.clone(), outbox.clone());
                    thread::spawn(move || {
                        for response in run(&api, command, &|_| {}) {
                            outbox.send(generation, response);
                        }
                    });
                    continue;
                }
                // Downloads and clean-ups take a while; each gets its own thread, so playing and paging
                // never wait behind them.
                if command.is_long() {
                    let (api, outbox) = (api.clone(), outbox.clone());
                    let job = LongJob::start();
                    thread::spawn(move || {
                        let _job = job;
                        let report = |response| outbox.send(generation, response);
                        for response in run(&api, command, &report) {
                            report(response);
                        }
                    });
                    continue;
                }
                let report = |response| outbox.send(generation, response);
                for response in run(&api, command, &report) {
                    report(response);
                }
            }
        });
        Self { commands, responses, generation: Cell::new(0) }
    }

    pub fn send(&self, command: Command) {
        if matches!(command, Command::SignOut) { self.generation.set(self.generation.get() + 1); }
        let _ = self.commands.send(command);
    }

    /// Somewhere to send work from elsewhere, such as the sign-in window.
    pub fn sender(&self) -> Sender<Command> {
        self.commands.clone()
    }

    /// Everything that has come back so far.
    pub fn next_response(&self) -> Option<Response> {
        self.responses.try_iter().find_map(|(generation, response)| {
            let independent = matches!(response, Response::UpdateChecked { .. } | Response::UpdateDownloaded(_) | Response::MessageChecked(_) | Response::ReportSent { .. });
            (independent || generation == self.generation.get()).then_some(response)
        })
    }
}

impl Command {
    fn is_long(&self) -> bool {
        // Fetching a song to play (several MB), and lyrics that may need Suno to time them first (up to a minute
        // or more), run apart too, so a like or the next page never waits behind them.
        matches!(self, Command::FetchSong { .. } | Command::Lyrics { .. } | Command::CoverLyrics { .. } | Command::ExistingStems { .. } | Command::Creator { .. } | Command::OpenLink { .. } | Command::SearchSuno { .. } | Command::Autoplay { .. } | Command::ListenStart | Command::ListenSaveProfile { .. } | Command::ListenSend { .. } | Command::ListenSkip { .. } | Command::VoiceSinging { .. } | Command::VoiceCheck { .. } | Command::TrainModel { .. } | Command::Download { .. } | Command::DownloadThroughSuno { .. } | Command::Clean { .. } | Command::DownloadAll { .. } | Command::WriteLyrics { .. } | Command::Cowrite { .. } | Command::BoostStyle { .. } | Command::MakeVideo { .. } | Command::DownloadUpdate { .. } | Command::UploadSong { .. } | Command::JoinInStudio { .. } | Command::Family { .. } | Command::GenerateWithMidi { .. } | Command::TimedLyrics { .. } | Command::Mashup { .. } | Command::SongCover { .. } | Command::PlaylistCover { .. } | Command::CheckForUpdates { .. })
    }
}

/// Listen for Credits' next step: the rater profile when Suno wants it, else a task (`ready`, or a new one)
/// with its songs' files, or why there's none.
fn listen_next(api: &SunoApi, ready: Option<tinpan_core::listen::Task>) -> Vec<Response> {
    let summary = match api.listen_summary() {
        Ok(summary) => summary,
        Err(e) => return vec![Response::Failed(e)],
    };
    if summary.profile_needed {
        return vec![Response::ListenProfile(api.listen_profile().ok().flatten().map(Box::new))];
    }
    let task = match ready {
        Some(task) => task,
        None if summary.daily_limit_reached => return vec![Response::Say(t("You've rated as many songs as Suno takes today. Try again tomorrow."))],
        None => match api.listen_task() {
            Ok(Some(task)) => task,
            Ok(None) => return vec![Response::Say(t("Suno has no songs to rate right now. Try again later."))],
            Err(e) => return vec![Response::Failed(e)],
        },
    };
    let mut songs = Vec::new();
    for song in &task.songs {
        match api.listen_song(&song.url) {
            Ok(data) => songs.push(data),
            Err(e) => {
                api.release_listen_tasks();
                return vec![Response::Failed(e)];
            }
        }
    }
    vec![Response::ListenTask { task: Box::new(task), songs, check_due: summary.check_due() }]
}

fn reload_changed_playlist(api: &SunoApi, playlist_id: String, error: Error) -> Vec<Response> {
    let mut responses = vec![Response::Failed(error)];
    if let Ok(list) = api.playlists() { responses.push(Response::Playlists(list)); }
    if let Ok(songs) = api.playlist_songs(&playlist_id) {
        responses.push(Response::PlaylistSongs { playlist_id, songs, announce: false });
    }
    responses
}

fn strs(ids: &[String]) -> Vec<&str> {
    ids.iter().map(String::as_str).collect()
}

/// The songs as a list to open in the Discover tab, or `empty` said when there are none.
fn list_or_say(songs: Result<Vec<SunoClip>, Error>, empty: String, title: String, with_creator: bool) -> Response {
    match songs {
        Ok(songs) if songs.is_empty() => Response::Say(empty),
        Ok(songs) => Response::ResultList { title, songs, with_creator, creator: None },
        Err(e) => Response::Failed(e),
    }
}

/// Songs that have started, added to the chosen workspace first. They're made either way: if Suno doesn't take
/// them into the workspace, they stay in My Workspace and that's said.
fn started_in_workspace(api: &SunoApi, clips: Vec<SunoClip>, job: bool, workspace_id: Option<&str>) -> Vec<Response> {
    let Some(workspace) = workspace_id.filter(|w| !w.is_empty() && *w != "default") else {
        return vec![Response::SongsStarted { clips, job }];
    };
    let ids: Vec<&str> = clips.iter().map(|c| c.id.as_str()).collect();
    match api.add_to_workspace(workspace, &ids) {
        Ok(()) => vec![Response::SongsStarted { clips, job }],
        Err(e) => {
            log::warn!("Couldn't add new songs to their workspace: {e}");
            vec![Response::SongsStarted { clips, job }, Response::Say(t("The songs are being made, but Suno didn't put them in the workspace you chose, so they're in My Workspace."))]
        }
    }
}

/// A song's new cover: a picture file, one Suno draws, or Suno's own again.
fn song_cover(api: &SunoApi, clip_id: String, title: String, source: CoverSource) -> Vec<Response> {
    let storage = tinpan_core::update::client();
    let done = match source {
        CoverSource::File(path) => api.upload_picture(&storage, &path).and_then(|id| api.set_song_cover(&clip_id, Some(&id), None)).map(|()| (None, tf("{0} has its new cover.", &[&title]))),
        CoverSource::Drawn(prompt) => api.make_picture(&prompt).and_then(|url| api.set_song_cover(&clip_id, None, Some(&url)).map(|()| (Some(url), tf("{0} has its new cover.", &[&title])))),
        CoverSource::Visual { prompt, model } => api.draw_picture(&prompt, &model).and_then(|picture| {
            api.set_song_cover(&clip_id, None, Some(&picture.url))?;
            let said = match picture.credits {
                Some(credits) => plural(credits, "{1} has its new cover. Suno took {0} credit.", "{1} has its new cover. Suno took {0} credits.").replace("{1}", &title),
                None => tf("{0} has its new cover.", &[&title]),
            };
            Ok((Some(picture.url), said))
        }),
        CoverSource::SunosOwn => api.set_song_cover(&clip_id, None, None).map(|()| (None, tf("{0} has Suno's own cover again.", &[&title]))),
    };
    vec![done.map(|(url, said)| Response::SongCovered { clip_id, url, said }).unwrap_or_else(Response::Failed)]
}

/// Trains a custom model on a playlist's finished songs (up to 100, each once); Suno wants at least 6.
fn train_model(api: &SunoApi, playlist_id: String, name: String, base: Option<String>) -> Response {
    match api.playlist_songs(&playlist_id) {
    Ok(songs) => {
        let mut ids: Vec<String> = Vec::new();
        for song in songs.iter().filter(|s| s.is_complete() && s.is_trashed != Some(true)) {
            if !ids.contains(&song.id) && ids.len() < 100 {
                ids.push(song.id.clone());
            }
        }
        if ids.len() < 6 {
            Response::TooFewSongs(ids.len())
        } else {
            match api.create_custom_model(&ids, &name, base.as_deref()) {
                Ok(()) => Response::Say(tf("Suno is training {0} on {1}. It joins your model list when it's ready.", &[&name, &plural(ids.len() as i64, "{0} song", "{0} songs")])),
                Err(e) => Response::Failed(e),
            }
        }
    }
    Err(e) => Response::Failed(e),
    }
}

/// Checks the spoken phrase against the singing; a phrase that didn't pass is asked for once more.
fn voice_check(api: &SunoApi, singing: Box<tinpan_core::voice::Singing>, phrase: Box<tinpan_core::voice::Phrase>, path: PathBuf, details: Box<VoiceDetails>, attempt: u8) -> Vec<Response> {
    use tinpan_core::voice::Check;
    let again = |why: String| {
        if attempt < 2 {
            vec![Response::SayError(why), Response::VoicePhrase { singing: singing.clone(), phrase: phrase.clone(), details: details.clone(), attempt: attempt + 1 }]
        } else {
            vec![Response::SayError(tf("{0} Try again later with a new recording of your singing.", &[&why]))]
        }
    };
    match api.check_voice(&tinpan_core::update::client(), &singing, &phrase, &path) {
        Ok(Check::Approved(id)) => vec![api.create_voice(&singing, &id, &details.name, &details.description, &details.styles).map(|_| Response::Say(tf("Your voice {0} is ready. It's in Personas.", &[&details.name]))).unwrap_or_else(Response::Failed)],
        Ok(Check::PhraseMissing) => again(t("Suno didn't hear the phrase in that recording.")),
        Ok(Check::VoiceDiffers) => again(t("Suno found the phrase recording didn't sound like the same voice as the singing.")),
        Ok(Check::TakingLong) => vec![Response::SayError(t("Suno is taking long to check the voice. Try again later."))],
        Err(e) => vec![Response::Failed(e)],
    }
}

/// Changes each song's details in turn; how many changed, then the last failure if any.
fn batch_edit_metadata(api: &SunoApi, updates: Vec<MetadataUpdate>, report: &dyn Fn(Response)) -> Vec<Response> {
    let total = updates.len();
    let (mut updated, mut last_error) = (0, None);
    for (idx, (id, title, tags, public)) in updates.iter().enumerate() {
        // A start line and a halfway line for a long list, not one per song.
        if total > 5 && (idx == 0 || idx == total / 2) {
            report(Response::Progress(tf(
                "Updating song {0} of {1}.",
                &[&(idx + 1).to_string(), &total.to_string()],
            )));
        }
        match api.set_clip_metadata(id, title.as_deref(), None, tags.as_deref(), *public) {
            Ok(()) => updated += 1,
            Err(e) => {
                log::warn!("Batch edit song {id} failed: {e}");
                last_error = Some(e);
            }
        }
    }
    // The songs that changed are said, then why the others didn't.
    let mut out = vec![Response::BatchMetadataEdited { updated }];
    out.extend(last_error.map(Response::Failed));
    out
}

fn run(api: &SunoApi, command: Command, report: &dyn Fn(Response)) -> Vec<Response> {
    let mut out = match command {
        Command::SignIn { cookies, device_id, fresh } => match api.sign_in(&cookies, &device_id) {
            Ok(user_name) => vec![Response::SignedIn { user_name, fresh: fresh.then_some(cookies) }],
            Err(error) => vec![Response::SignInFailed { error, fresh }],
        },
        Command::SignOut => {
            api.sign_out();
            Vec::new()
        }
        Command::LoadLibrary { query, more } => vec![api.library_page(&query).map(|page| Response::Library { page, more }).unwrap_or_else(Response::Failed)],
        Command::ListPage { query, tag } => vec![Response::ListPage { page: api.library_page(&query), tag }],
        Command::FetchSong { clip, ahead } => match api.song_audio(&clip) {
            Ok(data) => vec![Response::Song { clip, data, ahead }],
            Err(e) if ahead => {
                log::warn!("Fetching {} ahead didn't work: {e}", clip.id);
                vec![Response::AheadFailed { clip_id: clip.id.clone() }]
            }
            // Suno's own player may still play it.
            Err(error) => vec![Response::SongFailed { clip, error }],
        },
        Command::React { clip_id, reaction } => vec![api.set_reaction(&clip_id, reaction).map(|state| Response::Reacted { clip_id, state, asked: reaction }).unwrap_or_else(Response::Failed)],
        // Songs Suno took before a later batch failed are moved (or deleted) in the lists too, then the failure is said.
        Command::Trash { clip_ids, trashed } => match api.set_trashed(&strs(&clip_ids), trashed) {
            Ok(()) => vec![Response::Trashed { clip_ids, trashed }],
            Err((0, e)) => vec![Response::Failed(e)],
            Err((done, e)) => vec![Response::Trashed { clip_ids: clip_ids[..done].to_vec(), trashed }, Response::Failed(e)],
        },
        Command::DeleteForever { clip_ids } => match api.delete_forever(&strs(&clip_ids)) {
            Ok(()) => vec![Response::DeletedForever { clip_ids }],
            Err((0, e)) => vec![Response::Failed(e)],
            Err((done, e)) => vec![Response::DeletedForever { clip_ids: clip_ids[..done].to_vec() }, Response::Failed(e)],
        },
        Command::Change { clip_id, change } => {
            let done = match &change {
                Change::Details { title, lyrics } => api.set_details(&clip_id, title.as_deref(), lyrics.as_deref()),
                Change::Public(public) => api.set_public(&clip_id, *public),
                Change::RemixAllowed(allowed) => api.set_remix_allowed(&clip_id, *allowed),
                Change::NotInterested(yes) => api.set_not_interested(&clip_id, *yes),
            };
            vec![done.map(|()| Response::Changed { clip_id, change }).unwrap_or_else(Response::Failed)]
        }
        Command::Clean { title, path, options } => vec![clean(&title, &path, &options)],
        Command::DownloadAll { songs, format, dir, extras, clean } => vec![download_all(api, &songs, &format, &dir, extras, clean.as_ref(), report)],
        Command::Download { clip, format, path, extras, clean } => download(api, clip, format, path, extras, clean, report),
        Command::DownloadThroughSuno { clip, format, path, extras, studio, clean: cleaning } => {
            let unlocked = studio || clip.is_download_unlocked == Some(true);
            let saved = (if unlocked { Ok(()) } else { api.authorize_download(&clip.id) })
                .and_then(|()| api.prepare_download(&clip.id, &format, studio))
                .and_then(|url| api.download_to(&url, &path));
            match saved {
                Ok(()) => after_download(api, clip, &path, extras, true, cleaning, report),
                // Said as any failure is; the song it was for goes with it, so the phone apps know it's no
                // longer downloading. There's no other way to offer.
                Err(error) => vec![Response::DownloadFailed { clip, format, path, error, offer: false, clean: cleaning }],
            }
        }
        Command::Account { say } => {
            let personalization = api.style_personalization().unwrap_or_else(|e| {
                log::warn!("Personalization setting didn't load: {e}");
                None
            });
            vec![Response::Account { info: api.billing_info().map(Box::new), personalization, say }]
        }
        Command::ShareLink { clip_id } => vec![api.share_link(&clip_id).map(Response::ShareLink).unwrap_or_else(Response::Failed)],
        Command::Workspaces { for_filters } => {
            let list = api.workspaces().unwrap_or_else(|e| {
                log::warn!("Workspaces didn't load: {e}");
                Vec::new()
            });
            vec![Response::Workspaces { list, for_filters }]
        }
        Command::Playlists => match api.playlists() {
            Ok(list) => vec![Response::Playlists(list)],
            // At sign-in this runs quietly; only the log hears, and F5 on a playlist tries again.
            Err(e) => {
                log::warn!("Playlists didn't load: {e}");
                Vec::new()
            }
        },
        Command::PlaylistSongs { playlist_id, announce } => vec![api.playlist_songs(&playlist_id).map(|songs| Response::PlaylistSongs { playlist_id, songs, announce }).unwrap_or_else(Response::Failed)],
        Command::Trending { announce } => vec![api.trending().map(|songs| Response::Trending { songs, announce }).unwrap_or_else(Response::Failed)],
        Command::NewPlaylist { name } => vec![api.create_playlist(&name).map(Response::PlaylistMade).unwrap_or_else(Response::Failed)],
        Command::RenamePlaylist { playlist_id, name, description } => vec![api.rename_playlist(&playlist_id, &name, &description).map(|()| Response::PlaylistRenamed).unwrap_or_else(Response::Failed)],
        Command::TrashPlaylist { playlist_id, name } => vec![api.trash_playlist(&playlist_id).map(|()| Response::PlaylistTrashed { playlist_id, name }).unwrap_or_else(Response::Failed)],
        Command::AddToPlaylist { playlist, new_name, clip_ids } => {
            let target = match playlist {
                Some(p) => Ok(p),
                None => api.create_playlist(&new_name),
            };
            match target {
                Ok(p) => match api.add_to_playlist(&p.id, &strs(&clip_ids)) {
                    Ok(()) => vec![Response::AddedToPlaylist { playlist: p, clip_ids }],
                    Err(e) => reload_changed_playlist(api, p.id, e),
                },
                Err(e) => vec![Response::Failed(e)],
            }
        }
        Command::RemoveFromPlaylist { playlist_id, clip_ids } => match api.remove_from_playlist(&playlist_id, &strs(&clip_ids)) {
            Ok(()) => vec![Response::RemovedFromPlaylist { playlist_id, clip_ids }],
            Err(e) => reload_changed_playlist(api, playlist_id, e),
        },
        // The song moved in Tin Pan already; if Suno refused, the playlist as Suno has it comes back too.
        Command::MovePlaylistSong { playlist_id, clip_id, from, to } => match api.move_in_playlist(&playlist_id, &clip_id, to) {
            Ok(()) => vec![Response::MovedInPlaylist],
            Err(e) => {
                log::warn!("Moving {clip_id} from {from} to {to} wasn't taken: {e}");
                let mut out = vec![Response::Failed(e)];
                if let Ok(songs) = api.playlist_songs(&playlist_id) {
                    out.push(Response::PlaylistSongs { playlist_id, songs, announce: false });
                }
                out
            }
        },
        Command::Personas => match api.personas() {
            Ok(list) => vec![Response::Personas(list)],
            Err(e) => {
                log::warn!("Personas didn't load: {e}");
                Vec::new()
            }
        },
        Command::Generate { request, model_takes_voice, job } => {
            let provider = if request.token.is_some() { Ok(None) } else { api.captcha_needed() };
            vec![match provider {
                Ok(Some(provider)) => Response::CaptchaNeeded { request, provider, model_takes_voice, job },
                Ok(None) => {
                    let workspace_id = request.workspace_id.clone();
                    match api.generate(*request, model_takes_voice) {
                        Ok(clips) => return started_in_workspace(api, clips, job, workspace_id.as_deref()),
                        Err(e) => Response::Failed(e),
                    }
                }
                Err(e) => Response::Failed(e),
            }]
        }
        Command::GenerateWithMidi { mut request, midi, model_takes_voice } => match api.upload_midi(&tinpan_core::update::client(), &midi) {
            Ok(upload_id) => {
                request.midi_upload_id = Some(upload_id);
                return run(api, Command::Generate { request, model_takes_voice, job: false }, report);
            }
            Err(e) => vec![Response::Failed(e)],
        },
        Command::JoinInStudio { title, parts } => {
            let progress = |message: &str| report(Response::Progress(message.to_string()));
            match api.join_songs(&title, &parts, &progress).and_then(|id| rendered_clip(api, &id)) {
                Ok(clip) => return started_in_workspace(api, vec![clip], true, None),
                Err(e) => vec![Response::Failed(e)],
            }
        }
        Command::Family { clip, known } => vec![api.family(&clip, known).map(|family| Response::Family { clip, family }).unwrap_or_else(Response::Failed)],
        Command::MyTaste => vec![api.my_taste().map(Response::MyTaste).unwrap_or_else(Response::Failed)],
        Command::WriteLyrics { topic } => vec![api.write_lyrics(&topic).map(|result| Response::LyricsWritten { title: result.title, text: result.text.unwrap_or_default() }).unwrap_or_else(Response::Failed)],
        Command::BoostStyle { style, lyrics, instrumental, to_form } => vec![api.boost_style(&style, lyrics.as_deref(), instrumental).map(|style| Response::StyleBoosted { style, to_form }).unwrap_or_else(Response::Failed)],
        Command::StyleIdeas { to_form } => vec![api.style_ideas().map(|ideas| Response::StyleIdeas { ideas, to_form }).unwrap_or_else(Response::Failed)],
        Command::Cowrite { lyrics, instruction, title, style, to_form } => vec![api.cowrite_lyrics(&lyrics, &instruction, &title, &style).map(|text| Response::Cowritten { text, to_form }).unwrap_or_else(Response::Failed)],
        Command::Remaster { request, workspace_id } => match api.remaster(&request) {
            Ok(clips) => started_in_workspace(api, clips, true, workspace_id.as_deref()),
            Err(e) => vec![Response::Failed(e)],
        },
        Command::CoverLyrics { clip } => {
            let lyrics = match clip.lyrics() {
                Some(words) => words.trim().to_string(),
                None => api.timed_words(&clip.id).map(|w| tinpan_core::lyrics::join_words(&w)).unwrap_or_else(|e| {
                    log::warn!("Couldn't fetch lyrics for a cover: {e}");
                    String::new()
                }),
            };
            vec![Response::CoverLyrics { clip, lyrics }]
        }
        Command::Notifications { say } => match api.notifications() {
            Ok(list) => vec![Response::Notifications { list, say }],
            Err(e) if say => vec![Response::Failed(e)],
            Err(e) => {
                log::warn!("Notifications didn't load: {e}");
                Vec::new()
            }
        },
        Command::Edit { clip_id, job } => {
            let made = match job {
                EditJob::Speed { multiplier, keep_pitch, title } => api.change_speed(&clip_id, multiplier, keep_pitch, &title).map(|c| vec![c]),
                EditJob::Reverse { title } => api.reverse(&clip_id, &title).map(|c| vec![c]),
                EditJob::Crop { start, end, remove, title } => api.crop(&clip_id, start, end, remove, &title).map(|c| vec![c]),
                EditJob::Fade { fade_in, fade_out, title } => api.fade(&clip_id, fade_in, fade_out, &title).map(|c| vec![c]),
                EditJob::WholeSong => api.whole_song(&clip_id),
                EditJob::Stems => api.stems(&clip_id),
            };
            vec![made.map(|clips| Response::SongsStarted { clips, job: true }).unwrap_or_else(Response::Failed)]
        }
        Command::MakeVideo { clip } => vec![make_video(api, &clip)],
        Command::ExistingStems { clip } => vec![list_or_say(
            api.existing_stems(&clip.id),
            tf("No stems have been made from {0} yet.", &[&clip.display_title()]),
            tf("Stems of {0}", &[&clip.display_title()]),
            false,
        )],
        Command::Credits { clip } => vec![api.credits(&clip.id).map(|(sources, count, capped)| Response::Credits { clip, sources, count, capped }).unwrap_or_else(Response::Failed)],
        Command::CreditedSong { clip_id, title } => vec![match api.clips(&[clip_id.as_str()]) {
            Ok(songs) if !songs.is_empty() => Response::ResultList { title, songs, with_creator: true, creator: None },
            Ok(_) => Response::SayError(t("That song isn't on Suno any more.")),
            Err(e) => Response::Failed(e),
        }],
        Command::CreatorPlaylists { handle } => vec![api.creator(&handle, 1).map(|page| Response::CreatorPlaylists(Box::new(page))).unwrap_or_else(Response::Failed)],
        Command::OtherPlaylist { id, name, change } => vec![match change {
            PlaylistChange::Songs => list_or_say(api.playlist_songs(&id), tf("{0} is empty.", &[&name]), name, true),
            PlaylistChange::Like(like) => match api.set_playlist_liked(&id, like) {
                Ok(()) => Response::Say(if like { tf("Liked {0}.", &[&name]) } else { tf("Like removed from {0}.", &[&name]) }),
                Err(e) => Response::Failed(e),
            },
            PlaylistChange::Save(save) => match api.set_playlist_saved(&id, save) {
                Ok(()) => Response::Say(if save { tf("Saved {0} to your library.", &[&name]) } else { tf("Removed {0} from your library.", &[&name]) }),
                Err(e) => Response::Failed(e),
            },
        }],
        Command::ShowRemixes { clip_id, show } => vec![api.set_show_remixes(&clip_id, show).map(|()| Response::ShowRemixes { clip_id, show }).unwrap_or_else(Response::Failed)],
        Command::SongCover { clip_id, title, source } => song_cover(api, clip_id, title, source),
        Command::PlaylistCover { id, name, path } => vec![api.upload_picture(&tinpan_core::update::client(), &path).and_then(|upload| api.set_playlist_cover(&id, &upload)).map(|()| Response::Say(tf("{0} has its new cover.", &[&name]))).unwrap_or_else(Response::Failed)],
        Command::MakeAlbum { playlist_id, name, description, kind, publish } => match api.create_album(&name, &description, &kind, &playlist_id) {
            Ok(id) => {
                let said = if !publish {
                    tf("Made the album {0} as a draft.", &[&name])
                } else if api.publish_album(&id).is_ok() {
                    tf("Made and published the album {0}.", &[&name])
                } else {
                    tf("Made {0} as a draft, but Suno didn't publish it.", &[&name])
                };
                vec![Response::Say(said), Response::Playlists(api.playlists().unwrap_or_default())]
            }
            Err(e) => vec![Response::Failed(e)],
        },
        Command::PersonaList { list } => vec![api.persona_list(list).map(|personas| Response::PersonaList { list, personas }).unwrap_or_else(Response::Failed)],
        Command::PersonaSongs { id, name } => vec![list_or_say(api.persona_songs(&id), tf("No songs made with {0} yet.", &[&name]), tf("Songs made with {0}", &[&name]), true)],
        Command::PersonaSource { clip_id, name } => vec![match api.clips(&[clip_id.as_str()]) {
            Ok(songs) if !songs.is_empty() => Response::ResultList { title: tf("Source song of {0}", &[&name]), songs, with_creator: true, creator: None },
            Ok(_) => Response::SayError(t("That song isn't on Suno any more.")),
            Err(e) => Response::Failed(e),
        }],
        Command::LovePersona { id, name } => vec![match api.toggle_persona_love(&id) {
            Ok(true) => Response::Say(tf("You love {0}.", &[&name])),
            Ok(false) => Response::Say(tf("You no longer love {0}.", &[&name])),
            Err(e) => Response::Failed(e),
        }],
        Command::EditPersona { id, name, description, public, said } => match api.edit_persona(&id, &name, &description, public) {
            Ok(()) => vec![Response::Say(said), Response::Personas(api.personas().unwrap_or_default())],
            Err(e) => vec![Response::Failed(e)],
        },
        Command::TrashPersona { id, undo, said } => match api.trash_persona(&id, undo) {
            Ok(()) => vec![Response::Say(said), Response::Personas(api.personas().unwrap_or_default())],
            Err(e) => vec![Response::Failed(e)],
        },
        Command::PendingModels => vec![api.pending_models().map(Response::PendingModels).unwrap_or_else(Response::Failed)],
        Command::ModelBases => vec![Response::ModelBases(api.custom_model_bases().unwrap_or_else(|e| {
            log::warn!("Custom model bases didn't load: {e}");
            Vec::new()
        }))],
        Command::RenameModel { id, name, said } => match api.rename_custom_model(&id, &name) {
            Ok(()) => vec![Response::Say(said), Response::Account { info: api.billing_info().map(Box::new), personalization: None, say: None }],
            Err(e) => vec![Response::Failed(e)],
        },
        Command::ArchiveModel { id, said } => match api.archive_custom_model(&id) {
            Ok(()) => vec![Response::Say(said), Response::Account { info: api.billing_info().map(Box::new), personalization: None, say: None }],
            Err(e) => vec![Response::Failed(e)],
        },
        Command::TrainModel { playlist_id, name, base } => vec![train_model(api, playlist_id, name, base)],
        Command::Mashup { first, second } => vec![api.mashup_lyrics(&first, &second).map(Response::Mashup).unwrap_or_else(Response::Failed)],
        Command::TimedLyrics { clip_id } => {
            let words = api.timed_words(&clip_id).unwrap_or_else(|e| {
                log::warn!("Timed lyrics for {clip_id} not loaded: {e}");
                Vec::new()
            });
            vec![Response::TimedLyrics { clip_id, words }]
        }
        Command::UploadSong { path, title, lyrics, limits, premier } => upload_song(api, path, title, lyrics, limits, premier, report),
        Command::SendReport { report } => vec![match tinpan_core::report::send(&tinpan_core::update::client(), &report) {
            Ok(number) => Response::ReportSent { kind: report.kind, number },
            Err(why) => Response::SayError(why),
        }],
        Command::ResumeSong { clip_id } => vec![match api.clips(&[clip_id.as_str()]) {
            Ok(clips) => match clips.into_iter().find(|c| c.id == clip_id) {
                Some(clip) => Response::ResumeSong(Box::new(clip)),
                None => Response::SayError(t("That song isn't on Suno any more.")),
            },
            Err(e) => Response::Failed(e),
        }],
        Command::CheckForUpdates { manual } => {
            let result = tinpan_core::update::check(&tinpan_core::update::client(), &tinpan_core::update::Version::parse(tinpan_core::version()).expect("the crate version parses"));
            vec![Response::UpdateChecked { result, manual }]
        }
        Command::CheckMessage => vec![Response::MessageChecked(tinpan_core::update::fetch_message(&tinpan_core::update::client()))],
        Command::DownloadUpdate { update } => {
            let halfway = std::cell::Cell::new(false);
            let progress = |part: f64| {
                if part >= 0.5 && !halfway.replace(true) {
                    report(Response::Progress(t("Update download halfway.")));
                }
            };
            let version = update.version.short();
            vec![Response::UpdateDownloaded(tinpan_core::update::download(&tinpan_core::update::client(), &update, &progress).map(|file| (file, version)))]
        }
        Command::MakePersona { clip_id, name, description, public } => match api.create_persona(&clip_id, &name, &description, public) {
            Ok(()) => vec![Response::Say(tf("Made the persona {0}.", &[&name])), Response::Personas(api.personas().unwrap_or_default())],
            Err(e) => vec![Response::Failed(e)],
        },
        Command::MarkNotificationsRead => vec![api.mark_notifications_read().map(|()| Response::NotificationsRead).unwrap_or_else(Response::Failed)],
        Command::LyricsDrafts => vec![api.lyrics_drafts().map(Response::LyricsDrafts).unwrap_or_else(Response::Failed)],
        Command::DraftText { draft } => vec![api.lyrics_draft_text(&draft.id).map(|text| Response::DraftText { draft, text }).unwrap_or_else(Response::Failed)],
        Command::NewDraft { title, lyrics } => vec![api.new_lyrics_draft(&title, &lyrics).map(|()| Response::Say(tf("Saved as the draft {0}.", &[&if title.trim().is_empty() { t("Untitled") } else { title.trim().to_string() }]))).unwrap_or_else(Response::Failed)],
        Command::SaveDraft { draft, lyrics } => vec![api.save_lyrics_draft(&draft.id, &lyrics).map(|()| Response::Say(tf("Saved into {0}.", &[&draft.name()]))).unwrap_or_else(Response::Failed)],
        Command::RenameDraft { draft, title } => vec![api.rename_lyrics_draft(&draft.id, &title).map(|()| Response::Say(tf("Renamed to {0}.", &[&title]))).unwrap_or_else(Response::Failed)],
        Command::DeleteDraft { draft } => vec![api.delete_lyrics_draft(&draft.id).map(|()| Response::Say(tf("Deleted the draft {0}.", &[&draft.name()]))).unwrap_or_else(Response::Failed)],
        Command::CheckSongs { ids } => vec![Response::SongsChecked(api.clips(&strs(&ids)))],
        Command::LikedSongs { announce } => vec![api.liked_songs().map(|songs| Response::LibraryList { recent: false, songs, announce }).unwrap_or_else(Response::Failed)],
        Command::RecentSongs { announce } => vec![api.listen_history().map(|songs| Response::LibraryList { recent: true, songs, announce }).unwrap_or_else(Response::Failed)],
        Command::Following { announce } => vec![api.following().map(|songs| Response::Following { songs, announce }).unwrap_or_else(Response::Failed)],
        Command::Explore { announce } => vec![api.explore().map(|shelves| Response::Explore { shelves, announce }).unwrap_or_else(Response::Failed)],
        Command::Contests { announce } => vec![api.contests().map(|(contests, songs)| Response::Contests { contests, songs, announce }).unwrap_or_else(Response::Failed)],
        Command::Similar { clip } => vec![list_or_say(api.similar(&clip.id), t("Suno found no similar songs."), tf("Songs similar to {0}", &[&clip.display_title()]), true)],
        Command::Remixes { clip } => vec![list_or_say(
            api.remixes(&clip.id),
            tf("No one has covered or remixed {0} yet.", &[&clip.display_title()]),
            tf("Covers and remixes of {0}", &[&clip.display_title()]),
            true,
        )],
        Command::Original { clip } => vec![match api.original(&clip) {
            Ok(None) => Response::Say(tf("{0} wasn't made from another song.", &[&clip.display_title()])),
            Ok(Some(song)) => Response::ResultList { title: tf("{0} was made from", &[&clip.display_title()]), songs: vec![song], with_creator: true, creator: None },
            Err(e) => Response::Failed(e),
        }],
        Command::Creator { handle } => vec![match api.creator_songs(&handle) {
            Ok(page) if page.songs.is_empty() => Response::Say(tf("{0} has no public songs.", &[&page.name()])),
            Ok(page) => Response::ResultList { title: page.summary(), songs: page.songs.clone(), with_creator: false, creator: Some(Box::new(page)) },
            Err(e) => Response::Failed(e),
        }],
        Command::OpenLink { link } => vec![match api.song_from_link(&link) {
            Ok(None) => Response::Say(t("Suno couldn't find that song. It may be private or deleted.")),
            Ok(Some(song)) => Response::ResultList { title: song.display_title(), songs: vec![song], with_creator: true, creator: None },
            Err(e) => Response::Failed(e),
        }],
        Command::SearchSuno { term } => vec![list_or_say(api.search_suno(&term), tf("Suno found no songs for {0}.", &[&term]), tf("Suno search: {0}", &[&term]), true)],
        Command::ListenHistory => vec![list_or_say(api.listen_history(), t("Your listen history is empty."), t("Listen history"), true)],
        Command::Hooks { liked } => vec![list_or_say(
            api.hooks(liked),
            if liked { t("No songs in the Hooks you liked.") } else { t("No songs in your Hooks.") },
            if liked { t("Hooks you liked") } else { t("Your hooks") },
            true,
        )],
        Command::TrashedPlaylists => vec![api.trashed_playlists().map(Response::TrashedPlaylists).unwrap_or_else(Response::Failed)],
        Command::RestorePlaylist { playlist_id, name } => vec![api.restore_playlist(&playlist_id).map(|()| Response::PlaylistRestored { name }).unwrap_or_else(Response::Failed)],
        Command::ListenStats => vec![api.listen_stats().map(|stats| Response::ListenStats(Box::new(stats))).unwrap_or_else(Response::Failed)],
        Command::Autoplay { seed_id } => vec![Response::Autoplay(api.autoplay(&seed_id))],
        Command::ListenStart => listen_next(api, None),
        Command::ListenSaveProfile { profile } => match api.save_listen_profile(&profile) {
            Ok(()) => listen_next(api, None),
            Err(e) => vec![Response::Failed(e)],
        },
        Command::ListenSend { task_id, answers, listened, check } => match api.send_listen_rating(&task_id, &answers, &listened, check.as_deref()) {
            Ok(tinpan_core::listen::Sent::Taken { next }) => {
                let mut out = vec![Response::Say(t("Rating sent."))];
                out.extend(listen_next(api, next));
                out
            }
            Ok(tinpan_core::listen::Sent::CheckNeeded) => vec![Response::ListenCheck { task_id, answers, listened }],
            Ok(tinpan_core::listen::Sent::Gone) => {
                let mut out = vec![Response::Say(t("That one isn't available any more. Here's another."))];
                out.extend(listen_next(api, None));
                out
            }
            Err(e) => vec![Response::Failed(e)],
        },
        Command::ListenSkip { task_id, listened } => match api.skip_listen_task(&task_id, &listened) {
            Ok(()) => listen_next(api, None),
            Err(e) => vec![Response::Failed(e)],
        },
        Command::ListenRelease => {
            api.release_listen_tasks();
            Vec::new()
        }
        Command::VoiceSinging { path, seconds, details, language } => {
            let storage = tinpan_core::update::client();
            let phrase = |singing: tinpan_core::voice::Singing| {
                let phrase = api.voice_phrase(&language).or_else(|e| if language == "en" { Err(e) } else { api.voice_phrase("en") })?;
                Ok(Response::VoicePhrase { singing: Box::new(singing), phrase: Box::new(phrase), details, attempt: 1 })
            };
            vec![api.upload_singing(&storage, &path, seconds).and_then(phrase).unwrap_or_else(Response::Failed)]
        }
        Command::VoiceCheck { singing, phrase, path, details, attempt } => voice_check(api, singing, phrase, path, details, attempt),
        Command::Comments { clip } => vec![api.comments(&clip.id).map(|comments| Response::Comments { clip, comments }).unwrap_or_else(Response::Failed)],
        Command::PostComment { clip_id, text } => vec![api.post_comment(&clip_id, &text).map(|()| Response::Say(t("Comment posted."))).unwrap_or_else(Response::Failed)],
        Command::Lyrics { clip } => {
            if let Some(lyrics) = clip.lyrics() {
                let text = lyrics.to_string();
                vec![Response::Lyrics { clip, text }]
            } else {
                // Description-mode songs keep their words only in the timed lyrics.
                vec![api.timed_words(&clip.id).map(|words| Response::Lyrics { text: tinpan_core::lyrics::join_words(&words), clip }).unwrap_or_else(Response::Failed)]
            }
        }
        Command::DetectBpm { clip_id, title } => vec![api.downbeats_bpm(&clip_id).map(|bpm| Response::BpmDetected { title, bpm }).unwrap_or_else(Response::Failed)],
        Command::CheckWatermark { path } => {
            let verdict = tinpan_core::c2pa::detect_watermark(&tinpan_core::update::client(), &path);
            vec![Response::WatermarkChecked { verdict }]
        }
        Command::StripWatermark { title, path } => {
            let stem = path.with_extension("");
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("mp3");
            let out = PathBuf::from(format!("{} (no watermark).{}", stem.display(), ext));
            vec![tinpan_core::c2pa::strip_watermark(&path, &out).map(|removed| Response::WatermarkStripped { title, removed }).unwrap_or_else(Response::Failed)]
        }
        Command::SearchStyles { term } => vec![api.search_community_styles(&term).map(|styles| Response::CommunityStyles { term, styles }).unwrap_or_else(Response::Failed)],
        Command::BatchEditMetadata { updates } => batch_edit_metadata(api, updates, report),
    };
    if let Some(cookies) = api.rotated_cookies() {
        out.push(Response::CookiesRotated(cookies));
    }
    out
}

/// Starts the song's video, then asks how it's doing every 6 seconds for up to 10 minutes, as Tin Pan 1 does.
fn make_video(api: &SunoApi, clip: &SunoClip) -> Response {
    let title = clip.display_title();
    if let Err(e) = api.start_video(&clip.id) {
        return Response::Failed(e);
    }
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10 * 60);
    while std::time::Instant::now() < until {
        thread::sleep(std::time::Duration::from_secs(6));
        match api.video_status(&clip.id) {
            Ok((status, _)) if status == "failed" || status == "error" => return Response::Say(tf("Suno couldn't make the video for {0}.", &[&title])),
            Ok((status, Some(url))) if status == "complete" => return Response::VideoReady { clip_id: clip.id.clone(), url },
            Ok(_) => {}
            Err(e) => log::warn!("Video status for {}: {e}", clip.id),
        }
    }
    Response::Say(tf("The video for {0} is taking long. Check again later with Download video.", &[&title]))
}
