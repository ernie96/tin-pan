//! The desktop's Help menu and Settings page, as far as they apply to a phone: Report a problem, Suggest a
//! feature, Contact the author, Donate, and the settings a phone has (the language, reading lyrics as
//! they're sung, Suno's picks when a list ends, the download format). The app keeps the settings; it sends
//! them with the form's request and keeps what comes back from `settings_saved`.

use serde_json::{Value, json};
use tinpan_core::Error;
use tinpan_core::i18n::{self, t, tf};
use tinpan_core::report::{MAX_CONTACT, MAX_DESCRIPTION, Report};
use tinpan_net::Command;

use crate::{State, plain, say};

/// The requests handled here.
pub const OPS: [&str; 9] = ["contact", "donate", "report_form", "report", "settings_form", "settings", "about", "licenses", "help"];

/// Tin Pan's notices and licenses, built in as the desktop has them; legal texts stay in English.
const NOTICE: &str = include_str!("../../../../NOTICE.md");
const LICENSE: &str = include_str!("../../../../LICENSE");
const THIRD_PARTY: &str = include_str!("../../../THIRD_PARTY_NOTICES.md");
const SUNSCREEN_LICENSE: &str = include_str!("../../../../deps/sunscreen/LICENSE");

/// The Attribution Notice from NOTICE.md; the license's terms require it in About.
const ATTRIBUTION: &str = "Tin Pan was created by Ernesto Melendez (github.com/ernie96/tin-pan).";
const DEDICATION: &str = "Tin Pan, like all my apps, is dedicated to Jenni and Diana.";

/// Speech levels, the desktop's (Tin Pan 1's values).
const SPEECH_LEVELS: [(&str, &str); 3] = [
    ("Everything", "Everything"),
    ("AskedFor", "What I ask for and errors, not background news"),
    ("ErrorsOnly", "Only errors and what I ask to hear"),
];

/// The desktop's cue modes for a list reaching the playing song, under its names and words.
const CUES: [(&str, &str); 4] = [
    ("Click", "A short click"),
    ("Say", "Say playing (also shown in braille)"),
    ("ClickAndSay", "Click and say playing"),
    ("Off", "Nothing"),
];

/// How to reach Tin Pan's author and support it: kept here only, never inside translated texts.
const EMAIL: &str = "ernesto@melendez.land";
const MASTODON: &str = "ernie@someplace.social";
const MASTODON_URL: &str = "https://someplace.social/@ernie";
const GITHUB_URL: &str = "https://github.com/ernie96/tin-pan";
/// Ernesto's announcement channel for all their apps; posts name the app.
const TELEGRAM_URL: &str = "https://t.me/+-SHI1xTKJugwMzQ5";
const PAYPAL_URL: &str = "https://paypal.me/RefinnejLTD";
const KOFI_URL: &str = "https://ko-fi.com/ernie96";

/// Language codes, each named in its own words, and the current language's words when they differ.
const LANGUAGES: [(&str, &str, &str); 5] = [
    ("", "Automatic (system language)", "Automatic (system language)"),
    ("en", "English", "English"),
    ("ro", "Română", "Romanian"),
    ("uk", "Українська", "Ukrainian"),
    ("es", "Español", "Spanish"),
];
const FORMATS: [(&str, &str); 2] = [("mp3", "Download MP_3"), ("wav", "Download _WAV")];

