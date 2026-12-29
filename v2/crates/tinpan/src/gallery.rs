//! Only in debug builds: Tin Pan signed in to a made-up account, with no network, no speech and settings of its
//! own, showing one window, so pictures can be taken of it and its controls listed (which label comes before which
//! control, say) without an account and without touching the real settings. TINPAN_GALLERY names the window; see
//! `show` for the names. Nothing here is in a release build.

use serde_json::{Value, json};
use tinpan_core::billing::BillingInfo;
use tinpan_core::clip::SunoClip;
use tinpan_core::config::ConfigStore;
use tinpan_core::create::{LyricsDraft, Persona};
use tinpan_core::discover::{Comment, CreatorPage, CreditedSong, ExploreShelf, Notification};
use tinpan_core::family::{Ancestor, Family};
use tinpan_core::listen::{Answer, Choice as Pick, Question, Song, Task};
use tinpan_core::personas::{ModelBase, PendingModel, PersonaDetails, PersonaList};
use tinpan_core::playlist::Playlist;
use tinpan_core::update::{UpdateInfo, Version};
use wxdragon::prelude::*;

use crate::commands::Action;
use crate::net::Response;
use crate::{App, views, with_app};

/// The window asked for, if any.
pub fn scene() -> Option<String> {
    std::env::var("TINPAN_GALLERY").ok().filter(|s| !s.is_empty())
}

/// Settings of the gallery's own, in the temporary folder, so the real ones are never read or written; with the
/// language in TINPAN_GALLERY_LANGUAGE, or English, and the colours in TINPAN_GALLERY_COLOURS, or light ones.
pub fn settings() -> ConfigStore {
    let mut config = ConfigStore::at(std::env::temp_dir().join(format!("tinpan-gallery-{}.json", std::process::id())));
    if let Ok(language) = std::env::var("TINPAN_GALLERY_LANGUAGE") {
        config.current.language = language;
    }
    config.current.colours = std::env::var("TINPAN_GALLERY_COLOURS").unwrap_or_else(|_| "Light".into());
    tinpan_core::i18n::use_language(&config.current.language, "en");
    config
}

const TITLES: [(&str, &str, f64); 14] = [
    ("Copper Wire Lullaby", "indie folk, fingerpicked guitar, soft female vocals", 214.0),
    ("Night Bus to Galați", "synthwave, driving bass, nostalgic", 187.0),
    ("Rain on a Tin Roof", "ambient, field recordings, piano", 305.0),
    ("Neighbour's Dog at 4 AM", "punk rock, shouted vocals, fast", 118.0),
    ("Slow Elevator", "bossa nova, brushed drums, upright bass", 241.0),
    ("Salt and Static", "trip hop, vinyl crackle, breathy vocals", 263.0),
    ("Half Past the Harbour", "sea shanty, accordion, group vocals", 176.0),
    ("Paper Boats", "chamber pop, strings, warm male vocals", 229.0),
    ("Overtime", "boom bap, dusty samples, storytelling", 198.0),
    ("Overtime", "boom bap, dusty samples, storytelling", 201.0),
    ("Mountain Radio", "bluegrass, banjo, close harmony", 154.0),
    ("Glass Orchard", "progressive rock, odd meters, mellotron", 402.0),
    ("Last Train, First Light", "lo-fi, mellow keys, no drums", 139.0),
    ("Untangled", "acoustic pop, handclaps, bright", 192.0),
];

fn song(i: usize, theirs: bool) -> SunoClip {
    let (title, tags, seconds) = TITLES[i % TITLES.len()];
    let maker = ["Marta K.", "Dusty Rhodes", "Ola and the Tides", "BrassMonkey", "Ionuț"][i % 5];
    let value = json!({
        "id": format!("{}{i:07}-aaaa-bbbb-cccc-000000000000", if theirs { "d" } else { "e" }),
        "title": title, "status": if !theirs && i == 0 { "queued" } else { "complete" }, "model_name": "chirp-junco",
        "audio_url": "https://example.com/song.mp3", "created_at": "2026-12-20T18:04:00Z",
        "is_public": i.is_multiple_of(3), "play_count": 12 * i, "upvote_count": i, "is_liked": i % 4 == 1,
        "handle": if theirs { maker.to_lowercase().replace([' ', '.'], "") } else { "tinpan".to_string() },
        "display_name": if theirs { maker } else { "Tin Pan" },
        "metadata": { "duration": seconds, "tags": tags, "prompt": "[Verse 1]\nCopper wire, copper moon\nHum me something out of tune\n\n[Chorus]\nLa la, the kettle sings\nLa la, on copper strings", "type": if i == 7 { "concat" } else { "gen" }, "has_stem": i == 5, "can_remix": true }
    });
    SunoClip::from_value(&value).expect("the gallery's song reads")
}

