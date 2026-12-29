//! Tin Pan 2: the unofficial Suno client, rebuilt on wxWidgets (through wxDragon) so the
//! same app runs on Windows, macOS and Linux with each system's own controls.
#![windows_subsystem = "windows"]

mod account_page;
mod anyaudio;
mod captcha;
mod colours;
mod commands;
mod contact;
mod create_window;
mod dialogs;
mod editing;
mod extras;
mod discover;
mod downloaded;
mod downloads;
mod filters;
mod form;
#[cfg(debug_assertions)]
mod gallery;
mod help;
mod instance;
mod keep_on_suno;
mod layout;
mod library;
mod listen;
mod live;
mod marks;
mod logging;
mod making;
mod personas;
mod out_of_reach;
mod outputs;
mod page_script;
mod sections;
mod session;
mod pages;
mod playback;
mod queue;
mod player;
mod playlists;
mod settings_page;
mod signin;
mod sleep_timer;
mod song_commands;
mod song_more;
mod speech;
mod stems;
mod stems_here;
mod strip;
mod tool_form;
mod updates;
mod uploads;
mod views;
mod voice;
mod watching;
mod web_player;
mod windows;

// The network thread and reading song files live in their own crate, shared with the phone apps.
use tinpan_net as net;
use tinpan_net::song_source;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::mem::ManuallyDrop;

use tinpan_core::clip::SunoClip;
use tinpan_core::config::ConfigStore;
use tinpan_core::i18n::{t, tf, use_language};
use tinpan_core::{Error, secrets};
use wxdragon::prelude::*;

use crate::commands::Action;
use crate::net::{AccountText, Change, Command, Network, Response};
use crate::player::Player;
use crate::signin::SignInWindow;
use crate::views::{DISCOVER, LIBRARY, Section, ViewKey};

/// Shift+F7 and Shift+F9; Left and Right in a list move half as far.
const SEEK_SECONDS: f64 = 10.0;
pub(crate) const LIST_SEEK_SECONDS: f64 = 5.0;
const VOLUME_STEP: f32 = 0.1;

/// Everything the window keeps. Lives on the window's thread only.
struct App {
    frame: Frame,
    notebook: Notebook,
    /// The tabs, each with its views and song list (views.rs).
    sections: Vec<Section>,
    search_box: TextCtrl,
    /// The playing song, the playback buttons and the volume under the tabs, and the status bar.
    strip: strip::Strip,
    /// The search the Library shows, if any.
    search: Option<String>,
    /// Said before the number of songs the next load brings (the filters just chosen, say).
    say_before_count: Option<String>,
    net: Network,
    player: Player,
    config: ConfigStore,
    next_cursor: Option<String>,
    has_more: bool,
    loading_more: bool,
    /// The song asked for and not started yet.
    wanted: Option<String>,
    playing: Option<SunoClip>,
    /// The view the playing song started from; F7, F9 and a song's end carry on through it.
    playing_from: ViewKey,
    /// While songs from Up next play: the song in `playing_from` the list carries on after.
    resume: Option<(ViewKey, String)>,
    /// Suno's autoplay picks are on their way, after a list ended.
    autoplay_pending: bool,
    /// Song files already here, newest first, and the ones being fetched ahead.
    kept: VecDeque<(String, Vec<u8>)>,
    fetching_ahead: HashSet<String>,
    signed_in: bool,
    /// Your Suno user name; empty when signed out, or when Suno didn't give one.
    user_name: String,
    sign_in_window: Option<SignInWindow>,
    /// The plan as last loaded (at sign-in, and with F2 or Shift+F2), and Suno's style personalization.
    billing: Option<tinpan_core::billing::BillingInfo>,
    personalization: Option<bool>,
    /// Pages loaded so far to find the next song, and whether a step is waiting for one (true when a song ended).
    pages_for_next: u8,
    waiting_for_next: Option<bool>,
    /// Songs marked Not interested in this run; Suno doesn't say which ones were, as in Tin Pan 1.
    not_interested: HashSet<String>,
    /// A tab whose newly chosen view loads once arrowing stops, and the timer that waits for that.
    pending_view: Option<usize>,
    view_timer: Timer<Frame>,
    /// The Create window once opened (Ctrl+N), your personas for it, and the songs being made.
    create: Option<create_window::CreateWindow>,
    personas: Vec<tinpan_core::create::Persona>,
    /// Your workspaces as last loaded, for the making forms' Workspace choice.
    workspaces: Vec<tinpan_core::api::Workspace>,
    create_choices: create_window::CreateChoices,
    watching: watching::Watching,
    checking_watched: bool,
    watch_failures: u8,
    /// The boxes of open forms (Extend, Cover, Lyrics mashup...) that a Style boost, Style ideas, a rewrite or a
    /// mashup on its way goes into, by the number sent with the request, and the last number given.
    form_boxes: HashMap<net::FormId, TextCtrl>,
    last_form_box: net::FormId,
    /// The Create window's Lyrics box before Write lyrics or Rewrite replaced it, for Back to my words.
    create_words_before: Option<String>,
    account: account_page::AccountPage,
    settings: settings_page::SettingsPage,
    notifications: Vec<tinpan_core::discover::Notification>,
    /// Playing on the second output (Ctrl+Shift+F12); Tin Pan always starts on the main one.
    on_second_output: bool,
    /// When the music pauses by itself, if it does.
    sleep_timer: Option<sleep_timer::SleepTimer>,
    /// What each choice in the Settings tab's two output lists stands for (None: no second output).
    output_names: (Vec<Option<String>>, Vec<Option<String>>),
    /// An update check or download is under way; and the timer for the quiet one after startup.
    updating: bool,
    /// Check for updates was chosen while the quiet check was running, so its answer is said.
    update_asked: bool,
    update_timer: Timer<Frame>,
    /// The update check repeated every 6 hours while Tin Pan stays open, and a version it found that waits
    /// until nothing would be interrupted.
    update_schedule: tinpan_core::periodic::PeriodicCheck<tinpan_core::update::UpdateInfo>,
    /// Ernesto's message (its number and text), fetched at start and waiting until nothing would be interrupted.
    pending_message: Option<(i64, String)>,
    /// Resume (Ctrl+Shift+F8): the song asked for and the second to start it at.
    resume_at: Option<(String, f64)>,
    /// The song starting on Suno's own player, until it has.
    web_song: Option<SunoClip>,
    /// Live lyrics (Shift+F3): the song they were asked for, its lines once they're in, and whether to say none.
    live_for: Option<String>,
    live_cursor: Option<tinpan_core::lyrics::LyricsCursor>,
    live_say_none: bool,
    /// The song whose AnyAudio form opens once the site's tags are here.
    any_audio_wanted: Option<String>,
    /// Uploads AnyAudio didn't take, by song, so its form opens with what was filled in.
    any_audio_unsent: HashMap<String, net::AnyAudioUpload>,
    /// The stems being made on this computer.
    making_stems: Option<stems_here::MakingStems>,
}

