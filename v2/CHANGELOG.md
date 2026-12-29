# Tin Pan changes

## 3.0.0

Every window, menu, list and form of the desktop app has been gone over and rearranged. Every command is still there
with the key it had. Some are in a different menu now; Ctrl+F1 lists them all, and Enter there runs one.

### New

- Stems on this computer, in the Song menu under Break into parts, splits a song without using credits: into vocals and
  instrumental, or into vocals, bass, drums and other. Tin Pan does it itself, with no other program to install. The
  first time, it downloads the model that does it, 59 MB for two stems or 89 MB for four. The stems are saved as WAV or
  MP3 in a folder of their own in your download folder. On a fast laptop, two stems took about a third of the song's
  length and four about half; an older computer takes longer. The status bar says how far it is, and the same command
  stops it. This isn't in the phone apps.
- Find the tempo and key, in the Song menu under Change the audio, says a song's key as well as its tempo, on the phones
  too. When Suno doesn't know the tempo, Tin Pan listens to the song and works it out. It always works out the key that
  way, and can be wrong: of 32 songs whose key was known, it got 17 right, and 7 more were a closely related key.
- Downloaded songs, in the Library's lists and the Library menu, has the songs in your download folder. They play from
  their files, so it works signed out and without a connection. F5 reads the folder again. Songs downloaded before this
  version go by their file's name until you open the list while one of your other lists has them loaded.
- When a song can't be played from Suno and you've downloaded it, Tin Pan plays the downloaded file.
- Playback speed, in the Playback menu, plays songs at 50 to 200 percent, keeping their pitch: Shift+F11 is slower and
  Shift+F12 faster. It only changes how you hear the song, and lasts until you close Tin Pan.
- Sleep timer, in the Playback menu, pauses the music after 5 minutes to 2 hours, getting quieter over the last 10
  seconds, or stops it when the song ends.
- Tin Pan is dark when Windows is. Colors, in Settings under General, sets light or dark instead. It changes the next
  time Tin Pan starts.
- On a Mac, Tin Pan can update itself, from a folder it can write to, such as Applications. That hasn't been tried on a
  real Mac yet. If it fails, you keep the version you have.

### The main window

- Under the tabs, next to Previous, Stop, Next and the volume, Tin Pan now shows the song that's playing and how far in
  it is. The play button says Play or Pause, whichever it will do.
- A status bar at the bottom shows how many songs the list has, how many are being made and the credits left. It
  doesn't speak by itself.
- The heading over the songs says which list they're from.
- The Discover tab has buttons for Search Suno, Find a creator, Open a Suno link and Refresh.
- Ctrl+3 opens Trending, as in Tin Pan 1.
- With no notifications, the list on the Account tab says so, instead of being a list with nothing in it.
- Tin Pan has an icon.

### Menus

- The new Create menu has New song, Upload a song, Make speech, Make sounds, Lyrics mashup, Personas, Make a voice,
  Custom models and Browse community styles. They were in the Library menu.
- In the Song menu, Make from it had grown to 22 commands. Change the audio now has Replace a section, Change speed,
  Reverse, Crop, Fade in or out and Find the tempo and key. Break into parts has Stems, Split into 12 stems, Pull out one part
  and Its stems so far. Making a new song from this one is still under Make from it.
- Marking songs, and editing the marked ones together, is under Marked songs in the Song menu.
- Playlist commands are under Playlists in the Library menu. Listen history is in the Library menu too, and Show Up
  next in the Playback menu.

### Settings

- The Settings tab is a list of categories: Suno account, General, Speech, Playback, Downloads, Clean-up and AnyAudio.
  Arrow to one, and Tab goes to its settings. Changes are still kept as you make them.
- It says whether you're signed in, and whether an AnyAudio API key is saved.
- The clean-up's widening amount is in percent, instead of tenths.

### Forms and lists

- Long forms are in groups with a title, which your screen reader says when you go into one. The Create window starts
  with the description and the title, then Lyrics, Style, Model and voice, and More options. Choosing a MIDI file is
  under More options.
- Lists you choose from have a button that says what choosing does: Open, Play, Restore, Copy. Enter still does it.
- When something is missing or can't be read, more of the forms put you in that box as they say what it is.
- Batch edit marked songs is now called Edit the marked songs together.
- Windows are as big as what's in them, and keep their spacing when Windows is set to a larger text or display size.

### Fixed