fn songs(count: usize, theirs: bool) -> Vec<SunoClip> {
    (0..count).map(|i| song(i, theirs)).collect()
}

fn plan() -> BillingInfo {
    let model = |key: &str, name: &str, default: bool| json!({ "external_key": key, "name": name, "is_default_model": default, "can_use": true, "capabilities": ["all"], "features": ["create_control_sliders", "mumble_mode"], "major_version": 6 });
    let mut models: Vec<Value> = vec![model("chirp-junco", "v6.1", true), model("chirp-hawk", "v6", false), model("chirp-fenix", "v5.5", false)];
    let mut own = model("chirp-custom:1", "Harbour songs", false);
    own["id"] = json!("m1");
    own["badges"] = json!(["custom"]);
    own["custom_model_base_model"] = json!("chirp-hawk");
    models.push(own);
    let premier = std::env::var("TINPAN_GALLERY_FREE").is_err();
    let value = json!({
        "total_credits_left": 8240, "credits": 200, "monthly_limit": 10000, "monthly_usage": 1960, "renews_on": "2027-01-09T00:00:00Z", "is_active": true,
        "plan": if premier { json!({ "name": "Premier plan", "plan_key": "premier" }) } else { json!({ "name": "Free plan", "plan_key": "free" }) },
        "accessible_features": [{ "name": "studio" }],
        "download_usage": { "current_period_downloads_limit": 60, "current_period_downloads_used": 12 },
        "free_cover_clips_remaining": 3, "free_remasters_remaining": 2,
        "models": models, "remaster_model_types": [model("chirp-halibut", "v6", true)],
        "audio_upload_limits": { "min": 6, "max": 480 }
    });
    BillingInfo::read(&value.to_string()).expect("the gallery's plan reads")
}

fn playlists() -> Vec<Playlist> {
    [("p1", "Road trip", 23), ("p2", "For Ana", 7), ("p3", "Instrumentals", 41), ("p4", "Harbour songs", 12)]
        .map(|(id, name, songs)| Playlist { id: id.into(), name: name.into(), description: String::new(), is_public: id == "p1", song_count: Some(songs) })
        .into()
}

/// A WAV file with this many seconds of nothing.
fn silence(seconds: u32) -> Vec<u8> {
    const RATE: u32 = 8_000;
    let size = seconds * RATE;
    let mut wav = Vec::with_capacity(size as usize + 44);
    wav.extend(b"RIFF");
    wav.extend((size + 36).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16_u32.to_le_bytes());
    // PCM, one channel, 8 bits a sample; 128 is silence.
    for number in [1_u16, 1] {
        wav.extend(number.to_le_bytes());
    }
    wav.extend(RATE.to_le_bytes());
    wav.extend(RATE.to_le_bytes());
    for number in [1_u16, 8] {
        wav.extend(number.to_le_bytes());
    }
    wav.extend(b"data");
    wav.extend(size.to_le_bytes());
    wav.resize(size as usize + 44, 128);
    wav
}

fn persona(id: &str, name: &str, is_voice: bool) -> PersonaDetails {
    PersonaDetails { id: id.into(), name: name.into(), description: "Warm, close to the microphone".into(), is_public: false, is_loved: id == "a", is_owned: true, is_trashed: false, is_voice, root_clip_id: Some("e1".into()), creator: None }
}