thread_local! {
    /// Never dropped. At the end of the main thread it would wait for its network threads, which Windows has
    /// stopped by then: std then panics ("threads should not terminate unexpectedly"), and the windows it would
    /// destroy are already gone. Windows shutting down ends Tin Pan without coming back to `main`.
    static APP: RefCell<Option<ManuallyDrop<App>>> = const { RefCell::new(None) };
    /// A command chosen in a pop-up menu, waiting for the menu to close.
    static MENU_PICKED: std::cell::Cell<Option<i32>> = const { std::cell::Cell::new(None) };
}

/// Whether an event is already being handled, so with_app would skip a new one.
fn app_busy() -> bool {
    APP.with(|app| app.try_borrow_mut().is_err())
}

/// Runs `f` with the app, unless it's already busy (an event raised from inside another handler).
fn with_app(f: impl FnOnce(&mut App)) {
    with_app_value(f);
}

/// Runs `f` on the app and gives back what it returns; None when the app is busy (a re-entrant event) or `f`
/// failed. A failure is logged and said, and Tin Pan carries on, as Tin Pan 1 does with an unexpected error.
fn with_app_value<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|app| {
        let Ok(mut app) = app.try_borrow_mut() else { return None };
        let app = app.as_mut()?;
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(app))) {
            Ok(value) => Some(value),
            Err(_) => {
                speech::say_error(&t("Something went wrong. Details are in the log."));
                None
            }
        }
    })
}

/// Puts `text` on the clipboard and says `copied`, or that the clipboard couldn't be used.
fn copy_and_say(text: &str, copied: String) {
    if Clipboard::get().set_text(text) {
        speech::say(&copied);
    } else {
        speech::say_error(&t("Couldn't use the clipboard. Try again."));
    }
}

fn main() {
    SystemOptions::set_option_by_int("msw.no-manifest-check", 1);
    logging::init();
    // What went wrong, and where, goes in the log; with_app says so and carries on.
    std::panic::set_hook(Box::new(|info| log::error!("Unexpected error: {info}")));
    log::info!("Starting Tin Pan {}", tinpan_core::version());
    signin::prepare_browser_profile();
    let _ = wxdragon::main(|_| {
        #[cfg(debug_assertions)]
        if let Some(scene) = gallery::scene() {
            let config = gallery::settings();
            colours::apply(&config.current.colours);
            open(config, Network::offline(), |app| gallery::start(&app.frame, scene));
            return;
        }
        let config = ConfigStore::open();
        use_language(&config.current.language, &sys_locale::get_locale().unwrap_or_default());
        colours::apply(&config.current.colours);
        // One Tin Pan at a time: a second start brings the open one forward and ends.
        let single = match instance::start() {
            instance::Start::First(checker, server) => (checker, server),
            instance::Start::AnotherIsOpen { asked } => {
                let frame = Frame::builder().with_title("Tin Pan").with_size(Size::new(1, 1)).build();
                if !asked {
                    MessageDialog::builder(&frame, &t("Tin Pan is already running."), "Tin Pan").with_style(MessageDialogStyle::OK | MessageDialogStyle::IconInformation).build().show_modal();
                }
                frame.close(true);
                return;
            }
        };
        // They have to live as long as Tin Pan does.
        std::mem::forget(single);
        open(config, Network::start(), |app| {
            app.start();
            app.after_startup_updates();
            updates::start_repeat_timer(&app.frame);
        });
    });
    // Stems being made leave big files behind when they're cut off.
    net::stems::close();
}