pub fn asked(op: &str, request: &Value, state: &mut State) -> Result<Value, Error> {
    match op {
        "contact" => Ok(links(
            t("Contact the author"),
            vec![
                (tf("Email: {0}", &[&EMAIL]), format!("mailto:{EMAIL}")),
                (tf("Mastodon: {0}", &[&MASTODON]), MASTODON_URL.to_string()),
                (tf("Telegram, news and updates for Ernesto's apps: {0}", &[&TELEGRAM_URL]), TELEGRAM_URL.to_string()),
                (tf("GitHub, Tin Pan's code and releases: {0}", &[&GITHUB_URL]), GITHUB_URL.to_string()),
            ],
        )),
        "donate" => Ok(links(t("Donate"), vec![(tf("PayPal: {0}", &[&PAYPAL_URL]), PAYPAL_URL.to_string()), (tf("Ko-fi: {0}", &[&KOFI_URL]), KOFI_URL.to_string())])),
        "report_form" => Ok(report_form(request["kind"] == "bug")),
        "report" => report(request, state),
        "settings_form" => Ok(settings_form(&request["current"])),
        "about" => Ok(about(state)),
        "help" => Ok(help(cfg!(target_os = "ios"))),
        "licenses" => {
            let notices = THIRD_PARTY.replace("Its license text follows these notices", "Its license text follows");
            let text = format!("{NOTICE}\n\n{notices}\n\nsunscreen license\n\n{SUNSCREEN_LICENSE}\n\nTin Pan's license\n\n{LICENSE}");
            Ok(crate::page(t("Licenses and notices"), text.trim().to_string()))
        }
        _ => settings(&request["values"], &request["current"], state),
    }
}

/// Addresses to open, each a row: the app opens it in the browser or the email app.
fn links(title: String, links: Vec<(String, String)>) -> Value {
    let rows: Vec<Value> = links.into_iter().map(|(text, url)| json!({ "id": "", "text": text, "open": { "op": "open_url", "url": url } })).collect();
    json!({ "event": "list", "title": title, "rows": rows })
}

fn report_form(problem: bool) -> Value {
    let describe = if problem { "_What happened, and what did you expect?" } else { "_What would you like Tin Pan to do?" };
    let (title, intro) = if problem {
        (t("Report a problem"), t("Goes privately to Tin Pan's author. The log helps find the cause."))
    } else {
        (t("Suggest a feature"), t("Goes privately to Tin Pan's author."))
    };
    let mut fields = vec![
        json!({ "id": "description", "label": plain(t(describe)), "kind": "lines", "value": "" }),
        json!({ "id": "contact", "label": plain(t("_Email or other way to reach you (optional)")), "kind": "text", "value": "" }),
    ];
    if problem {
        fields.push(json!({ "id": "log", "label": plain(t("Include Tin Pan's _log (it has no passwords, and your user name is taken out)")), "kind": "check", "value": true }));
    }
    fields.push(json!({ "kind": "button", "label": t("Send"), "request": { "op": "report", "kind": if problem { "bug" } else { "feature" } } }));
    json!({ "event": "form", "title": title, "intro": intro, "fields": fields })
}

/// Sent to Tin Pan's report relay, as the desktop sends it, with the phone's log when it's ticked.
fn report(request: &Value, state: &mut State) -> Result<Value, Error> {
    let values = &request["values"];
    let description: String = values["description"].as_str().unwrap_or("").trim().chars().take(MAX_DESCRIPTION).collect();
    if description.is_empty() {
        return Err(Error::api(t("Nothing sent: the description was empty.")));
    }
    let contact: String = values["contact"].as_str().unwrap_or("").trim().chars().take(MAX_CONTACT).collect();
    let report = Report {
        kind: if request["kind"] == "bug" { "bug" } else { "feature" },
        description,
        contact: Some(contact).filter(|c| !c.is_empty()),
        // The system goes in the version too, so the report's title says which one it came from.
        version: format!("{} {}", tinpan_core::version(), if cfg!(target_os = "ios") { "iOS" } else { "Android" }),
        language: i18n::current().to_string(),
        windows: state.system.clone(),
        // A phone has no user name in its paths to take out.
        log: (request["kind"] == "bug" && values["log"] == true && !state.log_path.as_os_str().is_empty()).then(|| tinpan_core::logging::recent(&state.log_path, None)),
    };
    state.then.push(Command::SendReport { report: Box::new(report) });
    Ok(say(t("Sending.")))
}

pub fn report_sent(kind: &str, number: i64) -> Value {
    say(if kind == "bug" { tf("Sent as report {0}. Thank you.", &[&number]) } else { tf("Sent as suggestion {0}. Thank you.", &[&number]) })
}

