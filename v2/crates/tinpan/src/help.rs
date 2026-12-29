//! The Help menu, as Tin Pan 1's: F1 says a short line for where you are, Ctrl+F1 lists every command (Enter
//! runs one; the first item is the full key guide), the Speech submenu, Report a problem and Suggest a feature,
//! Licenses and notices, and About. Resume where I left off (Ctrl+Shift+F8) is here too.

use tinpan_core::downloaded::short_id;
use tinpan_core::i18n::{t, tf};
use wxdragon::prelude::*;
use tinpan_core::report::{self, Report};

use crate::commands::{self, Action};
use crate::form::{self, Field};
use crate::net::Command;
use crate::settings_page::SPEECH_LEVELS;
use crate::views::{ACCOUNT, DISCOVER, LIBRARY, SETTINGS, ViewKey};
use crate::{App, dialogs, logging, speech};

/// Tin Pan's notices and licenses, built into the exe as Tin Pan 1's are; legal texts stay in English.
const NOTICE: &str = include_str!("../../../../NOTICE.md");
const LICENSE: &str = include_str!("../../../../LICENSE");
const THIRD_PARTY: &str = include_str!("../../../THIRD_PARTY_NOTICES.md");
const SUNSCREEN_LICENSE: &str = include_str!("../../../../deps/sunscreen/LICENSE");

/// The Attribution Notice from NOTICE.md; the license's terms require it in About.
const ATTRIBUTION: &str = "Tin Pan was created by Ernesto Melendez (github.com/ernie96/tin-pan).";
const DEDICATION: &str = "Tin Pan, like all my apps, is dedicated to Jenni and Diana.";