/// Makes the main window and the app behind it, then does `begin` with it.
fn open(config: ConfigStore, net: Network, begin: impl FnOnce(&mut App)) {
    let frame = Frame::builder().with_title("Tin Pan").with_size(Size::new(1040, 760)).build();
    // Small enough for half a screen; any smaller and the buttons under the tabs would be cut off.
    frame.set_min_size(frame.from_dip(Size::new(860, 520)));
    wxdragon::app::set_top_window(&frame);
    frame.set_menu_bar(commands::menu_bar());
    windows::set_main(&frame);
    windows::set_icon(&frame);

    let pages::Layout { notebook, sections, search_box, strip, account, settings } = pages::build(&frame, config.current.audio.default_volume, &config.current);
    speech::init(&notebook);
    speech::set_level(&config.current.speech_level);

    search_box.on_text_enter(move |_| with_app(App::search));
    // Escape clears the search, if there is one, as in Tin Pan 1; otherwise it steps back as anywhere. The
    // key hook, as the page's dialog handling takes Escape before the box's own key-down.
    search_box.on_char_hook(move |event| {
        if let WindowEventData::Keyboard(ref key) = event
            && key.get_key_code() == Some(WXK_ESCAPE)
            && with_app_value(App::has_search).unwrap_or(false)
        {
            with_app(App::clear_search);
            event.skip(false);
        } else {
            event.skip(true);
        }
    });
    // The media keys (Play/Pause, Stop, Previous, Next) while Tin Pan is in front, as in Tin Pan 1, and
    // Shift+F6 back through Tin Pan's windows (F6 is the View menu's shortcut).
    frame.on_char_hook(|event| {
        let WindowEventData::Keyboard(ref key) = event else { return };
        let code = key.get_key_code().unwrap_or(0);
        if (WXK_MEDIA_NEXT_TRACK..=WXK_MEDIA_PLAY_PAUSE).contains(&code)
            && let Some(action) = commands::playback_key(code, false, false, false)
        {
            with_app(|app| app.run_from_button(action));
            event.skip(false);
        } else if code == WXK_F6 && key.shift_down() && !key.control_down() && !key.alt_down() {
            with_app(|app| app.next_window_from(None, true));
            event.skip(false);
        } else {
            event.skip(true);
        }
    });
    frame.on_menu_selected(|event| {
        let id = event.get_id();
        // A pop-up menu's choice comes while the app is still busy showing it: it's kept, and the
        // code that showed the menu runs it once the menu has closed (popup_menu_and_run).
        if app_busy() {
            MENU_PICKED.set(Some(id));
        } else {
            with_app(|app| app.menu(id));
        }
    });
    // The menus fit the selected song (Like or Remove like, say) and what's on. Arrowing keeps them up to date;
    // opening one does too, for a selection that a loaded list, a new tab or a moved song changed.
    frame.on_menu_opened(|event| {
        with_app(|app| app.update_menus());
        event.skip(true);
    });

    // Notices when a song has played to its end, to start the next one.
    let timer = Timer::new(&frame);
    timer.on_tick(|_| with_app(|app| { app.read_network(); app.check_sleep_timer(); app.check_song_ended(); app.show_state(); }));
    timer.start(500, false);
    // The timer has to live as long as the window.
    std::mem::forget(timer);
    let watch_timer = Timer::new(&frame);
    watch_timer.on_tick(|_| with_app(App::check_watched));
    watch_timer.start(watching::WATCH_EVERY.as_millis() as i32, false);
    std::mem::forget(watch_timer);
    let update_timer = updates::startup_timer(&frame);
    let live_timer = Timer::new(&frame);
    live_timer.on_tick(|_| with_app(App::live_tick));
    live_timer.start(live::LIVE_EVERY_MS, false);
    std::mem::forget(live_timer);
    let view_timer = Timer::new(&frame);
    view_timer.on_tick(|_| with_app(App::load_pending_view));

    frame.show(true);
    updates::bring_to_front_after_update(&frame);
    sections[LIBRARY].list.set_focus();
    let (player, output_unusable) = Player::new(config.current.audio.default_volume, &config.current.audio.output_device);
    let mut app = App {
        frame,
        notebook,
        sections,
        search_box,
        strip,
        search: None,
        say_before_count: None,
        net,
        player,
        config,
        next_cursor: None,
        has_more: false,
        loading_more: false,
        wanted: None,
        playing: None,
        playing_from: ViewKey::Library,
        resume: None,
        autoplay_pending: false,
        kept: VecDeque::new(),
        fetching_ahead: HashSet::new(),
        signed_in: false,
        user_name: String::new(),
        sign_in_window: None,
        billing: None,
        personalization: None,
        pages_for_next: 0,
        waiting_for_next: None,
        not_interested: HashSet::new(),
        pending_view: None,
        view_timer,
        create: None,
        personas: Vec::new(),
        workspaces: Vec::new(),
        create_choices: Default::default(),
        watching: Default::default(),
        checking_watched: false,
        watch_failures: 0,
        form_boxes: HashMap::new(),
        last_form_box: 0,
        create_words_before: None,
        account,
        settings,
        notifications: Vec::new(),
        on_second_output: false,
        sleep_timer: None,
        output_names: Default::default(),
        updating: false,
        update_asked: false,
        update_timer,
        update_schedule: tinpan_core::periodic::PeriodicCheck::new(std::time::Instant::now(), tinpan_core::periodic::CHECK_EVERY),
        pending_message: None,
        resume_at: None,
        web_song: None,
        live_for: None,
        live_cursor: None,
        live_say_none: false,
        any_audio_wanted: None,
        any_audio_unsent: HashMap::new(),
        making_stems: None,
    };
    app.settings_show_outputs();
    if output_unusable {
        speech::say_error(&outputs::fell_back(&app.main_output()));
    }
    begin(&mut app);
    app.show_state();
    APP.set(Some(ManuallyDrop::new(app)));
}