/// The phone's help: what the desktop's guide covers, in a phone's terms, each part translated on its own.
const HELP: [&str; 11] = [
    "The main page is your library. Double-tap a song to play it. Below the list is the song that's playing, which says how far it is when you double-tap it, and the buttons to play or pause, go to the previous or next song, go back or forward 10 seconds, and stop. Songs go on playing with the screen off, and the lock screen and a headset's buttons work too.",
    "Each song has actions: in your screen reader's actions menu, or by double-tapping and holding. They include Like, Play next, Lyrics, Comments, Related songs, Download and Make from it, which extends, covers, remasters or changes a song. Mark or unmark marks songs, so the marked songs entries in More options act on them all.",
    "There are three menus. Navigation, the button at the top left, goes to your library, playlists, listen history and the trash, then to Trending, Explore, contests and hooks, and to searching Suno. Make has Create a song, uploading and the other ways of making songs and sounds, your personas and custom models, and cleaning up a song's file. More options, at the top right, has Playback, the marked songs, Download all, your account, Settings and this help.",
    "Create a song, and what you make from a song, open as tabs in a bar at the bottom of the screen, next to your list. A tab stays open after you send it, so you can change it and make another variation. Close tab, at the end of its form or in the tab's actions, closes it. Songs you make go to the top of your library, and you hear when they're ready.",
    "Create a song is one form, with Create at the end. Its parts are under headings: Lyrics, Style, Model and voice, and More options. With the Lyrics box empty, Suno writes the words from the description; with words in the Lyrics box, the song uses them. Write lyrics and Rewrite my lyrics now put their result straight into the Lyrics box, and Back to my words puts back what was there. A MIDI file, chosen under More options, gives Suno a melody to follow. Variety, Song length, Mumble and Use my taste are there too, as in the desktop's Create window.",
    "Make from it can also split a song into 12 stems, pull out one part, add vocals or an instrumental, replace a section, sample a part, build a song around a stem, and make a mashup with a song you marked. Join the marked songs in Studio, in More options, joins the marked songs into one new song. My taste, in More options, reads out Suno's summary of your taste.",
    "Lists you open from a menu or from a song open over the library; Back closes them, and Back on a tab goes to your list. Refresh, in More options, reads the list showing again.",
    "Playback, in More options, says what's playing, jumps 10 percent at a time, resumes the last song where you left it, shows Up next, sets the playback speed and the sleep timer, turns on reading lyrics as they're sung, and chooses the audio output. A song keeps its pitch at any speed, and the speed lasts until Tin Pan closes. The sleep timer pauses the music after the time you pick, getting quieter over the last 10 seconds, or stops it when the song ends. Nothing is said when it does; Message history has it.",
    "Settings has the language, how much Tin Pan says, the playing song's cue, reading lyrics, Suno's picks when a list ends, the audio output and the downloads. Repeat last message and Message history are in More options.",
    "Upload to AnyAudio, in a song's actions, sends a finished song to your account on AnyAudio (anyaud.io), a site for sharing audio, and copies its link. The first time, Tin Pan asks for an API key, which you make on their site; Settings, under AnyAudio, sets another one or removes it. The song is sent as an MP3, or you choose an MP3 or FLAC file. AI generated is ticked to start with, and Tin Pan warns you if you take it off, because AnyAudio's terms ask for honest tags. If AnyAudio doesn't take the song, opening the form again brings back what you filled in, except the options that cost credits.",
    "Report a problem and Suggest a feature send a message privately to Tin Pan's author; no account is needed. A problem report can include Tin Pan's log, which has no passwords.",
];

/// The parts that are different on an iPhone, each after the part it takes the place of.
const IPHONE_HELP: [(&str, &str); 2] = [
    (
        HELP[6],
        "Lists you open from a menu or from a song open over the library. Close, at the top left, closes them, and on a tab it goes to your list; with VoiceOver a two-finger scrub does the same. Refresh, in More options, reads the list showing again.",
    ),
    (
        HELP[8],
        "Settings has the language, how much Tin Pan says, the playing song's cue, reading lyrics, Suno's picks when a list ends and the downloads. Repeat last message and Message history are in More options.",
    ),
];