fn task() -> Task {
    let pick = |value: &str, label: &str| Pick { value: value.into(), label: label.into() };
    let question = |key: &str, label: &str, answer: Answer, allow_other: bool| Question { key: key.into(), label: label.into(), description: String::new(), answer, required: true, allow_other, shown_when: None };
    Task {
        id: "t1".into(),
        question: "Which song do you prefer?".into(),
        instructions: "Judge the whole song, not only the start.".into(),
        songs: ["a", "b"].map(|key| Song { key: key.into(), url: String::new() }).into(),
        questions: vec![
            question("prefer", "Which one do you prefer", Answer::One(vec![pick("a", "Song A"), pick("b", "Song B"), pick("neither", "Neither")]), false),
            question("why", "What made the difference", Answer::Many(vec![pick("vocals", "Vocals"), pick("melody", "Melody"), pick("mix", "Sound quality")]), true),
            question("notes", "Anything else", Answer::Text, false),
        ],
        min_listen_seconds: 30,
        credits: Some(5.0),
    }
}

impl App {
    /// Signs in to the made-up account and fills the lists.
    fn fill_gallery(&mut self) {
        self.respond(Response::SignedIn { user_name: "Tin Pan".into(), fresh: None });
        self.respond(Response::Account { info: Ok(Box::new(plan())), personalization: Some(true), say: None });
        self.respond(Response::Personas(vec![Persona { id: "a".into(), name: "Marta, low".into() }, Persona { id: "b".into(), name: "Harbour choir".into() }]));
        self.respond(Response::Workspaces {
            list: vec![
                tinpan_core::api::Workspace { id: "default".into(), name: "My Workspace".into(), songs: Some(214) },
                tinpan_core::api::Workspace { id: "w2".into(), name: "Album drafts".into(), songs: Some(18) },
            ],
            for_filters: false,
        });
        self.respond(Response::Playlists { list: playlists(), asked: false });
        let mine = songs(14, false);
        if let Some(view) = self.find_view_mut(&views::ViewKey::Library) {
            view.songs = mine;
            view.loaded = true;
        }
        self.respond(Response::LibraryList { recent: false, songs: songs(6, true), announce: false });
        self.respond(Response::Trending { songs: songs(14, true), announce: false });
        let shelves = vec![ExploreShelf { title: "Staff picks".into(), songs: songs(5, true) }, ExploreShelf { title: "New and rising".into(), songs: songs(8, true) }];
        self.respond(Response::Explore { shelves, announce: false });
        let note = |message: &str, is_read| Notification { title: String::new(), message: message.into(), is_read };
        self.respond(Response::Notifications { list: vec![note("Marta K. liked Paper Boats", false), note("Dusty Rhodes started following you", false), note("Your weekly credits are here", true)], say: false });
        self.refresh_rows(quiet_list::Select::Start);
    }