impl App {
    fn start(&mut self) {
        match secrets::load_sign_in(&self.config.current.user) {
            Some(cookies) => {
                speech::say_quietly(&t("Tin Pan ready. Press F1 for help."));
                self.net.send(Command::SignIn { cookies, device_id: self.config.current.user.device_id.clone(), fresh: false });
            }
            None => {
                speech::say_quietly(&t("Tin Pan ready."));
                self.offer_sign_in(false);
            }
        }
    }

    fn menu(&mut self, id: i32) {
        if let Some(action) = commands::action_for(id) {
            self.run(action);
        }
        // Answers that came while a window of Tin Pan's was open couldn't wake it; read them now.
        self.read_network();
    }

    /// A page button: the same command as its menu entry.
    pub(crate) fn run_from_button(&mut self, action: Action) {
        self.run(action);
        self.read_network();
    }

    /// The volume slider (0 to 100), kept like F11 and F12 keep it.
    pub(crate) fn set_volume_from_slider(&mut self, value: i32) {
        self.player.set_volume(value as f32 / 100.0);
        self.config.current.audio.default_volume = self.player.volume();
        self.save_settings();
    }

    /// A tab came forward: its view loads the first time, as Tin Pan 1's Trending did.
    pub(crate) fn tab_shown(&mut self, tab: usize) {
        if tab == views::SETTINGS {
            // Outputs plugged in or out since are shown.
            self.settings_show_outputs();
        }
        if tab >= self.sections.len() {
            return;
        }
        let view = self.sections[tab].view();
        if view.needs_loading() {
            let first_time = !view.loaded;
            self.load_view(tab, first_time);
        }
        self.selection_changed();
    }

    /// Delete in a song list: out of the playlist when a playlist is shown, otherwise to the trash (as in Tin Pan 1).
    /// In Downloaded songs it leaves the file, and the song on Suno, alone.
    pub(crate) fn delete_key(&mut self) {
        if matches!(self.shown().key, ViewKey::Playlist(_)) {
            self.remove_from_playlist();
        } else if self.shown().key == ViewKey::Queue {
            self.remove_from_queue();
        } else if self.shown().key == ViewKey::Downloaded {
            speech::say(&t("Tin Pan doesn't delete downloaded files."));
        } else {
            self.trash();
        }
    }

    /// Ctrl+Up and Ctrl+Down in a song list: they move songs in a playlist.
    pub(crate) fn playlist_key(&mut self, delta: i64) {
        if matches!(self.shown().key, ViewKey::Playlist(_)) {
            self.move_in_playlist(delta);
        }
    }