fn help(iphone: bool) -> Value {
    let part = |part: &&str| t(IPHONE_HELP.iter().find(|(usual, _)| iphone && usual == part).map_or(*part, |(_, own)| own));
    crate::page(t("Tin Pan help"), HELP.iter().map(part).collect::<Vec<_>>().join("\n\n"))
}

/// About Tin Pan, as the desktop's: the version, the credit and dedication the license keeps visible, the
/// account and plan, and where the log is.
fn about(state: &State) -> Value {
    let account = match state.signed_in_as.as_deref() {
        None => t("Not signed in."),
        Some("") => t("Signed in."),
        Some(name) => tf("Signed in as {0}.", &[&name]),
    };
    let lines = [
        tf("Tin Pan {0}.", &[&tinpan_core::version()]),
        t(ATTRIBUTION),
        t(DEDICATION),
        t("Copyright (C) 2026 Ernesto Melendez. Tin Pan is free software under the GNU General Public License, version 3 or later, with terms that keep this credit and dedication visible. It comes with no warranty. Help, Licenses and notices has the license and its terms."),
        t("An unofficial client for Suno. Not affiliated with Suno."),
        account,
        state.billing.as_ref().map_or_else(|| t("Plan not loaded yet."), |b| format!("{}.", b.plan_name())),
        tf("Log: {0}", &[&state.log_path.display()]),
        t("Built with ideas and Suno API notes from Nsomnia's chadvis-projectm-qt, suno-power-exporter and suno-api-local-manager-frontend, paperfoot/suno-cli and gcui-art/suno-api, and the BrailleNote QT's KeySoft."),
    ];
    crate::page(t("About Tin Pan"), lines.join("\n"))
}

// ── Settings ────────────────────────────────────────────────────────

/// Saved for a second output that is the phone's default, since "" means none (the desktop's value).
const DEFAULT_AS_SECOND: &str = "*";

/// Whether the app can send sound to an output of its choice: it lists the ones connected. An iPhone app can't, and
/// sends no list (an empty one means the same).
fn chooses_outputs(current: &Value) -> bool {
    current["outputs"].as_array().is_some_and(|connected| !connected.is_empty())
}

/// An output setting's choices, as the desktop's: optionally none, then the default, then every connected output
/// (`outputs`, which the app lists), then the chosen one when it isn't connected now; and which is chosen.
fn output_choices(current: &Value, second: bool) -> (Vec<Option<String>>, Vec<String>, usize) {
    let connected: Vec<String> = current["outputs"].as_array().map(|all| all.iter().filter_map(|o| o.as_str().map(String::from)).collect()).unwrap_or_default();
    let chosen = if second {
        match current["second_output_device"].as_str().unwrap_or("") {
            "" => None,
            DEFAULT_AS_SECOND => Some(String::new()),
            name => Some(name.to_string()),
        }
    } else {
        Some(current["output_device"].as_str().unwrap_or("").to_string())
    };
    let mut names: Vec<Option<String>> = if second { vec![None] } else { Vec::new() };
    names.push(Some(String::new()));
    names.extend(connected.iter().cloned().map(Some));
    if let Some(name) = chosen.as_ref().filter(|n| !n.is_empty() && !connected.contains(n)) {
        names.push(Some(name.clone()));
    }
    let at = names.iter().position(|n| *n == chosen).unwrap_or(0);
    let lines = names
        .iter()
        .map(|n| match n.as_deref() {
            None => t("None"),
            Some("") => t("Default output"),
            Some(name) if connected.iter().any(|c| c == name) => name.to_string(),
            Some(name) => format!("{name}, {}", t("not connected")),
        })
        .collect();
    (names, lines, at)
}