- In Ukrainian on Windows, long lines in a text box broke in the middle of words. They break between words now.
- Opening Explore or another list from the Discover menu, before the Discover tab had been opened, also loaded
  Trending and said how many songs it had.
- Opening one of Suno's lists while signed out said nothing. Now it says to sign in first.

### Android and iPhone

- Below the list is the song that's playing or paused. Double-tap it to hear how far in it is. The play button says
  Play or Pause.
- Personas is in Make now, instead of Navigation. Find the tempo and key, and Its stems so far, are in a song's Make
  from it, instead of Related songs.
- More options is in groups on Android: Playback, the marked songs, the whole list, your account, then Settings and
  help. On the iPhone it's in the same order.
- Playback speed and Sleep timer are in Playback, in More options. Downloaded songs is only on the desktop.
- The longer forms have headings, and Settings is in the same order as on the desktop.
- When something goes wrong in the app itself, such as a file that can't be copied, a problem report's log now has the
  reason.
- What changed on the iPhone hasn't been run on one yet.

### AnyAudio

- Upload to AnyAudio sends the song as an MP3 on macOS and Linux too, so you no longer have to choose a file there. You
  still can, to send your own version.
- The Android and iPhone apps have Upload to AnyAudio, in a song's actions, with the same options as the desktop. The
  AI generated tag is ticked to start with, and Tin Pan warns you before it's taken off. The API key is asked for the
  first time and kept encrypted on the phone; Settings, under AnyAudio, sets another one or removes it.
- Fixed on Android: a form sent while the file you chose for it was still being copied went without that file. Tin Pan
  now says it's still being copied.
- A real upload from macOS, Linux or a phone hasn't been tried yet. If one doesn't work, please report it.

## 2.15.0

- Song menu, Sharing, Upload to AnyAudio sends a finished song to your account on AnyAudio (anyaud.io) and copies its
  link. You choose the title, description, tags, who can open it, comments, likes and the rest of what AnyAudio lets
  an upload set.
  - It needs an API key, which you make on their site: from your home page there, Services, then the API tab. Give it
    only the audio.upload scope. Tin Pan asks for the key the first time and keeps it encrypted. Tin Pan's Settings tab
    sets another one or removes it.
  - The AI generated tag is ticked to start with. If you take it off, Tin Pan warns you that this may break AnyAudio's
    terms, and asks before it does.
  - On Windows the song is sent as an MP3. On macOS and Linux you choose an MP3 or FLAC file to send; that hasn't been
    tried there yet. The phone apps don't have it.

## 2.14.2

All of Tin Pan 2's code was read through for bugs, and what turned up is fixed here. No feature was added or taken out.
What could be tested without Suno was; the rest, and everything in the phone apps, hasn't been tried yet.

### Making songs

- Fixed: when the models, personas or workspaces were read again, the Create window could change which one you had
  chosen without saying so.
- Fixed: a description was dropped when Mumble or Instrumental was ticked as well.
- Fixed: Reuse prompt left the persona ID you had typed before, so the new song used it.
- Fixed: Style boost, Style ideas, a lyrics rewrite and a mashup's lyrics could land in another form than the one
  that asked.
- Fixed: Cover ticked Instrumental when the song's lyrics didn't load. Back to the original words now says they
  didn't load, and leaves the Lyrics box alone.
- Fixed: Sample it and Build a song around it ignored a start or end time they couldn't read. Now Tin Pan says so.
- Fixed: a captcha you had passed was lost if a dialog was open in Tin Pan at that moment. Several songs that need one
  now share a single captcha.
- Fixed: Listen for Credits' captcha was worded as if it were for a song. If you don't pass it, the task goes back.
- Fixed: many forms closed and lost what you had typed when something was missing. They now say what's missing and stay
  open.
- Fixed: Batch edit marked songs dropped a space at the end of the title prefix. With nothing filled in, it now says so.
- When the chosen model takes no weirdness or style influence numbers, Tin Pan says so before sending for Vary across
  takes too.

### Uploading

- Fixed: an upload Suno had taken was called failed when only its title or lyrics couldn't be saved. Tin Pan now says
  that part didn't work.
- A song of the wrong length keeps the upload form open on the desktop, and is refused before it's sent on the phones.
- Song tempo says when Suno is still working the tempo out, instead of saying there is none.

### Lists

- Fixed: only the first page of your liked songs, personas, workspaces and trashed playlists was read. Liked songs
  goes up to 2,000. If a later page of them doesn't load, you get the ones that did, and Tin Pan says so.