    fn run(&mut self, action: Action) {
        match action {
            Action::PlayPause => self.play_pause(),
            Action::Stop => self.stop(),
            Action::Previous => self.step_on(-1, false),
            Action::Next => self.step_on(1, false),
            Action::Back => {
                self.seek(-SEEK_SECONDS);
            }
            Action::Forward => {
                self.seek(SEEK_SECONDS);
            }
            Action::BackPercent => self.seek_percent(-0.1),
            Action::ForwardPercent => self.seek_percent(0.1),
            Action::Restart => {
                if self.playing.is_some() {
                    self.player.seek_by(-f64::MAX);
                    speech::say(&t("From the start."));
                }
            }
            Action::NowPlaying => self.now_playing(),
            Action::VolumeDown => self.change_volume(-VOLUME_STEP),
            Action::VolumeUp => self.change_volume(VOLUME_STEP),
            Action::Slower => self.set_playback_speed(self.player.speed() - net::speed::STEP),
            Action::Faster => self.set_playback_speed(self.player.speed() + net::speed::STEP),
            Action::NormalSpeed => self.set_playback_speed(net::speed::NORMAL),
            Action::SleepTimer => self.choose_sleep_timer(),
            Action::Play => self.play_selected(),
            Action::Details => self.with_song_here(|app, song| dialogs::show_document(&app.frame, &song.display_title(), &t("Details"), &song.details_text())),
            Action::Information => self.with_song_here(|app, song| dialogs::show_lines(&app.frame, &song.display_title(), &t("Information"), &song.info_lines())),
            Action::Lyrics => self.with_song_here(|app, song| {
                if app.on_suno_or_say(&song) {
                    app.net.send(Command::Lyrics { clip: Box::new(song) });
                }
            }),
            Action::Like => self.react(true),
            Action::Dislike => self.react(false),
            Action::CopyLink => self.with_song_here(|app, song| {
                if app.on_suno_or_say(&song) {
                    copy_and_say(&song.web_link(), t("Link copied."));
                }
            }),
            Action::Trash => self.trash(),
            Action::RemoveFromPlaylist => self.remove_from_playlist(),
            Action::MoveUp => self.move_in_playlist(-1),
            Action::MoveDown => self.move_in_playlist(1),
            Action::ShareLink => self.with_song(|app, song| app.net.send(Command::ShareLink { clip_id: song.id })),
            Action::Download => self.download(),
            Action::DownloadMp3 => self.download_as("mp3"),
            Action::DownloadWav => self.download_as("wav"),
            Action::DownloadVideo => self.download_as("mp4"),
            Action::CleanUpDownload => self.clean_up_download(),
            Action::CheckWatermark => self.check_watermark(),
            Action::StripWatermark => self.strip_watermark(),
            Action::TempoAndKey => self.tempo_and_key(),
            Action::SearchStyles => self.search_community_styles(),
            Action::ExportCsv => self.export_catalog(false),
            Action::ExportJson => self.export_catalog(true),
            Action::BatchEdit => self.batch_edit_marked(),
            Action::DownloadAll => {
                if self.signed_in_or_say() {
                    self.download_all();
                }
            }
            Action::Edit => self.edit_details(),
            Action::AddToPlaylist => self.add_to_playlist(),
            Action::NotInterested => self.with_song(|app, song| {
                let mark = !app.not_interested.contains(&song.id);
                app.net.send(Command::Change { clip_id: song.id, change: Change::NotInterested(mark) });
            }),
            Action::DeleteForever => self.delete_forever(),
            Action::Mark => self.toggle_mark(),
            Action::MarkAll => self.mark_all(),
            Action::ClearMarks => {
                if !self.clear_marks() {
                    speech::say(&t("No songs are marked."));
                }
            }
            Action::Visibility => self.with_song(|app, song| {
                app.net.send(Command::Change { clip_id: song.id, change: Change::Public(!song.is_public) });
            }),
            Action::Remixes => self.with_song(|app, song| {
                let allow = song.metadata.as_ref().and_then(|m| m.can_remix) == Some(false);
                app.net.send(Command::Change { clip_id: song.id, change: Change::RemixAllowed(allow) });
            }),
            Action::Refresh => self.refresh_shown(),
            Action::Search => {
                self.show_tab(LIBRARY);
                self.search_box.set_focus();
                self.search_box.select_all();
            }
            Action::SearchNow => self.search(),
            Action::ClearSearch => self.clear_search(),
            Action::Filters => {
                if self.signed_in_or_say() {
                    self.net.send(Command::Workspaces { for_filters: true });
                }
            }
            Action::NewPlaylist => self.new_playlist(),
            Action::RenamePlaylist => self.rename_playlist(),
            Action::DeletePlaylist => self.delete_playlist(),
            Action::ShowLibrary => self.show_tab(LIBRARY),
            Action::ShowDiscover => self.show_tab(DISCOVER),
            Action::NewSong => self.open_create(),
            Action::ChooseOutput => self.choose_output(),
            Action::ChooseSecondOutput => self.choose_second_output(),
            Action::ToggleOutput => self.toggle_output(),
            Action::CheckForUpdates => self.check_for_updates(true),
            Action::AllCommands => self.all_commands(),
            Action::SpeakEverything => self.set_speech_level(speech::EVERYTHING),
            Action::SpeakAskedFor => self.set_speech_level(speech::ASKED_FOR),
            Action::SpeakErrorsOnly => self.set_speech_level(speech::ERRORS_ONLY),
            Action::ReportProblem => self.send_report(true),
            Action::SuggestFeature => self.send_report(false),
            Action::Contact => contact::show_contact(&self.frame),
            Action::Donate => contact::show_donate(&self.frame),
            Action::Licenses => self.licenses(),
            Action::About => self.about(),
            Action::Resume => self.resume(),
            Action::LiveLyrics => self.toggle_live_lyrics(),
            Action::AllLyricLines => self.toggle_all_lyric_lines(),
            Action::UploadSong => self.upload_song(),
            Action::UploadToAnyAudio => self.upload_to_any_audio(),
            Action::Personas => self.personas(),
            Action::ItsStems => self.its_stems(),
            Action::Family => self.family(),
            Action::SongCredits => self.credits(),
            Action::CreatorPlaylists => self.creator_playlists(),
            Action::ShowRemixes => self.toggle_show_remixes(),
            Action::CoverPicture => self.cover_picture(),
            Action::OpenList => self.open_chosen_view(),
            Action::PlaylistCover => self.playlist_cover(),
            Action::MakeAlbum => self.make_album(),
            Action::DeleteList => self.delete_view(),
            Action::CreatorInfo => self.creator_info(),
            Action::CustomModels => self.custom_models(),
            Action::LyricsMashup => self.lyrics_mashup(),
            Action::MarkNotificationsRead => self.mark_notifications_read(),
            Action::Extend => self.extend(),
            Action::Cover => self.cover(),
            Action::Remaster => self.remaster(),
            Action::Inspire => self.inspire(),
            Action::ReusePrompt => self.reuse_prompt(),
            Action::WholeSong => self.whole_song(),
            Action::Stems => self.stems(),
            Action::TwelveStems => self.twelve_stems(),
            Action::StemsHere => self.stems_here(),
            Action::SongAroundStem => self.song_around_stem(),
            Action::JoinInStudio => self.join_in_studio(),
            Action::MyTaste => self.my_taste(),
            Action::ReplaceSection => self.replace_section(),
            Action::Mashup => self.mashup(),
            Action::Sample => self.sample(),
            Action::PullOutPart => self.pull_out_part(),
            Action::AddVocals => self.add_vocals(),
            Action::AddInstrumental => self.add_instrumental(),
            Action::ChangeSpeed => self.change_speed(),
            Action::Reverse => self.reverse(),
            Action::Crop => self.crop(),
            Action::Fade => self.fade(),
            Action::MakeVideo => self.make_video(),
            Action::MakePersona => self.make_persona(),
            Action::NextWindow => self.next_window_from(None, false),
            Action::Similar => self.similar(),
            Action::Creator => self.creator_of_song(),
            Action::CoversAndRemixes => self.remixes(),
            Action::Original => self.original(),
            Action::ShowComments => self.show_comments(),
            Action::WriteComment => self.write_comment(),
            Action::Explore => self.open_list(DISCOVER, &ViewKey::Explore),
            Action::Following => self.open_list(DISCOVER, &ViewKey::Following),
            Action::FindCreator => self.find_creator(),
            Action::OpenLink => self.open_link(),
            Action::SearchSuno => self.search_suno(),
            Action::UpNext => self.open_list(DISCOVER, &ViewKey::Queue),
            Action::AddToQueue => self.add_to_queue(false),
            Action::PlayNext => self.add_to_queue(true),
            Action::ClearQueue => self.clear_queue(),
            Action::ListenForCredits => self.listen_for_credits(),
            Action::MakeVoice => self.make_voice(),
            Action::MakeSpeech => self.make_speech(),
            Action::MakeSounds => self.make_sounds(),
            Action::ListenHistory => self.listen_history(),
            Action::DownloadedSongs => self.open_list(LIBRARY, &ViewKey::Downloaded),
            Action::YourHooks => self.hooks(false),
            Action::LikedHooks => self.hooks(true),
            Action::TrashedPlaylists => self.trashed_playlists(),
            Action::ListenStats => self.listen_stats(),
            Action::Contests => self.open_list(DISCOVER, &ViewKey::Contests),
            Action::Trending => self.open_list(DISCOVER, &ViewKey::Trending),
            Action::Repeat => speech::repeat_last(),
            Action::History => {
                let history = speech::history();
                if history.is_empty() {
                    speech::say_error(&t("No messages yet."));
                } else {
                    dialogs::show_lines(&self.frame, &t("Message history"), &t("Newest first"), &history);
                }
            }
            Action::Exit => {
                self.frame.close(true);
            }
            Action::ShowAccount => self.show_tab(views::ACCOUNT),
            Action::Settings => self.show_tab(views::SETTINGS),
            Action::Credits => self.read_account(AccountText::Credits),
            Action::PlanText => self.read_account(AccountText::Plan),
            Action::SignIn => self.sign_in(),
            Action::SignOut => self.sign_out(),
            Action::Help => self.context_help(),
        }
    }