/// The settings as the app keeps them, each with the desktop's words, under headings named and ordered as the
/// desktop's categories.
fn settings_form(current: &Value) -> Value {
    let language = current["language"].as_str().unwrap_or("");
    let names: Vec<String> = LANGUAGES.iter().map(|(_, own, english)| if t(english) == *own { own.to_string() } else { format!("{own} ({})", t(english)) }).collect();
    let format = current["download_format"].as_str().unwrap_or("mp3");
    let check = |id: &str, label: &str| json!({ "id": id, "label": plain(t(label)), "kind": "check", "value": current[id] == true });
    let mut fields = vec![
        json!({ "kind": "heading", "label": t("General") }),
        json!({ "id": "language", "label": plain(t("Language (changes the next time Tin Pan starts)")), "kind": "choice", "choices": names, "value": LANGUAGES.iter().position(|(code, _, _)| *code == language).unwrap_or(0) }),
        json!({ "id": crate::updating::AT_START, "label": plain(t("Check for new versions when Tin Pan starts")), "kind": "check", "value": current[crate::updating::AT_START] != false }),
        json!({ "kind": "heading", "label": t("Speech") }),
        json!({ "id": "speech_level", "label": plain(t("Tin Pan speaks")), "kind": "choice", "choices": SPEECH_LEVELS.iter().map(|(_, l)| t(l)).collect::<Vec<_>>(), "value": SPEECH_LEVELS.iter().position(|(key, _)| current["speech_level"] == *key).unwrap_or(0) }),
        json!({ "id": "playing_cue", "label": plain(t("When a list reaches the playing song")), "kind": "choice", "choices": CUES.iter().map(|(_, l)| t(l)).collect::<Vec<_>>(), "value": CUES.iter().position(|(key, _)| current["playing_cue"] == *key).unwrap_or(0) }),
        // The desktop's words, without its keys: the phone has none.
        check("live_lyrics", "Live lyrics: read each line aloud as it is sung"),
        check("all_lyric_lines", "Live lyrics: also read hums, \"ooh\"s and backing vocals Suno didn't time"),
        json!({ "kind": "heading", "label": t("Playback") }),
    ];
    if chooses_outputs(current) {
        let (_, main_lines, main_at) = output_choices(current, false);
        let (_, second_lines, second_at) = output_choices(current, true);
        fields.extend([
            json!({ "id": "output_device", "label": plain(t("Output device")), "kind": "choice", "choices": main_lines, "value": main_at }),
            // The desktop's is "for Ctrl+Shift+F12"; the phone switches from the Playback menu.
            json!({ "id": "second_output_device", "label": plain(t("Se_cond audio output...")).trim_end_matches('.'), "kind": "choice", "choices": second_lines, "value": second_at }),
        ]);
    }
    fields.extend([
        check("autoplay", "When a list ends, keep playing songs Suno picks"),
        json!({ "kind": "heading", "label": t("Downloads") }),
        json!({ "id": "download_format", "label": plain(t("Download format for Download all and the marked songs (WAV needs Pro or Premier)")), "kind": "choice", "choices": FORMATS.iter().map(|(_, l)| plain(t(l))).collect::<Vec<_>>(), "value": FORMATS.iter().position(|(f, _)| *f == format).unwrap_or(0) }),
        json!({ "kind": "heading", "label": t("Also save next to each download") }),
        check("save_lyrics", "Lyrics as text"),
        check("save_timed_lyrics", "Timed lyrics (LRC)"),
        check("save_details", "Song details"),
        check("save_cover", "Cover art"),
    ]);
    fields.extend(crate::cleaning::fields(current));
    fields.extend(crate::any_audio::settings_fields());
    fields.push(json!({ "kind": "button", "label": t("Save"), "request": { "op": "settings", "current": current } }));
    json!({ "event": "form", "title": t("Settings"), "fields": fields })
}