- Fixed: a reload that failed emptied the playlists and personas.
- Fixed: a new cover picture didn't show until the list was read again.
- The family tree's words (cover, mashup, stem and so on) are translated.

### Playing and downloading

- Fixed: songs Suno is still making didn't play in Tin Pan's own player, because they come in another format until
  they're finished. What there is so far plays, and isn't kept as if it were the whole song.
- Fixed: about one encrypted song in 2,000 was taken for an MP3 and didn't play.
- Fixed: Enter pressed twice fetched the song twice.
- Fixed: Stop didn't call off a next song that was still being looked for.
- Fixed: F9 while a song was on its way could step through the wrong list, and an Up next song could end with "End of
  library." when there was more to play.
- Fixed: a failure that had nothing to do with the next song could stop it from playing.
- Fixed: Suno's hidden player could take the focus, and its page stayed open after a failure.
- Fixed: the Song menu could still show the entries for the song selected before, so Like could remove a like.
- Fixed: clean-up could wait forever when sunscreen wrote a lot of messages.

### Speech

- Fixed: with "Only errors and what I ask to hear" chosen in Settings, some errors and some things you ask for, such as
  the audio output and whether Tin Pan is up to date, weren't said.

### Signing in, settings and the rest

- Fixed: with the computer's clock set wrong, Tin Pan asked Suno for a new sign-in token for every request, or went on
  using one that had ended.
- Fixed: when Suno refused something, its reason wasn't said.
- Fixed: a change could be sent twice when Suno's server took too long to answer.
- Fixed: signing out left the last account's name, plan limits, workspaces and songs waiting for a captcha behind.
- Fixed: a settings file that couldn't be read was overwritten with the defaults. It's now set aside first.
- Fixed: Export catalog and Strip Suno watermark could leave a broken file in place of the old one when they failed.
- Fixed: Check Suno watermark gave up after 30 seconds, too soon for a slow connection. Strip Suno watermark missed
  content credentials that go by their other names.
- Fixed: short Suno links ending in a hyphen or underscore didn't open.
- Fixed: lyrics obfuscation changed tags that were inside a line, such as [soft].
- Fixed: lyrics and styles in Cyrillic were measured in bytes rather than letters.
- Fixed: some long jobs, such as the tempo or the watermark check, held up everything else.
- Fixed: starting Tin Pan a second time didn't bring it forward when one of its dialogs was open.
- Fixed: Check for updates said nothing if you pressed it during the check at startup.
- Fixed: a crash when Windows shut down with Tin Pan open.

### Android and iPhone

- Fixed: the Up next list didn't follow what was playing. It now closes when its last song starts.
- Fixed: your name stayed in the title after signing out.
- Fixed: a song Suno was still making could be downloaded half finished.
- Fixed: a page or captcha that came while Tin Pan was in the background was lost.
- Fixed: a song that won't play is now said and skipped, and isn't kept to fail again.
- Fixed: restoring a song from the trash stopped it if it was playing.
- Android: a page of your library that didn't load was asked for over and over.
- Android: there was no playing notification, so the phone could stop the song once you left Tin Pan.
- Android: a headset's play button could start a song over the ones you were rating in Listen for Credits.
- Android: pressing Tin Pan's icon, or connecting a keyboard or a braille display, no longer closes the page you had
  open.
- iPhone: the lock screen has next, previous and a position slider in place of the 10-second buttons.
- iPhone: the keyboard no longer covers the field you're typing in, and dragging down puts it away.
- iPhone: the next song starts with the screen locked, and the help describes the iPhone's own gestures.
- iPhone: Settings no longer offers an output device, which an iPhone app can't choose. Playback, Audio output opens
  the iPhone's own list.
- iPhone: the update check never found a new version, because the releases had no signature for the iPhone app.

## 2.14.1

- Fixed: Mashup with the marked song, Sample it and Build a song around it refused to start in 2.14.0, saying none of
  your plan's models could make them. Tin Pan was going by a list from Suno that never mentions them.
- Fixed: with a description, the Style box was ignored, and the Voice choice with it. The style you type is now used.
  Exclude styles with a description works too: Tin Pan switches to Suno's older description mode for it.
- Fixed: the Title box was ignored with a description.
- Fixed: Join the marked songs in Studio used the first song's own Studio project, which could have changed an
  arrangement you made there. It now makes a new project each time. The way it joins was tried against Suno: two songs
  came out as one, the length of both together.
