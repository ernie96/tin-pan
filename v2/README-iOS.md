# Tin Pan on iPhone

Tin Pan for iPhone is a work in progress, first released with 2.13.0. Expect things that don't work yet, and
please report them (More options, Report a problem). It's built on the same Tin Pan code as the desktop and Android
apps, so it has the same features, worded the same way, in the same four languages. So far it has been tried on one
iPhone and in the simulator on GitHub's Macs.

It needs iOS 15 or later. It speaks through VoiceOver, and how much it says is set in Settings, Tin Pan speaks.

## Getting it

There is no App Store listing, and no signed build, because that needs an Apple developer account. Each release
has TinPan.ipa, an unsigned app. Each change to main is also built on GitHub (`.github/workflows/build-ios.yml`)
and kept for 30 days as that run's TinPan-iPhone download (TinPan-unsigned.ipa).

To put it on your iPhone, sign it with your own Apple ID, using Sideloadly (on Windows or a Mac) or AltStore. With a
free Apple ID, the app stops opening after 7 days, and you sign and install it again.

## Signing in

Sign in, in More options, opens Suno's own sign-in page, with a Sign in with Google button above it.

For a Suno account that signs in with Google, signing in with Google on Suno's page, with your Google password, is
what has worked so far. Sign in with Google, the button above the page, opens Safari's sign-in sheet; signing in
there with a passkey has failed, and it's still being worked on. Other ways of signing in (email, Apple, Discord
and the rest) are on Suno's page, as on the desktop.

## The main screen

- The line at the top is what Tin Pan last said. VoiceOver reads each line as it's said.
- Below it is your library, or the list you opened. Double-tap a song to play it.
- A song's actions (Like, Download, Lyrics, Make from it and the rest) are in VoiceOver's actions rotor: swipe up
  or down on the song. They also come up when you touch and hold it. Mark or unmark is among them.
- Below the list is the song that's playing or paused. Double-tap it to hear how far in it is.
- Below that are the player buttons: previous, play or pause, next, back 10 seconds, stop and forward 10
  seconds. Songs go on playing with the phone locked. The lock screen and Control Center have previous, play or
  pause, next and the place in the song, which you can move; a headset's buttons work too.
- Close, at the top left, closes the list or tab you're on. VoiceOver's two-finger scrub does the same.

## The menus

- Navigation, at the top left: your library, searching and filtering it, playlists, listen history and the trash;
  then Trending, the people you follow, Explore, contests, hooks, searching all of Suno, and notifications.
- Make and More options, at the top right. Make has Create a song, uploading and the other ways of making songs
  and sounds, your personas and custom models, and cleaning up a song file. More options has Playback, the marked
  songs, Download all, your account, Listen for Credits, Settings, help, Refresh, and Sign in or out.

Help for here, in More options, says how to use the screen you're on.

## Tabs

Create a song, and whatever you make from a song, open as tabs in a bar at the bottom of the screen, after the
list's own button. A tab stays open after you send it, so you can make another variation. Close tab is at the end
of each form, in the tab button's actions, and in its touch-and-hold menu. The longer forms have headings (Lyrics,
Style, Model and voice), which VoiceOver's rotor can move by.

## Where downloads go

Downloads are in the Files app, under On My iPhone, Tin Pan. The lyrics, timed lyrics, details and cover you choose
in Settings go next to each song.

## How it differs from the desktop and Android

- There are no keyboard shortcuts. Everything is in the menus and a song's actions.
- Where sound goes is the iPhone's own choice: Audio output, in Playback, opens the iPhone's picker, the same as in
  Control Center. There's no second output to switch to. The playback speed and the sleep timer are in Playback too.
- There's no list of downloaded songs. They're in the Files app, which can play them.
- Songs are turned into WAV files before they play, because the iPhone's player can't be relied on to play
  Suno's songs as they come. This takes a moment when a song starts.
- Clean-up runs on the phone itself, with sunscreen built in, as on Android.

## Not finished on iPhone

- It has been tried on only one iPhone, and much of it hasn't been tried on a phone at all.
- With no song playing, the iPhone stops an app soon after you leave it or lock the phone. Keep Tin Pan open until it
  says an upload or a download is done.
- Sign in with Google, the button above Suno's page, fails with a passkey.
- There's no signed build or App Store listing. Check for updates opens the release page, and you sign and install
  the new TinPan.ipa yourself.

## Building it yourself

On a Mac with Xcode, Rust with `rustup target add aarch64-apple-ios aarch64-apple-ios-sim` (on an Intel Mac,
`x86_64-apple-ios` in place of `aarch64-apple-ios-sim`, for its simulator), and XcodeGen (`brew install xcodegen`):

```sh
cd v2
for target in aarch64-apple-ios-sim aarch64-apple-ios; do
  CARGO_PROFILE_RELEASE_STRIP=false cargo rustc --release -p tinpan-mobile --target $target --crate-type staticlib
done
cd ios
xcodegen
open TinPan.xcodeproj
```

Only the static library is built, on purpose: with a shared library beside it, Xcode would link that instead, and
the app wouldn't hold Tin Pan's own code.