/// The settings chosen: the app keeps them; the language changes the next time Tin Pan starts.
fn settings(values: &Value, current: &Value, state: &mut State) -> Result<Value, Error> {
    let chosen = |id: &str| values[id].as_u64().unwrap_or(0) as usize;
    let language = LANGUAGES.get(chosen("language")).map_or("", |(code, _, _)| code);
    let format = FORMATS.get(chosen("download_format")).map_or("mp3", |(f, _)| f);
    state.download_format = format.to_string();
    let mut saved = json!({
        "language": language,
        "live_lyrics": values["live_lyrics"] == true,
        "all_lyric_lines": values["all_lyric_lines"] == true,
        "autoplay": values["autoplay"] == true,
        "download_format": format,
        "speech_level": SPEECH_LEVELS.get(chosen("speech_level")).map_or("Everything", |(key, _)| key),
        "playing_cue": CUES.get(chosen("playing_cue")).map_or("Click", |(key, _)| key),
        "check_updates": values[crate::updating::AT_START] == true,
        "save_lyrics": values["save_lyrics"] == true,
        "save_timed_lyrics": values["save_timed_lyrics"] == true,
        "save_details": values["save_details"] == true,
        "save_cover": values["save_cover"] == true,
    });
    if let (Some(all), Value::Object(cleanup)) = (saved.as_object_mut(), crate::cleaning::saved(values, current)) {
        all.extend(cleanup);
    }
    state.cleanup = crate::cleaning::config(&saved, &state.files_dir);
    crate::cleaning::tidy_references(&state.files_dir, &saved);
    if chooses_outputs(current) {
        if let Some(name) = output_choices(current, false).0.get(chosen("output_device")) {
            saved["output_device"] = json!(name.clone().unwrap_or_default());
        }
        if let Some(name) = output_choices(current, true).0.get(chosen("second_output_device")) {
            saved["second_output_device"] = json!(match name.as_deref() {
                None => "",
                Some("") => DEFAULT_AS_SECOND,
                Some(n) => n,
            });
        }
    }
    state.extras = crate::saving::extras(&saved);
    // Android keeps an app running after Back, so "the next start" is said plainly.
    let said = if current["language"].as_str().unwrap_or("") == language { t("Saved.") } else { t("The language changes once Tin Pan is closed completely and opened again.") };
    Ok(json!({ "event": "settings_saved", "settings": saved, "said": said }))
}

// ── Suno's picks ────────────────────────────────────────────────────