- New: Song menu, Related songs, Its family tree. It lists the songs a song was made from and how, back to the first,
  then the songs made from it. Suno lists only public covers and remixes, so your own show when they're in a list
  Tin Pan has loaded; the phone apps show only the public ones.
- New: Cover picture can use Suno's newer pictures, in three qualities (1, 25 or 50 credits). Tin Pan says what Suno took.
- Credits and remix count says cover, mashup, stem and so on instead of Suno's letter codes.

## 2.14.0

- The Create window is one form now, laid out like Cover's, with a single Create button at the end. With the
  Lyrics box empty, Suno writes the words from your description; words in the Lyrics box are used as they are.
  Write lyrics and Rewrite my lyrics now put their result straight into the Lyrics box, and Back to my words
  undoes it.
- New in Create: Variety (v6 and later), Song length with your own lyrics (10 seconds to 6 minutes), Mumble (the
  singer sings sounds instead of words), My taste (Suno shapes the song, and if you like the lyrics, by what you
  make and like), and a melody from a MIDI file to go with a description. Descriptions use Suno's newer
  description mode, as its own Create page does; a check box switches back to the older one, which a persona
  always uses. Suno's v6.1 and v6.1-wild show in the Model list once your plan offers them.
- Song menu, Make from it, has new entries:
  - Split into 12 stems: Suno's Auto Split (50 credits, Pro and Premier).
  - Pull out one part: one group such as drums (Split from Mix), or one of about 240 instruments (Advanced
    Split, Premier). Suno sends back the part and the song without it, two versions of each; Its stems lists them.
  - Add vocals and Add instrumental.
  - Replace a section: up to two minutes made again, with new words or none. Suno sends it back with up to 15
    seconds of the song either side, as a song of its own.
  - Mashup with the marked song, Sample it, and Build a song around it (best on a stem).
  - Join the marked songs in Studio: the songs one after another in a Suno Studio project, exported as one
    song. This is the first part of Studio in Tin Pan, and it hasn't been tried against Suno yet.
- Cover has Mumble, Variety and Song length too. Reuse prompt fills in Variety, Mumble and Song length, and song
  details say Variety and Mumble.
- Account menu, My taste, reads out Suno's own summary of your taste.
- Remaster offers only the models Suno lists for your plan; the three older ones Tin Pan added are gone.
- Everything above except joining in Studio was tried against Suno. Mumble didn't take on the account it was tried
  on, because Suno has it switched off there; Suno does that for accounts without the feature.
- The Android and iPhone apps have all of this too. For Mashup on a phone, mark the other song first. None of it
  has been tried on a phone yet.

## 2.13.0

- Tin Pan for iPhone, a work in progress: TinPan.ipa, for iOS 15 or later. It isn't signed, so you sign and
  install it yourself with Sideloadly or AltStore and your Apple ID. It has the same features as the Android app,
  but it has been tried on only one iPhone, and parts of it don't work yet. Signing in with Google on Suno's page,
  with your Google password, works; the Sign in with Google button above the page fails with a passkey. Please
  report what you find (More options, Report a problem). v2/README-iOS.md covers installing it.
- Nothing has changed in the desktop and Android apps.

## 2.12.0

- Tin Pan for Android, a first test release: TinPan.apk, for 64-bit phones on Android 8.0 or later. It has the
  same features as the desktop app, in the same words and languages. Create and whatever you make from a song open
  as tabs that stay open for more variations, and the menus are Navigation, Make and More options. It has only
  been tried on one phone and on the emulator, so please report what you find (More options, Report a problem).
  v2/README-Android.md covers installing it and how it differs from the desktop.
- Download WAV, and Download with WAV chosen in Settings, now ask first, since Suno counts a WAV against your
  downloads. The question says how many downloads you have left, or that the song was downloaded before and
  won't count. Download all and the marked songs ask once, saying how many of the songs Suno will count.
- The check for updates no longer holds up other requests while GitHub is slow to answer.

## 2.11.0

- Song menu, Make from it, Reuse prompt (Ctrl+Alt+Shift+R): opens the Create window filled with the song's title, lyrics or
  description, style, styles to exclude, weirdness and style influence, persona and model, as Suno's own
  Reuse prompt does, without covering the song. Change what you like and create a new song. Thanks to urh2006
  for asking for it.

## 2.10.0

