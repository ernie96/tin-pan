# Tin Pan on Android

Tin Pan for Android is an early test version, first released with 2.12.0. It has the same features as the desktop
app, worded the same way, in the same four languages, but it has only been tried on one phone and on the emulator. Please report
what you find: More options, Report a problem, and Suggest a feature. Reports go privately to Tin Pan's author and
say they come from Android and which version. A problem report can include Tin Pan's log.

It needs Android 8.0 or later on a 64-bit phone (arm64). It speaks through your screen reader, TalkBack or another,
and how much it says is set in Settings, Tin Pan speaks.

## Installing it

There is no Play Store listing. You install the APK yourself:

1. Download TinPan.apk from the newest release on the repository's Releases page, on the phone or onto it.
2. Open it. The first time, Android asks you to allow the app you opened it from (your file manager, browser or
   messaging app) to install apps. Allow it, then go back and install.
3. A newer TinPan.apk installs over the old one and keeps your sign-in and settings.

## The main page

- The top line is what Tin Pan last said. Your screen reader reads it when it changes.
- Below it is your library, or the list you opened. Double-tap a song to play it.
- Below the list is the song that's playing or paused. Double-tap it to hear how far in it is.
- Below that are the player buttons: previous, play or pause, next, back 10 seconds, stop and forward 10 seconds.
  Songs keep playing with the screen off, and the lock screen and a headset's buttons work too.
- A song's actions (Like, Download, Lyrics, Make from it and the rest) are in your screen reader's actions menu.
  They also come up when you double-tap and hold the song.
- Mark or unmark, in a song's actions, marks songs, so the marked-songs entries act on them all.

## The three menus

- Navigation, the button at the top left: your library, searching and filtering it, playlists, listen history and
  the trash; then Trending, the people you follow, Explore, contests, hooks, searching all of Suno, and notifications.
- Make, at the top right: Create a song, uploading, speech, sounds, Lyrics mashup, your personas, voices and custom
  models, community styles, new playlists, cleaning up a song file, and the watermark tools.
- More options, the phone's own menu button at the top right, in groups: Playback; the marked songs; Download all and
  exporting the catalog; your credits, plan and Listen for credits; and Settings, help, reports, contact, donate,
  Check for updates, and Sign in or out.

Help for here, in More options, says how to use the screen you're on.

## Tabs

Create a song and whatever you make from a song open as tabs. Make from it covers extend, cover, remaster and
the others. The longer forms have headings (Lyrics, Style, Model and voice), so your screen reader can go from one part
to the next. Make speech and Make sounds open as tabs too. The tabs are in a bar at the bottom of the screen, after
the list's own button.

A tab stays open after you send it, so you can change something and make another variation. Several can be making
songs at once. Close tab is at the end of each form, in the tab button's actions, and on a long press of the tab
button. Back from a tab goes to your list and leaves the tab in the bar. Two tabs with the same name are numbered.

## Where downloads go

- Songs go to Music/Tin Pan, and videos to Movies/Tin Pan.
- A song saved with its lyrics, timed lyrics, details or cover goes to Download/Tin Pan instead, with those files
  next to it, because Android only takes audio in the Music folder. You choose these extra files in Settings.
- On Android 8 and 9, downloads go to Tin Pan's own folder, Android/data/land.melendez.tinpan/files, and from
  there into Music, Movies or Download.

Download WAV asks first, as on the desktop, because Suno counts a WAV against your downloads. The question says how
many you have left.

## Clean-up

Clean-up runs on the phone itself: sunscreen 0.8.0 is built into the app, and nothing is uploaded. You set its
steps in Settings, Clean-up, including a reference song to match the tone of. Downloads can be cleaned up as they
come in, or you can clean up a song file with Make, Clean up download.

## How it differs from the desktop

- There are no keyboard shortcuts. Everything is in the menus and a song's actions.
- The audio output, the second output and switching between them are in Playback, in More options. So are the playback
  speed and the sleep timer.
- There's no list of downloaded songs. Your phone's own music player has them, from the Music folder.
- The app is always dark. It doesn't follow the phone's light setting.
- Check for updates opens the release page for a new version, as the desktop does where it can't update itself. A
  release only counts for the phone when it has a `TinPan.apk`.
- The message about Tin Pan, when there is one, shows once when the app starts, as on the desktop.

## Releases

A release's Android file is TinPan.apk, for 64-bit phones, on the Releases page next to TinPan.exe. It's built on
GitHub (`.github/workflows/build-android.yml`) when a v2 tag is pushed, signed with Tin Pan's Android release key, and
signed for the updater with the same key as the desktop's files. Each push to main also builds one, kept for 30 days
as that run's TinPan-Android artifact.

The release key is made once, with `make-release-key.ps1` in this folder. The script keeps it outside the
repository and, with `-SetSecrets`, puts it on GitHub as the ANDROID_* secrets the build reads. Every later release
has to be signed with that same key, or phones won't install it over the one they have. So keep a copy of the key
file and its password somewhere safe.

A phone with a test build on it (`app-arm64-v8a-debug.apk`) can't install a release over it, because they're signed
with different keys. Uninstall the test build first; you'll sign in again afterwards.

## Not finished on Android

- There's no Play Store listing.
- If Android closes Tin Pan in the background to free memory, the open tabs are lost, with what you typed in them.

## Building it yourself

On Windows, with the Android SDK and an NDK, JDK 17 or later, Rust with
`rustup target add aarch64-linux-android x86_64-linux-android`, `cargo install cargo-ndk`, and CMake and Ninja:

```powershell
cd v2\android
.\build.ps1
```

It builds Tin Pan's own code for phones and the emulator, then the APKs in `app\build\outputs\apk\debug`:
`app-arm64-v8a-debug.apk` for phones, `app-x86_64-debug.apk` for the emulator, and `app-universal-debug.apk`
with both. `.\build.ps1 -Release` builds the release APKs in `app\build\outputs\apk\release` instead. They're
signed only when TINPAN_ANDROID_KEYSTORE, TINPAN_ANDROID_KEYSTORE_PASSWORD, TINPAN_ANDROID_KEY_ALIAS and
TINPAN_ANDROID_KEY_PASSWORD are set.