    /// Opens the window called `name`: an action's name as `Action` spells it, a tab, or one of the answers below.
    fn show_gallery(&mut self, name: &str) {
        let clip = Box::new(song(7, false));
        match name {
            "library" => {}
            // A song playing, or paused, a third of the way in (a silent one), with others being made.
            "playing" | "paused" => {
                self.watching.extend(["m1", "m2"].map(|id| (id.to_string(), std::time::Instant::now())));
                self.has_more = true;
                if let Err(why) = self.player.play(silence(187)) {
                    log::error!("The gallery's song didn't play: {why}");
                }
                self.playing = Some(song(1, false));
                self.show_playing_cue();
                self.player.seek_by(64.0);
                if name == "paused" {
                    self.player.toggle_pause();
                }
            }
            // The downloaded songs, signed in, or signed out with one playing: some known from Suno, one by its file.
            "downloaded" | "downloaded-playing" => {
                let folder = std::env::temp_dir().join(format!("tinpan-gallery-{}-songs", std::process::id()));
                std::fs::create_dir_all(&folder).expect("the gallery's download folder");
                let mine = songs(8, false);
                let names = mine.iter().map(|song| tinpan_core::files::for_song(song.title.as_deref(), &song.id, "m4a"));
                let others = ["Paper Boats (e0000007) (clean).wav", "Kettle Song (0b1c2d3e).mp3"].map(str::to_string);
                for name in names.chain(others) {
                    std::fs::write(folder.join(name), silence(200)).expect("a song file of the gallery's");
                }
                self.config.current.audio.download_dir = folder.display().to_string();
                self.remember_downloads(&mine);
                if name == "downloaded" {
                    return self.run(Action::DownloadedSongs);
                }
                self.sign_out();
                self.run(Action::DownloadedSongs);
                self.play_selected();
                self.step_on(1, false);
                self.player.seek_by(64.0);
            }
            "signedout" => self.sign_out(),
            "empty" => {
                self.notifications_loaded(Vec::new(), false);
                self.show_tab(views::ACCOUNT);
            }
            "discover" => self.show_tab(views::DISCOVER),
            "account" => self.show_tab(views::ACCOUNT),
            "settings" => self.show_tab(views::SETTINGS),
            // Another category of the Settings page, by its place in the list.
            _ if name.starts_with("settings-") => {
                self.show_tab(views::SETTINGS);
                self.settings.show_category(name[9..].parse().unwrap_or(0));
            }
            "CoverForm" => self.respond(Response::CoverLyrics { clip, lyrics: Some(song(7, false).lyrics().unwrap_or("").to_string()) }),
            "CommentsList" => self.respond(Response::Comments {
                clip,
                comments: vec![Comment { author: "Ana".into(), text: "The strings in the second verse are lovely.".into(), likes: 3 }, Comment { author: "Dusty Rhodes".into(), text: "On repeat all week.".into(), likes: 0 }],
            }),
            "LyricsText" => self.respond(Response::Lyrics { text: song(7, false).lyrics().unwrap_or("").to_string(), clip }),
            "FamilyTree" => {
                let credited = |title: &str| CreditedSong { clip_id: Some("e1".into()), title: title.into(), creator: Some("Marta K.".into()), relationship: Some("cover".into()), deleted: false };
                self.respond(Response::Family { clip, family: Family { ancestors: vec![Ancestor { song: credited("Copper Wire Lullaby"), back: 1 }, Ancestor { song: credited("Kettle Song"), back: 2 }], children: songs(2, true), cut: false } });
            }
            "CreditsList" => {
                let credited = |title: &str| CreditedSong { clip_id: Some("e1".into()), title: title.into(), creator: Some("Marta K.".into()), relationship: Some("cover".into()), deleted: false };
                self.respond(Response::Credits { clip, sources: vec![credited("Copper Wire Lullaby")], count: Some(4), capped: false });
            }
            "CreatorPlaylistsList" => {
                let page = CreatorPage { handle: "martak".into(), display_name: "Marta K.".into(), playlists: playlists(), ..CreatorPage::default() };
                self.respond(Response::CreatorPlaylists(Box::new(page)));
            }
            "PersonaList" => self.respond(Response::PersonaList { list: PersonaList::Mine, personas: vec![persona("a", "Marta, low", false), persona("b", "My voice", true)] }),
            "CustomModelsList" => self.respond(Response::PendingModels(vec![PendingModel { id: "m2".into(), name: "Winter set".into() }])),
            "TrainModel" => self.respond(Response::ModelBases(vec![ModelBase { key: "chirp-hawk".into(), name: "v6".into(), is_default: true }])),
            "TrashedPlaylistsList" => self.respond(Response::TrashedPlaylists(playlists())),
            "StylesList" => self.respond(Response::CommunityStyles { term: "folk".into(), styles: ["indie folk", "folk rock", "dark folk, cello", "nordic folk", "folk punk"].map(str::to_string).into() }),
            "StyleIdeasList" => {
                self.open_create();
                self.respond(Response::StyleIdeas { ideas: ["dream pop, shimmering guitars", "afrobeat, horns", "baroque pop, harpsichord"].map(str::to_string).into(), form: 0 });
            }
            "LyricsDraftsList" => {
                self.open_create();
                let draft = |id: &str, title: &str| LyricsDraft { id: id.into(), title: title.into(), updated: None };
                self.respond(Response::LyricsDrafts { drafts: vec![draft("1", "Kettle song"), draft("2", "Harbour, take two")], form: 0 });
            }
            "FiltersForm" => self.respond(Response::Workspaces { list: self.workspaces.clone(), for_filters: true }),
            "ListenTask" => self.respond(Response::ListenTask { task: Box::new(task()), songs: vec![Vec::new(), Vec::new()], check_due: false, said: String::new() }),
            "ListenProfile" => self.respond(Response::ListenProfile(None)),
            "MyTasteText" => self.respond(Response::MyTaste(Some("You make warm, acoustic songs with close vocals, and you come back to folk and chamber pop. You like slow tempos and songs under four minutes.".into()))),
            "ListenStatsList" => {
                let stats = tinpan_core::listen::Stats { lifetime: Some(json!({ "tasks_completed": 42, "credits_earned": 210, "listening_seconds": 5400, "active_days": 9, "longest_streak_days": 4 })), rewards: None, leaderboard: None };
                self.respond(Response::ListenStats(Box::new(stats)));
            }
            "UpdateOffer" => {
                let info = UpdateInfo { version: Version::parse("9.0.0").expect("a version"), notes: "- The main window shows what's playing.\n- Fixed: a list could jump back to its start after a refresh.".into(), download_url: String::new(), signature_url: String::new(), page_url: String::new() };
                self.respond(Response::UpdateChecked { result: Ok(Some(info)), manual: true });
            }
            "AnyAudioForm" => {
                self.any_audio_wanted = Some(clip.id.clone());
                let tags = tinpan_core::anyaudio::Tags::read(r#"{"tags":[{"id":1,"name":"AI generated","description":"Made with an AI tool"},{"id":2,"name":"Music"},{"id":3,"name":"Explicit"},{"id":4,"name":"Podcast"}]}"#).expect("tags");
                self.respond(Response::AnyAudioTags { clip, tags: Ok(tags) });
            }
            _ => match crate::commands::COMMANDS.iter().find(|e| format!("{:?}", e.action) == name) {
                Some(entry) => {
                    // Finished songs only: the first in the list is still being made.
                    self.list().select(Some(&song(2, false).id));
                    if matches!(entry.action, Action::BatchEdit | Action::JoinInStudio | Action::Mashup) {
                        self.mark_all();
                    }
                    self.run(entry.action);
                }
                None => log::error!("Gallery: there's no window called {name}"),
            },
        }
    }
}

/// Fills the app and opens the window a moment after the main window is up. The process is ended from outside.
pub fn start(frame: &Frame, name: String) {
    let timer = Timer::new(frame);
    timer.on_tick(move |_| {
        with_app(App::fill_gallery);
        log::info!("Gallery: showing {name}");
        with_app(|app| app.show_gallery(&name));
    });
    timer.start(300, true);
    std::mem::forget(timer);
    #[cfg(windows)]
    if std::env::var("TINPAN_GALLERY_TABS").is_ok() {
        tab_through(frame);
    }
}

/// Goes round the window with Tab, once everything is up, and logs each place it stops: a stop where there's nothing
/// to do is only found this way, as pictures and the list of controls don't show it.
#[cfg(windows)]
fn tab_through(frame: &Frame) {
    use std::cell::{Cell, RefCell};
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, VK_TAB};
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetWindowTextW, PostMessageW, WM_KEYDOWN};

    const MOST_STOPS: usize = 80;
    let timer = Timer::new(frame);
    let (ticks, stops) = (Cell::new(0_u32), RefCell::new(Vec::new()));
    timer.on_tick(move |_| {
        // The first second is for the window to open.
        if ticks.replace(ticks.get() + 1) < 12 {
            return;
        }
        let (mut class, mut text) = ([0_u16; 128], [0_u16; 128]);
        // SAFETY: plain calls about this thread's own focused window, with buffers of the lengths given.
        let (focus, class, text) = unsafe {
            let focus = GetFocus();
            let (class_length, text_length) = (GetClassNameW(focus, &mut class), GetWindowTextW(focus, &mut text));
            (focus, String::from_utf16_lossy(&class[..class_length as usize]), String::from_utf16_lossy(&text[..text_length as usize]))
        };
        let mut stops = stops.borrow_mut();
        if stops.first() == Some(&focus) || stops.len() == MOST_STOPS {
            if stops.len() < MOST_STOPS {
                log::info!("Gallery: Tab came round after {} stops", stops.len());
                stops.resize(MOST_STOPS, focus);
            }
            return;
        }
        log::info!("Gallery: Tab stop {}: {class} {text:?}", stops.len() + 1);
        stops.push(focus);
        // SAFETY: a key for this thread's own window.
        if let Err(why) = unsafe { PostMessageW(Some(focus), WM_KEYDOWN, WPARAM(usize::from(VK_TAB.0)), LPARAM(0)) } {
            log::error!("Gallery: Tab wasn't pressed: {why}");
        }
    });
    timer.start(80, false);
    std::mem::forget(timer);
}