/// When a list ends and Settings allows it: songs Suno picks to keep playing, for the app to queue.
pub fn picks(result: Result<Vec<tinpan_core::clip::SunoClip>, Error>, state: &State) -> Value {
    let songs = result.unwrap_or_else(|e| {
        log::warn!("Autoplay: {e}");
        Vec::new()
    });
    let rows: Vec<Value> = songs.iter().filter(|clip| clip.can_play()).map(|clip| crate::song(clip, state.owns(clip))).collect();
    json!({ "event": "autoplay", "rows": rows })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn a_report_needs_a_description_and_says_where_it_came_from() {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        state.system = "Android 15".into();
        let form = report_form(true);
        assert_eq!(form["fields"][2]["id"], "log", "a problem report offers the log");
        let mut request = form["fields"][3]["request"].clone();
        request["values"] = json!({ "description": " " });
        assert!(report(&request, &mut state).is_err());
        request["values"] = json!({ "description": "It stopped", "contact": "" });
        report(&request, &mut state).unwrap();
        let Some(Command::SendReport { report }) = state.then.pop() else { panic!("nothing was sent") };
        assert_eq!((report.kind, report.windows.as_str(), report.contact.is_none()), ("bug", "Android 15", true));
        assert!(report.version.ends_with("Android"));
    }

    #[test]
    fn settings_come_back_for_the_app_to_keep() {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        let current = json!({ "language": "", "live_lyrics": true, "download_format": "mp3" });
        let form = settings_form(&current);
        assert!(form["fields"].as_array().unwrap().iter().all(|f| !f["label"].as_str().unwrap_or("").contains('_')));
        let saved = settings(&json!({ "language": 2, "live_lyrics": true, "download_format": 1 }), &current, &mut state).unwrap();
        assert_eq!((&saved["settings"]["language"], &saved["settings"]["download_format"]), (&json!("ro"), &json!("wav")));
        assert_eq!(state.download_format, "wav");
        assert_ne!(saved["said"], t("Saved."), "a new language is for the next start");
    }

    #[test]
    fn every_menu_entry_is_in_one_of_the_three_menus() {
        let entries = crate::menu();
        let groups: Vec<&str> = entries.as_array().unwrap().iter().map(|e| e["group"].as_str().unwrap()).collect();
        assert!(groups.iter().all(|g| ["places", "make", "more"].contains(g)));
        for group in ["places", "make", "more"] {
            assert!(groups.contains(&group), "{group} has entries");
        }
        assert!(entries.as_array().unwrap().iter().all(|e| !e["label"].as_str().unwrap().contains(['_', '.'])), "no access-key marks or dots");
        let group_of = |op: &str| entries.as_array().unwrap().iter().find(|e| e["request"]["op"] == op).unwrap()["group"].clone();
        assert_eq!((group_of("create_form"), group_of("playlists"), group_of("settings_form")), (json!("make"), json!("places"), json!("more")));
    }

    #[test]
    fn the_playing_cue_is_kept_under_the_desktops_names_with_its_default() {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        let current = json!({ "language": "" });
        let cue = |form: &Value| form["fields"].as_array().unwrap().iter().find(|f| f["id"] == "playing_cue").unwrap()["value"].clone();
        assert_eq!(cue(&settings_form(&current)), json!(0), "a short click, as on the desktop");
        assert_eq!(cue(&settings_form(&json!({ "playing_cue": "ClickAndSay" }))), json!(2));
        let saved = settings(&json!({ "language": 0, "playing_cue": 1 }), &current, &mut state).unwrap();
        assert_eq!(saved["settings"]["playing_cue"], "Say");
    }

    #[test]
    fn outputs_are_chosen_as_on_the_desktop_with_ones_not_connected_kept() {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        let current = json!({ "language": "", "outputs": ["Phone speaker", "Buds"], "output_device": "Car", "second_output_device": "*" });
        let (main, lines, at) = output_choices(&current, false);
        assert_eq!(main, vec![Some(String::new()), Some("Phone speaker".into()), Some("Buds".into()), Some("Car".into())]);
        assert_eq!((at, lines[3].as_str()), (3, format!("Car, {}", t("not connected")).as_str()));
        let (second, _, at) = output_choices(&current, true);
        assert_eq!((second[0].clone(), at), (None, 1), "none first, then the default, which is chosen");
        let saved = settings(&json!({ "language": 0, "output_device": 2, "second_output_device": 0 }), &current, &mut state).unwrap();
        assert_eq!((&saved["settings"]["output_device"], &saved["settings"]["second_output_device"]), (&json!("Buds"), &json!("")));
        let saved = settings(&json!({ "language": 0, "output_device": 0, "second_output_device": 1 }), &current, &mut state).unwrap();
        assert_eq!((&saved["settings"]["output_device"], &saved["settings"]["second_output_device"]), (&json!(""), &json!("*")));
    }

    #[test]
    fn an_iphone_chooses_no_outputs_and_is_helped_in_its_own_terms() {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        for current in [json!({ "language": "" }), json!({ "language": "", "outputs": [], "output_device": "", "second_output_device": "" })] {
            let form = settings_form(&current);
            assert!(form["fields"].as_array().unwrap().iter().all(|f| f["id"] != "output_device" && f["id"] != "second_output_device"), "{current}");
            assert!(settings(&json!({ "language": 0 }), &current, &mut state).unwrap()["settings"].get("output_device").is_none(), "{current}");
        }
        let (android, iphone) = (help(false), help(true));
        assert!(android["text"].as_str().unwrap().contains("Back closes them") && !iphone["text"].as_str().unwrap().contains("Back closes them"));
        assert!(iphone["text"].as_str().unwrap().contains("two-finger scrub"));
        let entries = |iphone| crate::playing::menu(iphone)["rows"].as_array().unwrap().len();
        assert_eq!(entries(false) - entries(true), 2, "no second output, and none to switch to");
    }
}