- The Library tab has two more lists after your songs: Liked songs (every song you liked, yours and other
  people's) and Listen history (the songs you played on Suno, newest first). Enter opens one and F5 loads it
  again. Liked songs hasn't been tried against Suno yet; Listen history is the same list the Discover menu
  already opened.
- In the Create window and the forms that stay open, these keys now work as they do in the main window: F2,
  Shift+F2, F5, Ctrl+N, Ctrl+R, Ctrl+Shift+R, Ctrl+Shift+B and Ctrl+Shift+F.
- The sign-in page can save and fill in your password, as Help already said it could.
- Suno's hidden player and its check page can no longer open other windows or go to sites other than Suno.
  On Linux only the other windows are stopped.
- The audio output lists say "chosen" after the output in use.
- In Settings, a clean-up value can only be changed while its step is ticked, and Sign out only while you
  are signed in.
- The key guide (Ctrl+F1) has a "More you can do" section for the commands it left out, and says that WMA
  files are converted before uploading on Windows.
- Counts are said properly in every language ("1 song", "2 songs"), and several messages that said the same
  thing in different words now use the same words.
- Premier upload: when sending a part failed and the second try worked, Tin Pan went on with the failed one.
  Fixed.
- Inside, the code was tidied and sorted into smaller files. Nothing was taken out.

## 2.9.0

- The Mac version now runs on Intel Macs too, not only on Macs with Apple silicon. It's one TinPan.dmg for
  both. The Intel side hasn't been tried on an Intel Mac yet.
- Tin Pan no longer talks in the system's own voice when no screen reader is running. While another app was in
  front, its messages (a song ready, a download done) were spoken through Windows speech, speech-dispatcher
  or the Mac's voice, which anyone not using a screen reader heard from the speakers. Now they go only
  through a running screen reader (NVDA, JAWS, Narrator, VoiceOver, Orca, Linda and others); without one, Tin
  Pan stays quiet and its messages are still in Help, Message history. With an older Orca, or Linda with its
  speak service off, Tin Pan still speaks through speech-dispatcher while that screen reader is running. A screen reader started after Tin Pan is found within a
  minute.

## 2.8.0

### New

- A song's information (Alt+Enter) and details (Ctrl+I) now say the weirdness, style influence and audio
  influence it was made with, as percentages, plus the styles it was told to leave out and its key, when Suno
  gives them.

### Fixed

- "Create from description" sent your description as the song's lyrics, so Suno could sing the description
  word for word. It now goes to Suno as a description, the way Suno's own Create page sends it, and Suno
  writes the lyrics. Thanks to seedy60 for the fix.

## 2.7.1

- Clean-up uses version 0.8.0 of the clean-up tool (was 0.7.1). It cuts less on songs made with Suno v6,
  whose highs 0.7.1 took for haze and left slightly dull. A song that stops dead now gets a 3 second
  fade-out; the tool has no setting to turn that off. "Rebuild the top octave" leaves songs alone that already reach 19.5 kHz.

## 2.7.0

- Live lyrics can also read the lines Suno doesn't time, such as hums ("hmm hmm hmm"), "ooh"s and backing
  vocals. Shift+F4 (Playback menu, Read hums and backing vocals too) or Settings turns it on and off; it's
  off to start with. Tin Pan takes those lines from the song's written lyrics and reads each one between the
  timed lines around it, so it can come a little early or late. A song whose lyrics Suno didn't time at all
  still has nothing to read.

## 2.6.0

- The Create window and the Cover, Extend, Remaster, Use as inspiration, Make speech and Make sounds forms
  have a Workspace choice: My Workspace, or one of your other workspaces. Tin Pan adds the new songs to the
  one you choose as soon as Suno starts them, and says so if Suno doesn't take them. The Create window keeps
  your choice, and F5 there loads your workspaces again.
- Suno's player, which Tin Pan uses when it can't fetch a song itself, no longer gets permission to use the
  microphone. Without it the page can't see the names of your audio outputs, so a song played that way goes
  to the default output even when another one is chosen in Settings, and Tin Pan says so.

### Fixed

- On some computers, making a song when Suno asked for its check gave "Error running JavaScript" messages
  and then stopped, and the check failed with "turnstile is not defined". Tin Pan now waits until the hidden
  page has really loaded before running the check, loads the check again if the page drops it, and no longer
  shows those error messages.
- Adding songs to a playlist or taking them out said it worked when Suno turned some of them down. It says
  so now.
- Strip Suno watermark on an M4A file could leave a copy that didn't play, and missed credentials stored in
  another kind of box. The copy keeps the file's layout now, and those credentials go too.
- Check Suno watermark said a file was verified when Suno's answer wasn't one Tin Pan knew. It says the
  check was inconclusive now.
- A clean-up that failed partway could delete the clean copy you already had. It's kept now.
- Songs downloaded as FLAC or OGG weren't found again for playing, cleaning or other tools.
- Sign-in took cookies from any site whose name ended in "suno.com". It takes only suno.com and its own
  sites now, and a cookie read that fails is tried again instead of signing in with part of them.
- After signing out, answers still on their way for the old account could reach the window.
- A problem report could miss your Windows user name next to some letters, such as the Turkish dotted I.

## 2.5.1

### Fixed

- Choosing a command in a song's Applications key menu (or Shift+F10), or in a list's, did nothing, though
  its shortcut key worked. It runs now.

## 2.5.0

- The Cover, Extend and Use as inspiration forms have a Voice choice too: any voice, male or female.
- With your own lyrics, the Create window's Voice choice now goes to Suno as its own male or female setting,
  as Suno's Create page sends it, instead of as "male vocals" or "female vocals" in the style. A described
  song still gets those words in its style, since Suno has no voice setting for it.

### Fixed

- Batch edit marked songs: making them public or private didn't change them, though Tin Pan said it had.
  It now uses the same way as Make public.
- Batch edit's title prefix gave a song with no title the words "Untitled song" after the prefix. It gets the
  prefix alone now.
- Premier upload could wait forever when Suno kept saying to slow down, or keep retrying the same part
  without end. It stops and says so now.
- Some Premier upload messages were only in English.
- The Linux and Mac notes still said to download Tin Pan from GitHub's build pages; it's on the Releases page.

## 2.4.0

- Create window: Takes makes 1, 2, 3 or 5 takes at once (two songs each), and Vary across takes moves the
  weirdness or the style influence from low to high across them.
- Create window and the Cover, Extend and Use as inspiration forms: Lyrics obfuscation swaps the
  lyrics' letters for lookalike ones or adds invisible characters, for lyrics Suno's filter turns down. It's
  off unless you choose it.
- Upload a song offers Premier upload on the Premier plan: the file goes up in 5-second parts, Suno Studio
  joins them into one song, and the parts go to the trash. A part Suno refuses is sent again in smaller
  pieces, and a 1-second piece it still refuses is left out.
- Library menu, Browse community styles: the styles most used in Suno's songs for a word you type.
- Library menu, Export catalog to CSV or to JSON: the songs in the list shown, saved to a file.
- Song menu, Song tempo (BPM), from Suno's beat analysis.
- Song menu, Batch edit marked songs: a title prefix, more styles, or public or private, for all the marked
  songs at once.
- Song menu, Check Suno watermark asks Suno whether a downloaded file carries its content credentials, and
  Strip Suno watermark saves a copy of the file without them.

### Fixed

- A download whose file turned out to be an MP3, WAV, FLAC or Ogg was still saved with an .m4a name. It's
  named after what it is now.
- When moving many songs to the trash, or deleting them for good, failed partway, the songs Suno had already
  taken stayed in the list as if nothing had happened. They leave the list now, and the failure is said.

## 2.3.1

### Fixed

- Discover, Following didn't load: Suno stopped accepting how Tin Pan asked for the newest songs first.
- When the message about Tin Pan was open at start, the update check that should have run then was skipped
  until 6 hours later. It now runs once the message is closed.
- Closing Tin Pan, or installing an update, wrote "Unexpected error" to the log as Tin Pan shut down.
- A song file that came unencrypted, or as WAV, FLAC or Ogg, was taken for a broken file and the song played
  through Suno's player instead. Some songs still go to Suno's player because their file doesn't decode, and
  why isn't known yet; those now leave a line in the log that says what Suno sent.
- When Suno says to wait more than 10 seconds before trying again, Tin Pan no longer asks again at once (only
  to be refused again) and says to wait a minute.
- Shift+Up and Shift+Down could mark a contest that has no song, and count it among the marked songs.
- Report a problem could still close Tin Pan with some rare mixes of letters in the log.

## 2.3.0

- Tin Pan now also checks for a new version every 6 hours while it's open, not only when it starts. It says
  nothing unless there is one, and it waits to ask until Tin Pan is the window in front and no song is starting,
  no download is running and no other Tin Pan window is open. Saying No means it isn't offered again by itself.
  Settings, Check for new versions when Tin Pan starts, turns both checks off.
- When it starts, Tin Pan looks for a message from Ernesto about Tin Pan, such as a problem with Suno. A new
  one is shown once, in a window titled "Message about Tin Pan", when Tin Pan is the window in front and
  nothing is loading. Escape or Close closes it and the keyboard goes back to where it was.
- Library menu, Make speech: Suno reads words you type in a voice, with music under them or not, in a tone
  you describe and a male or female voice if you choose one.
- Library menu, Make sounds: a sound effect, sample or loop from a description, one-shot or loop, with a tempo
  and key if you want them. Both forms stay open like Cover, and the results join your songs.
- Discover menu, Listen history: the songs you played on Suno, as a list. Your hooks and Hooks you liked open
  the songs in your Hooks the same way.
- Library menu, Playlists in the trash: Enter on one brings it back.
- Account menu, Listen for credits stats: your ratings and credits earned, your streak and the next streak
  reward, and today's leaderboard.

## 2.2.0

- You can mark several songs in a list and act on them at once. Ctrl+Space marks or unmarks the selected song,
  Shift+Up and Shift+Down mark songs as you move, and Ctrl+A marks the whole list; marked songs say "marked".
  With songs marked, Delete moves them all to the trash (asking first), or out of a playlist or Up next;
  Shift+Delete, Add to playlist, Add to queue, Play next and the MP3, WAV and Download commands work on all
  of them too. Escape clears the marks. Other commands still act on the selected song.

## 2.1.2

### Fixed

- Listen for Credits always said Suno had no songs to rate. Suno now sends its tasks in a newer form, which
  Tin Pan skipped; it reads both forms now. Questions can be one choice, several choices or typed words, some
  with an Other answer, and a question that only applies after a certain answer stays greyed out until then.
  Tasks of kinds Tin Pan still can't show, such as making songs or video, are handed back to Suno.
- A free account's plan said "Plan unknown, not active". It says "Free plan" now.

## 2.1.1

- Settings no longer gives every field its own Alt+letter. Tab and Shift+Tab move through it as before.
- Custom models other people shared with you show up in the Create window's model list, named as shared.
- When Suno's sign-in service is busy, Tin Pan says how long to wait. When Suno no longer accepts a sign-in,
  Tin Pan says so and asks you to sign in again.

### Fixed

- Report a problem could close Tin Pan when the log held certain letters, such as the Turkish İ.
- The Donate window from the update offer could lose its place behind the offer; it opens over Tin Pan now.
- Sending a rating too early in Listen for Credits now moves to the song still to be heard, not always song A.
- Make a voice with no recording chosen now says to choose one, and a voice isn't made before Suno has
  finished taking the vocals out of the singing.

## 2.1.0

- Help, Contact the author lists Ernesto's email, Mastodon, the Telegram channel for news and updates, and
  Tin Pan's GitHub page. Enter opens the one you choose.
- Help, Donate lists ways to support Tin Pan (PayPal and Ko-fi). The update offer has a Donate button too.
- The update offer's text, with what's new, can now be read line by line.
- Search Suno (Ctrl+Shift+E, in the Discover menu) finds songs from everyone on Suno, not only yours.
- Up next: Ctrl+Shift+A queues the selected song to play after the current one, and Play next in the Song menu
  puts it first. Up next is a list in the Discover tab; Delete there takes a song out. When it's empty, the list
  you were playing carries on.
- Settings, "When a list ends, keep playing songs Suno picks": Suno's own autoplay, off unless you turn it on.
- Account, Listen for credits: rate songs for Suno and earn credits, in a window that plays each pair and asks
  Suno's questions about them.
- Library, Make a voice from your singing: a private voice persona from a recording of you singing, checked
  with a short phrase you record.

## 2.0.3

- Open a song someone shared with you: Ctrl+G, or Open a Suno link in the Discover menu. Paste a suno.com link,
  or a message with one in it. A link you've copied is already filled in. The song opens as a list in the
  Discover tab, ready to play.

## 2.0.2

Tin Pan now has test builds for Mac (TinPan.dmg, Apple silicon) and Linux (TinPan.AppImage), with speech
through VoiceOver and Orca. They haven't been tried with a screen reader yet, so please report what you find
with Ctrl+Shift+B (Cmd+Shift+B on a Mac); reports say which system they came from. README-macOS.md and
README-Linux.md explain how to install and use them and how the keys differ on a Mac.

### Fixed

- After signing out, the next start could sign you back in. It doesn't now.
- An unrelated failure, such as a like that didn't go through, could stop the next song from playing.
- After a search or signing out, songs from the old list could still turn up in the new one.
- Signing out now also forgets the account's personas, followed songs, Not interested marks and live lyrics.
- Fetching a song, lyrics, stems and a creator's songs no longer hold up likes and paging.
- Ctrl+Up and Ctrl+Down in a playlist move the song at once, and quick presses move the right songs.
- Deleting a playlist above the one you're in no longer jumps to another playlist.

## 2.0.1

### Fixed

- Enter in the all-commands list (Ctrl+F1) and Tin Pan's other lists to choose from (audio outputs, style
  ideas, lyrics drafts, personas, custom models, credits, a creator's playlists) didn't run the chosen line; it
  did nothing or closed the list. It runs it now, as in Tin Pan 1.
- Enter and Escape in the Lists box (Library and Discover) didn't reach it, so Enter didn't open a list. They
  work now, as do Delete and the Applications key there.
- Escape in the search box clears the search when there is one; otherwise it steps back as anywhere else.
- Enter in a field of Extend, Cover, Remaster and the other forms that stay open starts it, as in Tin Pan 1.
- A contest without a song stays in the Contests list; Enter on it says it has no song.
- If Suno ends your sign-in while Tin Pan is open, Tin Pan asks you to sign in again straight away.
- An unexpected error no longer closes Tin Pan: it says "Something went wrong" and writes the details to the log.
- Without the Microsoft Edge WebView2 Runtime, signing in, Suno's captcha and Suno's player say so instead of
  failing silently.
- Tin Pan's hidden Suno player could show up in Alt+Tab as "Suno player". It's out of Alt+Tab now and can't take
  the focus, and so is the Suno check window until it needs you to press its check box.

## 2.0.0

Tin Pan 2 is Tin Pan rebuilt, so it can come to macOS and Linux too. This release is for
Windows. Your settings and sign-in carry over. Most of what Tin Pan 1 did is here; the rest is coming in
updates.

What's different:

- The tabs are Suno's sections: Library (Ctrl+1), Discover (Ctrl+2), Account (Ctrl+4) and Settings (Ctrl+5).
  Library and Discover each have a Lists box on the left (your songs and each playlist; Trending, Explore,
  Contests and more) and the chosen list's songs on the right. Escape goes from the songs to the lists.
- Playlists are in the Library's Lists box instead of their own tab.
- Lists you open from a song (similar songs, the creator's songs, covers and remixes) open in Discover's Lists
  box instead of their own windows. Delete there closes one.
- Weirdness, style influence and the other percentages are sliders.
- Only one Tin Pan runs at a time; starting it again brings the open one forward.
- About says which screen reader speech goes through.

Fixed along the way: Stop now also calls off a song that's still starting, and Alt+F4 closes Tin Pan even when
Windows has put the focus on its hidden Suno player.

## 2.0.0-alpha.2

### Fixed

- After Suno's captcha, you're back in the window you were in (Create or a form), not always the main window.
- The update offer after startup waits while the sign-in window is open, so it can't land on top of it.

## 2.0.0-alpha.1

The first test build of Tin Pan 2, rebuilt so the same app can run on Windows, macOS and Linux. It uses the
same settings and sign-in as Tin Pan 1, and it updates itself the same way; Tin Pan 1 can update to it once a
2.0 release is out. Not everything from Tin Pan 1 is here yet.

- Tabs for Suno's sections: Library (your songs and playlists) and Discover (Trending, From people you follow,
  Explore and Contests), each with a list of lists on the left and its songs on the right. Account (Ctrl+4) and
  Settings (Ctrl+5) are tabs too.
- Songs play in Tin Pan, start at once when fetched ahead, and carry on through the list they started from.
- Make songs in a window that stays open (Ctrl+N), with Suno's captcha passed for you; you hear when they're ready.
- Make from it: Extend, Cover, Use as inspiration, Remaster, Get whole song, Stems, Change speed, Reverse, Crop,
  Fade, Make a video and Make a persona, in forms that stay open. Percentages are sliders.
- Similar songs, the creator's songs, covers and remixes, the original song, and comments.
- Playlists: make, rename, delete, add to, remove from and reorder.
- Downloads with the clean-up, filters, search, likes, sharing and the rest of the Song menu.
- Choose the audio output and a second one to switch to with Ctrl+Shift+F12.
- Choose how much Tin Pan says, in Settings.