    /// F5: the view on screen, from Suno again.
    fn refresh_shown(&mut self) {
        let page = usize::try_from(self.notebook.selection()).unwrap_or(0);
        if page == LIBRARY && self.shown().key == ViewKey::Downloaded {
            return self.load_downloaded(true);
        }
        if !self.signed_in_or_say() {
            return;
        }
        match page {
            // The Account tab: the plan, said, and the notifications.
            views::ACCOUNT => {
                self.net.send(Command::Account { say: Some(AccountText::Credits) });
                self.load_notifications(false);
                return;
            }
            views::SETTINGS => {
                self.settings_show_outputs();
                return;
            }
            _ => {}
        }
        let tab = self.tab();
        if matches!(self.shown().key, ViewKey::Playlist(_)) {
            self.net.send(Command::Playlists { asked: false });
        }
        self.load_view(tab, true);
    }

    fn read_network(&mut self) {
        while let Some(response) = self.net.next_response() {
            self.respond(response);
        }
    }

    fn respond(&mut self, response: Response) {
        match response {
            Response::SignedIn { user_name, fresh } => {
                self.signed_in = true;
                if let Some(cookies) = fresh {
                    secrets::save_sign_in(&mut self.config.current.user, Some(&cookies));
                    self.config.current.user.clear_browser_on_next_sign_in = false;
                    self.save_settings();
                    if let Some(window) = self.sign_in_window.take() {
                        window.close();
                    }
                    self.list().set_focus();
                    speech::say(&if user_name.is_empty() { t("Signed in.") } else { tf("Signed in as {0}.", &[&user_name]) });
                }
                let title = if user_name.is_empty() { t("Tin Pan - signed in") } else { format!("Tin Pan - {user_name}") };
                self.frame.set_title(&title);
                self.show_sign_in_status(Some(&user_name));
                self.user_name = user_name;
                self.load_notifications(false);
                self.load_library();
                self.net.send(Command::Playlists { asked: false });
                self.net.send(Command::Account { say: None });
                self.net.send(Command::Personas);
                self.net.send(Command::Workspaces { for_filters: false });
            }
            // Cookies from a page that isn't signed in yet: the window keeps waiting.
            Response::SignInFailed { error, fresh: true } => log::info!("Sign-in cookies not accepted yet: {error}"),
            Response::SignInFailed { error: Error::SignInRequired(message), fresh: false } => {
                secrets::save_sign_in(&mut self.config.current.user, None);
                self.save_settings();
                log::info!("Saved sign-in is no longer valid: {message}");
                self.offer_sign_in(true);
            }
            Response::Failed(Error::SignInRequired(message)) if self.signed_in => {
                log::warn!("{message}");
                self.sign_in_ended();
            }
            Response::SignInFailed { error: e, .. } | Response::Failed(e) => {
                log::warn!("{e}");
                speech::say_error(&e.to_string());
            }
            Response::LibraryFailed { more } if more => self.next_page_failed(),
            Response::LibraryFailed { .. } => {}
            Response::Notifications { list, say } => self.notifications_loaded(list, say),
            Response::NotificationsRead => self.notifications_read(),
            Response::VideoReady { clip_id, url } => self.video_ready(&clip_id, url),
            Response::UpdateChecked { result, manual } => self.update_checked(result, manual),
            Response::MessageChecked(result) => self.message_checked(result),
            Response::ReportSent { kind, number } => self.report_sent(kind, number),
            Response::TimedLyrics { clip_id, words } => self.live_lyrics_loaded(&clip_id, &words),
            Response::PersonaList { list, personas } => self.persona_list_loaded(list, personas),
            Response::PendingModels(pending) => self.custom_models_loaded(pending),
            Response::ModelBases(bases) => self.train_model_form(bases),
            Response::TooFewSongs(count) => self.too_few_songs(count),
            Response::Mashup { text, form } => self.mashup_done(&text, form),
            Response::Uploaded { clip, title, details_saved } => self.song_uploaded(*clip, &title, details_saved),
            Response::AnyAudioTags { clip, tags } => self.any_audio_form(*clip, tags),
            Response::AnyAudioUploaded { upload, link } => self.any_audio_uploaded(*upload, link),
            Response::StemsMade { title, made } => self.stems_made(&title, made),
            Response::SayError(text) => speech::say_error(&text),
            // Another song started meanwhile isn't cut short.
            Response::ResumeSong(clip) if self.resume_at.as_ref().is_some_and(|(id, _)| *id == clip.id) => self.play(*clip),
            Response::ResumeSong(_) => {}
            Response::UpdateDownloaded(result) => self.update_downloaded(result),
            // A page asked for before signing out is dropped.
            Response::Library { page, more } if self.signed_in => self.show_page(page, more),
            Response::Library { .. } => {}
            // The phone apps' own lists; nothing here asks for one.
            Response::ListPage { .. } => {}
            Response::Song { clip, data, ahead } => self.song_arrived(*clip, data, ahead),
            Response::SongFailed { clip, error } => self.song_failed(*clip, error),
            Response::AheadFailed { clip } => {
                self.fetching_ahead.remove(&clip.id);
                // If it was asked for meanwhile, ask again as an ordinary fetch, so a failure is said.
                if self.wanted.as_ref() == Some(&clip.id) {
                    self.net.send(Command::FetchSong { clip, ahead: false });
                }
            }
            Response::Reacted { clip_id, state, asked } => self.reacted(&clip_id, state.as_deref(), asked),
            Response::Trashed { clip_ids, trashed } => self.trashed(&clip_ids, trashed),
            Response::DeletedForever { clip_ids } => self.deleted_forever(&clip_ids),
            Response::Lyrics { clip, text } => self.lyrics_loaded(&clip, &text),
            Response::Changed { clip_id, change } => self.changed(&clip_id, change),
            Response::ShareLink(link) => copy_and_say(&link, t("Share link copied.")),
            Response::Account { info, personalization, say } => self.account_loaded(info, personalization, say),
            Response::Downloaded { clip, through_suno } => self.downloaded(&clip, through_suno),
            Response::DownloadFailed { clip, format, path, error, offer, clean } => self.download_failed(*clip, format, path, &error.to_string(), offer, clean),
            Response::Cleaned { title, result, .. } => self.cleaned(&title, result),
            Response::TempoAndKey { title, found } => speech::say(&found.line(&title)),
            Response::WatermarkChecked { verdict } => self.watermark_checked(verdict),
            Response::WatermarkStripped { title, copy, .. } => self.watermark_stripped(&title, copy),
            Response::CommunityStyles { term, styles } => self.community_styles_loaded(&term, &styles),
            Response::BatchMetadataEdited { updated } => self.batch_metadata_edited(updated),
            // Download all says this way how far it is.
            Response::Progress(text) => {
                speech::say_quietly(&text);
                self.downloads_changed();
            }
            Response::Workspaces { list, for_filters } => self.workspaces_loaded(list, for_filters),
            Response::Playlists { list, .. } => self.playlists_loaded(list),
            Response::PlaylistSongs { playlist_id, songs, announce } => self.playlist_songs_loaded(&playlist_id, songs, announce),
            Response::Trending { songs, announce } => self.list_loaded(&ViewKey::Trending, songs, announce),
            Response::PlaylistMade(playlist) => self.playlist_made(&playlist),
            Response::PlaylistRenamed => self.playlist_renamed(),
            Response::PlaylistTrashed { playlist_id, name } => self.playlist_trashed(playlist_id, &name),
            Response::TrashedPlaylists(list) => self.trashed_playlists_loaded(list),
            Response::PlaylistRestored { name } => self.playlist_restored(&name),
            Response::ListenStats(stats) => self.listen_stats_loaded(&stats),
            Response::AddedToPlaylist { playlist, clip_ids } => self.added_to_playlist(playlist, &clip_ids),
            Response::LibraryList { recent, songs, announce } => self.list_loaded(if recent { &ViewKey::Recent } else { &ViewKey::Liked }, songs, announce),
            Response::Following { songs, announce } => self.list_loaded(&ViewKey::Following, songs, announce),
            Response::Explore { shelves, announce } => self.explore_loaded(shelves, announce),
            Response::Contests { contests, songs, announce } => self.contests_loaded(contests, songs, announce),
            Response::Autoplay(result) => self.autoplay_loaded(result),
            Response::ListenProfile(known) => self.listen_profile(known.map(|p| *p)),
            Response::ListenTask { task, songs, check_due, said } => self.listen_task(*task, songs, check_due, &said),
            Response::ListenCheck { task_id, answers, listened } => self.listen_check(task_id, answers, listened),
            Response::VoicePhrase { singing, phrase, details, attempt } => self.voice_phrase(*singing, *phrase, *details, attempt),
            Response::ResultList { title, songs, with_creator, creator } => self.open_result(title, songs, with_creator, creator.map(|c| *c)),
            Response::Credits { clip, sources, count, capped } => self.credits_loaded(&clip, &sources, count, capped),
            Response::CreatorPlaylists(page) => self.creator_playlists_loaded(&page),
            Response::ShowRemixes { clip_id, show } => self.show_remixes_changed(&clip_id, show),
            Response::SongCovered { clip_id, url, said } => self.song_covered(&clip_id, url, &said),
            Response::Comments { clip, comments } => self.comments_loaded(&clip, &comments),
            Response::Say(text) => speech::say(&text),
            Response::Personas(list) => self.personas_loaded(list),
            Response::CaptchaNeeded { request, provider, model_takes_voice, job } => self.captcha_needed(*request, provider, model_takes_voice, job),
            Response::SongsStarted { clips, job } => self.songs_started(clips, job),
            Response::CoverLyrics { clip, lyrics } => self.cover_form(*clip, lyrics),
            // Only the Create window writes lyrics and has drafts, so these say no more about who asked.
            Response::LyricsWritten { title, text, .. } => self.lyrics_written(title, text),
            Response::Family { clip, family } => self.family_loaded(&clip, &family),
            Response::MyTaste(summary) => self.my_taste_loaded(summary),
            Response::SongsChecked(result) => self.watched_checked(result),
            Response::StyleBoosted { style, form } => self.style_boosted(style, form),
            Response::StyleIdeas { ideas, form } => self.style_ideas_loaded(ideas, form),
            Response::Cowritten { text, form } => self.cowritten(text, form),
            Response::LyricsDrafts { drafts, .. } => self.lyrics_drafts_loaded(drafts),
            Response::DraftText { draft, text, .. } => self.draft_text_loaded(draft, text),
            Response::RemovedFromPlaylist { playlist_id, clip_ids } => self.removed_from_playlist(&playlist_id, &clip_ids),
            // Moved here already, when the key was pressed.
            Response::MovedInPlaylist => {}
            // Saved only while signed in: a rotation that arrives just after signing out mustn't sign you back in.
            Response::CookiesRotated(cookies) if self.signed_in => {
                secrets::save_sign_in(&mut self.config.current.user, Some(&cookies));
                self.save_settings();
            }
            Response::CookiesRotated(_) => {}
        }
    }

    fn save_settings(&self) {
        if let Err(e) = self.config.save() {
            log::error!("Couldn't save settings: {e}");
        }
    }
}