/// Ctrl+F1's first item: the whole guide, each section translated on its own. Sections Tin Pan 2 does as Tin
/// Pan 1 did use Tin Pan 1's texts.
pub fn full_guide() -> String {
    let section = |title: &str, parts: &[&str]| format!("{}\n{}", t(title), parts.iter().map(|p| t(p)).collect::<Vec<_>>().join("\n"));
    [
        section("Anywhere", &["Alt or F10: the menu bar. Every command is in it, with its keys. The Song menu acts on the song selected in the tab you're on.\nTab stops on the search box, the lists, the songs and the volume; the buttons on each tab work with their Alt letters.\nF1: short help for where you are. Ctrl+F1: all commands in a list; Enter runs one. Its first item is this guide.\nCtrl+R: repeat the last message. Ctrl+Shift+R: message history, newest first.\nEscape: step back one level: from songs to the lists, from the lists to the tab headers.\nF2: credits left. Shift+F2: your plan, when it renews, credits and downloads left.\nF3: what's playing and how far in.\nF5: refresh what's shown.\nCtrl+1 Library, Ctrl+2 Discover, Ctrl+3 Trending, Ctrl+4 Account, Ctrl+5 Settings.\nCtrl+N: create a song, in a window that stays open. F6: to that window and back.\nCtrl+F: search your songs.", "Under the tabs, whichever one is open, are the playing song, how far in it is, the Previous, Play or Pause, Stop and Next buttons, and the volume. The status bar at the bottom has how many songs the list shows, how many are being made and the credits left. None of it speaks by itself; F3 and F2 say the song and the credits."]),
        section("Tabs and lists", &["The Library and Discover tabs each have their lists on the left and the chosen list's songs on the right. The Library's lists are your songs, the songs you liked, your listen history and each of your playlists; Discover's are Trending, From people you follow, Explore and each of its shelves, and Contests. A list loads a moment after you arrow onto it; Enter loads it now and says how many songs it has. A song carries on through the list it started from, whichever tab is shown.\nSimilar songs, a creator's songs, covers and remixes and the original song open as lists in the Discover tab; Delete in the lists closes one. Ctrl+G opens a song from a Suno link someone sent you, the same way, and Ctrl+Shift+E searches all of Suno.\nUp next, in the Discover tab, holds songs to play after the current one: Ctrl+Shift+A adds the selected song, Play next in the Song menu puts it first, and Delete there takes one out. When Up next is empty, the list you were playing carries on. With \"When a list ends, keep playing songs Suno picks\" in Settings, Suno's picks follow the last song of a list. In a playlist's songs, Delete removes a song and Ctrl+Up and Ctrl+Down move it; Delete on a playlist in the lists moves it to the trash (asks first). Ctrl+P adds the selected song to a playlist.", "Downloaded songs, after Listen history in the Library's lists, has the songs in your download folder, the last one downloaded first. They play from their files, so it works signed out and without a connection. A song with several files is there once, and plays the cleaned-up one, or else a WAV. Songs downloaded before version 3.0 go by their file's name until you open this list while one of your other lists has them loaded. F5 reads the folder again. Delete does nothing here: Tin Pan doesn't delete the files."]),
        section("Playing", &["F8 or the Play/Pause media key: play or pause; with nothing playing it starts the selected song.\nShift+F8 or the Stop media key: stop.\nF7 and F9, or the Previous and Next media keys: previous and next song.\nShift+F7 and Shift+F9: back and forward 10 seconds. Left and Right in a song list: 5 seconds.\nCtrl+F7 and Ctrl+F9: back and forward 10 percent of the song.\nCtrl+F8: back to the start of the song.\nCtrl+Shift+F8: resume the last song where you left off, even after closing Tin Pan.\nF11 and F12: volume down and up.\nSongs play in Tin Pan itself, and the next song in the list is fetched ahead, so it starts at once.", "Playback menu, Playback speed: Slower (Shift+F11) and Faster (Shift+F12) go from 50 to 200 percent, 10 at a time, and Normal speed goes back. The song keeps its pitch, and no new song is made. The speed lasts until you close Tin Pan. While it isn't the normal one, F3 says it.\nPlayback menu, Sleep timer pauses the music after the time you choose, getting quieter over the last 10 seconds, or stops it when the song playing ends. Nothing is said when it does; the message history has it."]),
        section("Audio output", &["Playback menu, Audio output: choose the output songs play on (headphones, speakers, a USB box), or the system default. Second audio output: one more, say external speakers to show someone a song; Ctrl+Shift+F12 switches to it and back, even mid-song. Both are also in Settings. Tin Pan always starts on the main output, and if an output is unplugged it says so and plays on the system default."]),
        section("Library list", &[
            "Enter: play.\nSpace: pause or resume.\nLeft and Right arrows: back and forward 5 seconds.\nCtrl+I: details (style, model, plays, link and lyrics) as one text.\nAlt+Enter: song information, one fact per line.\nCtrl+L: lyrics.\nCtrl+C: copy the song's link.\nCtrl+D: download in the format chosen in Settings. It uses the song's free unencrypted file when Suno has one; if the direct download fails, Tin Pan offers Suno's own download instead.\nCtrl+E: extend.\nDelete: move to Suno trash (asks first).\nApplications key or Shift+F10 for everything: Download WAV, Download video, Extend, Cover, Remaster, Get whole song, Stems, Edit title and lyrics, Make public or private, Add to playlist, Copy Suno share link, Allow or stop remixes, Similar songs, Show comments, Write a comment.\nWAV needs a Pro or Premier plan. Free plans get a few covers and remasters; the Song menu says how many are left, and Shift+F2 reads them out.\nReaching the end of the list loads more songs.\nAlt+F, Filters: workspace, disliked songs, trash, stems, Suno Studio songs, liked, public or private, uploaded, covers, extended, remasters, whole songs, personas, songs in a playlist and songs downloaded before. Each can show those songs, show only them, or hide them. Sort newest, oldest, most liked or least liked first. Kept between runs.\nAlt+L, Download all: every finished song in the list, using the free direct download only; songs already in the folder are skipped.\nSongs you liked say \"liked\".",
            "In every song list (the Library, a playlist's songs, Trending and the other lists in the Discover tab): Ctrl+Shift+U like, Ctrl+Shift+N dislike, Ctrl+P add to a playlist, Ctrl+T edit the title and lyrics, Ctrl+Shift+C cover, Ctrl+Shift+M remaster, Ctrl+J get the whole song, Ctrl+Shift+S stems, Ctrl+Shift+D download MP3, Ctrl+Shift+W download WAV, Ctrl+Shift+V download the video, Ctrl+Shift+H clean up the download, Ctrl+M similar songs, Ctrl+U the creator's songs, Ctrl+O the original song, Ctrl+Shift+O covers and remixes of it, Ctrl+K comments, Ctrl+Shift+K write a comment, Ctrl+Shift+L copy the Suno share link, Ctrl+Shift+P public or private, Ctrl+Shift+X allow or stop remixes. The Song menu shows each key.",
        ]),
        section("Marking songs", &["Ctrl+Space marks or unmarks the selected song. Shift+Up and Shift+Down mark songs as you move. Ctrl+A marks every song loaded in the list. Marked songs say \"marked\", and each list keeps its own marks.
With songs marked, these act on all of them: Delete (to the trash, out of it again, out of a playlist or out of Up next), Shift+Delete, Ctrl+P, Add to queue, Play next, and Ctrl+D, Download MP3 and Download WAV, which download them as Download all does. Other commands act on the selected song.
Escape clears the marks."]),
        section("Search box", &["Enter searches, Escape clears the search."]),
        section("Create window", &[
            "Ctrl+N or New song on the Library tab opens this window, which stays open beside the Library until you close it (Escape or Close). F6 goes to the main window and back, and the playback keys work here, so you can listen to what you made and make another.\nIt is one form: the description and the title, then Lyrics, Style, Model and voice, and More options, with Create at the end. With the Lyrics box empty, Suno writes the words from the Description. With words in the Lyrics box, the song uses them (the description is then left out). Instrumental with no description makes music from the style alone.\nWrite lyrics makes words about the topic you type, and Rewrite my lyrics now changes them the way you say. Both put the result straight into the Lyrics box; Back to my words puts back what was there.\nStyle boost rewrites the Style box into a fuller description.\nA MIDI file, chosen under More options, gives Suno a melody to follow; it goes with a description, not your own lyrics. Tin Pan sends the file to Suno when you press Create.\nNew songs appear at the top of your library. You'll hear when they're ready.\nIf Suno asks for a captcha, Tin Pan passes it itself. If Suno wants a click, a Suno check window comes forward with the check box.",
            "Style ideas lists styles Suno suggests; Enter puts one in the Style box. Lyrics drafts lists your drafts from Suno's lyrics editor. Its first line saves the Lyrics box as a new draft; Enter on a draft puts it in the Lyrics box (asking first if it has words in it), saves the Lyrics box into it, renames it or deletes it.",
            "Variety, for v6 and later models, sets how far each song may stray from what you asked, from 0 (closest) to 4 (most varied). Let Suno choose starts where Suno's own form does: 0 for v6.1, 1 for v6. Older models have no Variety, so it isn't sent for them. Mumble, under your own lyrics, has the singer sing sounds instead of words; the lyrics aren't sung. It needs v4.5+ or newer, and Suno ignores it on accounts that don't have it. Song length, under your own lyrics, asks for a length from 10 seconds to 6 minutes, on v6 and later; Let Suno choose leaves it to Suno.",
            "Use my taste lets Suno shape the song by what you make and like; Use my taste for the lyrics too does the same for the words. Account menu, My taste, reads out Suno's own summary of your taste. Suno's newer description mode, ticked to start, is the one Suno's Create page uses for descriptions; untick it for the older one. A persona always uses the older one.",
            "With a description, a Title and a Style you type are used as they are, and Voice goes with the Style. Exclude styles needs the older description mode, so Tin Pan switches to it by itself when you fill that in. With a MIDI file Suno only takes the newer mode, where excluded styles may be ignored.",
        ]),
        section("Extend, Cover and Remaster", &["Song menu, Make from it. Each opens a form that stays open until you close it (Escape or Close); its button starts it, and you can change something and start another. The playback keys work in the form, so you can listen while you fine-tune.\nExtend continues a song from a time you choose; Get whole song joins the parts afterwards. Cover keeps the melody in a new style; its lyrics start as the original words, Rewrite the lyrics now changes them the way the How to change box says, and Back to the original words undoes it. Remaster makes a cleaner version with a newer model. Use as inspiration makes a new song that takes after the selected one. Each form only offers the models your plan can use for it.\nWeirdness, style influence and audio influence are sliders, each followed by Let Suno choose, ticked until you move the slider.", "Reuse prompt (Ctrl+Alt+Shift+R), in the same submenu, opens the Create window filled with the song's title, lyrics or description, style, styles to exclude, sliders, persona and model, without covering it. Change what you like, then create a new song as usual. If the Create window already has text in it, Tin Pan asks first."]),
        section("Changing a song", &["Song menu, Change the audio: Change speed (keeping the pitch or not, like a tape), Reverse, Crop (keep only a part, or take a part out) and Fade in or out. Each opens a small form like Remaster and makes a new song; the original stays as it is. You hear when the new one is ready.", "Song menu, Break into parts: Stems (Ctrl+Shift+S) splits a song into vocals and instrumental. Split into 12 stems is Suno's Auto Split: up to 12 parts, such as vocals, backing vocals, drums, bass, guitar and keyboard; Suno charges 50 credits for it and keeps it to Pro and Premier plans. Pull out one part takes out one group, such as drums (Split from Mix, Pro and Premier), or one of about 240 instruments (Advanced Split, Premier), and sends back the part and the song without it. Suno makes two versions of every stem. Stems stay out of the Library; Its stems so far lists them. Stems on this computer needs no credits: Tin Pan splits the song itself, into vocals and instrumental or into vocals, bass, drums and other, and saves them as WAV or MP3 in a folder of their own in your download folder. The first time, it downloads the model that does it, 59 or 89 MB. It can take as long as the song plays, or longer on an older computer; the status bar says how far it is, and the same command stops it. In Make from it, Add vocals sings the lyrics you type over a song's music; Add instrumental makes music under a song's singing, in the style you describe. Both make new songs.", "Change the audio also has Replace a section, which makes the part of a song between two times again, up to two minutes, with new words if you type some; Suno sends it back with up to 15 seconds of the song either side, as a song of its own. In Make from it, Mashup with the marked song makes one song from two: mark the other song with Ctrl+Space, then choose it on the first. Sample it builds a new song on a part of the selected one, in the style you describe. The Cover form also has Mumble, Variety and Song length. Build a song around it keeps the selected song, best a stem such as a drum or vocal part, and makes a song around it with what you say to add. Join the marked songs in Studio places the marked songs one after another in a Suno Studio project and exports them as one new song; it is the first part of Studio in Tin Pan.", "Song menu, Related songs, Its family tree lists the songs a song was made from and how (cover, mashup, stem and so on), then what those came from, back to the first, and then the songs made from it. Suno lists only public covers and remixes, so your own show when they're in a list Tin Pan has loaded. Enter opens a song. Cover picture can also use Suno's newer pictures, in three qualities; the choice says how many credits each takes."]),
        section("More you can do", &["Song menu: Not interested asks Suno to suggest fewer songs like it. Cover picture uses a picture from your computer, one Suno draws from a description, or Suno's own again. Delete forever (Shift+Delete) removes a song in the trash for good; Delete on a song in the trash restores it. Make from it has Make a video and Make a persona. Related songs has Credits and remix count, and the creator's playlists, which you can like or save. Sharing can show or hide the list of remixes on the song's page.
Create menu: Personas (yours, loved or followed: their songs, source song, rename, public or private, love, trash), Custom models (train one from a playlist of 6 to 100 of your songs, rename, archive) and Lyrics mashup. On a playlist in the Library's lists, the Applications key adds Cover picture and Make an album from it.
Discover menu, Find a creator: type a handle or paste a link, and that creator's songs open as a list in the Discover tab, newest first. On that list, the Applications key has About this creator."]),
        section("Account tab", &["Your plan, credits and what the plan includes, then Suno's notifications.", "Notifications you haven't seen say New. Mark all as read (also in the Account menu) marks them read on Suno too."]),
        section("Speech", &[
            "Help menu, Speech, or Settings, Speech, Tin Pan speaks: everything; what you ask for and errors (no background news); or only errors and what you ask to hear. F1, F2, F3 and Ctrl+R always speak, and every message is kept in the history.\nSettings, When a list reaches the playing song: a short click (the default), say playing (also in braille), both, or nothing.",
            "Shift+F3, or Settings, Live lyrics: when a song has timed lyrics, Tin Pan says each line as it starts, also in braille. Off to start with. Section tags such as [Chorus] aren't read.",
            "Shift+F4, or Settings: live lyrics also reads the lines of the song's lyrics that Suno didn't time, such as hums, \"ooh\"s and backing vocals. Each is read between the timed lines around it, so it can come a little early or late. Off to start with.",
        ]),
        section("Settings", &["The categories are in a list: Suno account, General, Speech, Playback, Downloads, Clean-up and AnyAudio. Arrow to one, and Tab goes to its settings. What you change is kept at once.", "Sign in opens Suno's own sign-in page; it closes by itself once you're in. It remembers your Google account and can save your password. Sign out only signs out of Suno. The first time, or when Suno ends your sign-in, Tin Pan asks you to sign in.\nLanguage: English, Romanian, Ukrainian or Spanish, or the same as your system. It changes the next time Tin Pan starts.\nDownload folder, download format, and extra files saved next to each download: lyrics, timed lyrics (LRC), song details and cover art.\nCheck for new versions when Tin Pan starts: on by default, and quiet unless there is one.", "Colors, under General: light, dark, or the same as your system. They change the next time Tin Pan starts. With a high contrast theme in Windows, Tin Pan always uses that theme's colors."]),
        section("Clean-up", &["Download (Ctrl+D) asks every time whether to clean the song up with sunscreen, which removes the haze and buzz in Suno songs. Download MP3, Download WAV and Download all don't ask; they clean up when Settings says to. Clean up download, in the Song menu under Download, cleans up a song you already have.\nThe result is a 24-bit WAV next to the download, with (clean) added to its name, often 10 to 20 times bigger. sunscreen reads MP3 and WAV, so Suno's M4A files are converted first. It runs on this computer and takes about 10 seconds for a 5-minute song.\nSettings, Clean-up has each step: decoder buzz, hearing model, flutter, widening, top octave, tone matching and loudness, with their values, and whether to keep the original download."]),
        section("Uploading", &["Create menu, Upload a song (Alt+U on the Library tab), sends an audio file from this computer to your Suno account, where it becomes a song you can play, extend, cover and remaster. MP3, M4A, WAV, FLAC, OGG and AAC go as they are; on Windows, WMA files are converted to M4A first. You can add its lyrics. You confirm you have the rights to it and accept Suno's upload terms. Suno checks each upload, which can take a minute or two, and may refuse copyrighted music. The length limits are your plan's.",
            "Song menu, Sharing, Upload to AnyAudio sends a finished song to your account on AnyAudio (anyaud.io), a site for sharing audio, and copies its link. The first time, Tin Pan asks for an API key. You make it on their site, from your home page: Services, then the API tab, then a new key, with audio.upload as its only scope. Settings, AnyAudio sets another key or removes it.\nThe form has everything AnyAudio lets an upload set: title, description, tags, who can open it, comments, likes, what people see, your own codes, a publish date and the options that cost credits. AI generated is ticked to start with, and Tin Pan warns you if you take it off, because AnyAudio's terms ask for honest tags. The song is sent as an MP3. To send your own version, choose an MP3 or FLAC file. If AnyAudio doesn't take the song, opening the form again brings back what you filled in, except the options that cost credits."]),
        section("Listen for Credits and your voice", &["Account, Listen for credits: Suno pays credits for rating songs. Each task has two songs and one or more questions. In its window, the Song A and Song B buttons play or pause each song; listen to each for the time it says, choose an answer for each question, then Send rating, and the next one comes. Skip this one passes on it; Close stops. The first time, Suno asks a few questions about you as a listener. Suno sometimes wants its check passed with a rating; Tin Pan does that the same way as when making songs.\nCreate, Make a voice from your singing: a voice persona that sings in your voice. Choose a recording of you singing without music; then Suno gives a short phrase to record in your own voice, to check the voice is yours, and you choose that recording too. Tin Pan doesn't record; use any recorder. The voice is private and appears in Personas."]),
        section("Speech, sounds, history and Hooks", &["Create menu, Make speech: Suno reads the words you type in a voice, with music under them or not, and a tone if you give one. Make sounds: a sound effect, sample or loop from a description, with its type (one-shot or loop), and a tempo and key if you want them. Both open a form that stays open, like Cover, and the results join your songs like new songs.
Listen history, in the Library's lists and the Library menu, has the songs you played on Suno. Discover menu, Your hooks and Hooks you liked open the songs in your Hooks as lists in the Discover tab. Library menu, Playlists, Playlists in the trash lists them; Enter brings one back. Account menu, Listen for credits stats shows your ratings, credits earned, streak and today's leaderboard."]),
        section("Takes, tempo, styles and more", &["In the Create window, Takes makes 1, 2, 3 or 5 takes at once (two songs each), and Vary across takes moves the weirdness or the style influence from low to high across them. Lyrics obfuscation, in the Create window and the Cover, Extend and Use as inspiration forms, changes the lyrics' letters for lookalike ones or adds invisible characters, so they read the same, for lyrics Suno's filter turns down.", "The Create window and the Cover, Extend, Remaster, Use as inspiration, Make speech and Make sounds forms have a Workspace choice: My Workspace, where new songs go anyway, or one of your other workspaces. Tin Pan adds the new songs to the one you choose as soon as Suno starts them, and says so if Suno doesn't take them. F5 in the Create window loads your workspaces again.", "Create menu, Browse community styles lists the styles most used in Suno's songs for a word you type. Library menu, Export catalog to CSV or to JSON saves the songs in the list shown to a file. Song menu, Change the audio, Find the tempo and key says how many beats per minute a song has, and its key. The tempo is Suno's when Suno knows it; otherwise Tin Pan listens to the song for it, as it does for the key. The key can be wrong, most often a closely related one. Song menu, Marked songs, Edit the marked songs together adds a title prefix or styles to the marked songs, or makes them public or private. Song menu, Download, Check Suno watermark asks Suno whether a downloaded file carries its content credentials, and Strip Suno watermark saves a copy of the file without them.", "Upload a song offers Premier upload on the Premier plan. The file is sent in 5-second parts, Suno Studio joins them into one song, and the parts then go to the trash. A part Suno refuses is sent again in smaller pieces, and a piece of 1 second it still refuses is left out."]),
        section("Problems and ideas", &["Help menu, Report a problem (Ctrl+Shift+B) and Suggest a feature (Ctrl+Shift+F) send a message privately to Tin Pan's author; no account is needed. Contact the author lists Ernesto's email, Mastodon and the Telegram news channel, and Donate lists ways to support Tin Pan; Enter opens one. The update offer has a Donate button too. A problem report can include Tin Pan's log, which has no passwords; your user name is taken out first."]),
        section("Updates", &["Help, Check for updates looks for a new version now. Tin Pan also checks by itself when it starts and every 6 hours while it's open, and says nothing unless there's a new version (Settings, Check for new versions when Tin Pan starts, turns both off). It asks only while Tin Pan is the window in front, no song is starting, no download is running and no other Tin Pan window is open. When one is out, Tin Pan says what's new and asks; Yes downloads it, checks its signature, closes Tin Pan, swaps in the new version and opens it again. Saying No when Tin Pan asked by itself means that version isn't offered again by itself.", "When it starts, Tin Pan also looks for a message from Ernesto about Tin Pan, such as a problem with Suno and when it should be fixed. A new one is shown once, in a window to read, at the same quiet moment an update would be offered; Escape or Close closes it."]),
    ]
    .join("\n\n")
}

impl App {
    /// F1: one or two sentences for where you are.
    pub(crate) fn context_help(&self) {
        let line = match usize::try_from(self.notebook.selection()).unwrap_or(0) {
            DISCOVER => t("Discover. Lists on the left: Trending, From people you follow, Explore and its shelves, Contests, and the lists you open from a song. Enter opens one; in its songs Enter plays, Space pauses, Left and Right seek. Delete in the lists closes a list you opened. Ctrl+G opens a Suno link, Ctrl+Shift+E searches all of Suno, and Up next holds songs you queued. F5 refreshes."),
            ACCOUNT => t("Account. Your plan and credits, then Suno's notifications. F2 and Shift+F2 read them from anywhere. F5 refreshes."),
            SETTINGS => t("Settings. Arrow through the categories; Tab goes to the settings of the one chosen. What you change is kept at once."),
            LIBRARY if self.shown().key == ViewKey::Downloaded => t("Downloaded songs. The songs in your download folder. They play from their files, so this works signed out and without a connection. Enter plays, Space pauses, Left and Right seek. F5 reads the folder again."),
            _ => t("Library. Arrow through your songs. Enter plays, Space pauses, Left and Right seek. Applications key for extend, cover, downloads and more. Ctrl+F searches. Ctrl+Shift+F8 resumes where you left off. Alt+F for filters."),
        };
        let marked = self.shown().marked_count();
        let line = if marked > 0 && self.notebook.selection() < SETTINGS as i32 && self.notebook.selection() != ACCOUNT as i32 {
            format!("{line} {}", tf("{0} marked; Escape clears the marks.", &[&marked]))
        } else {
            line
        };
        let not_signed_in = if self.signed_in || self.notebook.selection() == SETTINGS as i32 { String::new() } else { format!(" {}", t("You're not signed in. Ctrl+5 opens Settings.")) };
        // Then the other windows open, and how to reach them.
        let open: Vec<String> = self.other_windows().into_iter().filter_map(|d| d.get_label()).collect();
        let windows = if open.is_empty() { t("Ctrl+N opens Create; F6 then moves between it and the main window.") } else { tf("F6 moves between the main window and {0}.", &[&open.join(", ")]) };
        speech::say_error(&format!("{line}{not_signed_in} {windows} {}", t("Ctrl+F1 for all commands.")));
    }

    /// Ctrl+F1: every command; Enter runs one, and the first item is the full key guide.
    pub(crate) fn all_commands(&mut self) {
        let commands = commands::command_lines();
        let mut lines = vec![t("Read the full key guide")];
        lines.extend(commands.iter().map(|(_, line)| line.clone()));
        match dialogs::pick(&self.frame, &t("All commands"), &t("Commands and their keys"), &t("Run"), &lines) {
            Some(0) => dialogs::show_document(&self.frame, &t("Tin Pan keys"), &t("Guide"), &full_guide()),
            Some(i) => {
                let action = commands[i - 1].0;
                if action != Action::AllCommands {
                    self.run_from_button(action);
                }
            }
            None => {}
        }
    }

    /// Help menu, Speech: as Settings' Tin Pan speaks, which shows it too.
    pub(crate) fn set_speech_level(&mut self, level: &str) {
        let index = SPEECH_LEVELS.iter().position(|(k, _)| *k == level).unwrap_or(0);
        self.settings_speech_level(index);
        speech::say_error(&match level {
            speech::EVERYTHING => t("Speaking everything."),
            speech::ASKED_FOR => t("Speaking what you ask for and errors, not background news."),
            _ => t("Speaking only errors and what you ask to hear."),
        });
    }

    pub(crate) fn licenses(&self) {
        let notices = THIRD_PARTY.replace("Its license text follows these notices", "Its license text follows");
        let text = format!("{NOTICE}\n\n{notices}\n\nsunscreen license\n\n{SUNSCREEN_LICENSE}\n\nTin Pan's license\n\n{LICENSE}");
        dialogs::show_document(&self.frame, &t("Licenses and notices"), &t("Text"), text.trim());
    }

    pub(crate) fn about(&self) {
        let account = match (self.signed_in, self.user_name.as_str()) {
            (false, _) => t("Not signed in."),
            (true, "") => t("Signed in."),
            (true, name) => tf("Signed in as {0}.", &[&name]),
        };
        let lines = vec![
            tf("Tin Pan {0}.", &[&tinpan_core::version()]),
            t(ATTRIBUTION),
            t(DEDICATION),
            t("Copyright (C) 2026 Ernesto Melendez. Tin Pan is free software under the GNU General Public License, version 3 or later, with terms that keep this credit and dedication visible. It comes with no warranty. Help, Licenses and notices has the license and its terms."),
            t("An unofficial client for Suno. Not affiliated with Suno."),
            tf("Speech goes through {0}.", &[&speech::output_name()]),
            account,
            self.billing.as_ref().map_or_else(|| t("Plan not loaded yet."), |b| format!("{}.", b.plan_name())),
            tf("Settings: {0}", &[&self.config.path().display()]),
            tf("Log: {0}", &[&logging::path().display()]),
        ];
        dialogs::show_lines(&self.frame, &t("About Tin Pan"), &t("About"), &lines);
    }

    /// Report a problem (Ctrl+Shift+B) or Suggest a feature (Ctrl+Shift+F).
    pub(crate) fn send_report(&mut self, problem: bool) {
        let describe = if problem { "_What happened, and what did you expect?" } else { "_What would you like Tin Pan to do?" };
        let mut fields = vec![Field::lines(describe, "", report::MAX_DESCRIPTION), Field::line("_Email or other way to reach you (optional)", "", report::MAX_CONTACT)];
        if problem {
            fields.push(if cfg!(windows) {
                Field::check("Include Tin Pan's _log (it has no passwords, and your Windows user name is taken out)", true)
            } else {
                Field::check("Include Tin Pan's _log (it has no passwords, and your user name is taken out)", true)
            });
        }
        let (title, intro) = if problem {
            (t("Report a problem"), t("Goes privately to Tin Pan's author. The log helps find the cause."))
        } else {
            (t("Suggest a feature"), t("Goes privately to Tin Pan's author."))
        };
        let described = form::needs(0, t("Nothing sent: the description was empty."));
        let Some(fields) = form::show(&self.frame, &title, &intro, &t("Send"), fields, described) else { return };
        let log = (problem && fields[2].checked()).then(read_recent_log);
        let contact = Some(fields[1].text()).filter(|c| !c.is_empty());
        speech::say(&t("Sending."));
        let report = Report {
            kind: if problem { "bug" } else { "feature" },
            description: fields[0].text(),
            contact,
            // The system goes in the version too, so the report's title says which one it came from.
            version: format!("{} {}", tinpan_core::version(), system_name()),
            language: tinpan_core::i18n::current().to_string(),
            windows: system_description(),
            log,
        };
        self.net.send(Command::SendReport { report: Box::new(report) });
    }

    pub(crate) fn report_sent(&self, kind: &str, number: i64) {
        speech::say_error(&if kind == "bug" { tf("Sent as report {0}. Thank you.", &[&number]) } else { tf("Sent as suggestion {0}. Thank you.", &[&number]) });
    }

    // ── Resume where I left off ─────────────────────────────────────────

    /// Every few seconds: the playing song and where it is, so Resume works after closing Tin Pan.
    pub(crate) fn track_resume(&mut self) {
        let Some(clip) = &self.playing else { return };
        let seconds = self.player.position().as_secs_f64().floor();
        let total = self.player.total().map_or(0.0, |d| d.as_secs_f64());
        let r = &mut self.config.current.resume;
        if r.clip_id == clip.id && (r.seconds - seconds).abs() < 1.0 {
            return;
        }
        r.clip_id = clip.id.clone();
        r.title = clip.display_title();
        // Near the end, start over next time instead of resuming at the last second.
        r.seconds = if total > 0.0 && total - seconds < 15.0 { 0.0 } else { seconds };
        self.save_settings();
    }

    /// Ctrl+Shift+F8: the last song, where it was.
    pub(crate) fn resume(&mut self) {
        let saved = self.config.current.resume.clone();
        if saved.clip_id.is_empty() {
            speech::say_error(&t("Nothing to resume yet."));
            return;
        }
        // Signed out, or known only by its file: from Downloaded songs.
        let by_its_file = short_id(&saved.clip_id) == saved.clip_id;
        if (by_its_file || !self.signed_in)
            && let Some(song) = self.downloaded_song(&saved.clip_id)
        {
            self.resume_at = Some((song.id.clone(), saved.seconds));
            self.playing_from = ViewKey::Downloaded;
            self.resume = None;
            return self.play(song);
        }
        if by_its_file {
            return speech::say_error(&tf("{0} isn't in the download folder any more.", &[&saved.title]));
        }
        if !self.signed_in_or_say() {
            return;
        }
        self.resume_at = Some((saved.clip_id.clone(), saved.seconds));
        match self.find_song(&saved.clip_id) {
            Some(song) => self.play(song),
            None => self.net.send(Command::ResumeSong { clip_id: saved.clip_id }),
        }
    }
}

/// "Windows", "macOS" or "Linux".
fn system_name() -> &'static str {
    if cfg!(windows) {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(target_os = "linux") {
        "Linux"
    } else {
        std::env::consts::OS
    }
}

/// What a report says about the system, so a problem on one Tin Pan's author has no device for can be found:
/// the system and its version, the processor, on Linux the desktop and display server, and the screen reader
/// speech goes through. At most 120 characters, as the report relay keeps.
fn system_description() -> String {
    let mut parts = vec![format!("{} ({})", system_version(), std::env::consts::ARCH)];
    if cfg!(target_os = "linux") {
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
        let shown = [desktop.as_str(), session.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" on ");
        if !shown.is_empty() {
            parts.push(shown);
        }
    }
    parts.push(format!("speech: {}", speech::output_name()));
    parts.join(", ").chars().take(120).collect()
}

/// The system's own name for its version: "macOS 15.1", "Ubuntu 24.04.1 LTS", or just the system.
fn system_version() -> String {
    #[cfg(target_os = "macos")]
    if let Ok(out) = std::process::Command::new("sw_vers").arg("-productVersion").output()
        && let Ok(version) = String::from_utf8(out.stdout)
        && !version.trim().is_empty()
    {
        return format!("macOS {}", version.trim());
    }
    #[cfg(target_os = "linux")]
    if let Ok(release) = std::fs::read_to_string("/etc/os-release")
        && let Some(name) = release.lines().find_map(|l| l.strip_prefix("PRETTY_NAME="))
    {
        return name.trim().trim_matches('"').to_string();
    }
    system_name().to_string()
}

/// The end of Tin Pan's log, with the user name taken out.
fn read_recent_log() -> String {
    let user = std::env::var("USERNAME").or_else(|_| std::env::var("USER")).ok();
    tinpan_core::logging::recent(&logging::path(), user.as_deref())
}
