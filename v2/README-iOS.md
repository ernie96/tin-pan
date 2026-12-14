# Tin Pan on iPhone

Tin Pan for iPhone is being built and has no release yet. It's built on the same Tin Pan code as the desktop and
Android apps, so it has the same features, worded the same way, in the same four languages. It has only been started
in the iPhone simulator on GitHub's Macs. Nobody has run it on a real iPhone, or signed in to Suno with it, yet.

It needs iOS 15 or later. It speaks through VoiceOver, and how much it says is set in Settings, Tin Pan speaks.

## Getting it

There is no App Store listing, and no signed build, because that needs an Apple developer account. Each change to
main is built on GitHub (`.github/workflows/build-ios.yml`) as an unsigned app, kept for 30 days as that run's
TinPan-iPhone download (TinPan-unsigned.ipa).

To put it on your iPhone, sign it with your own Apple ID, using Sideloadly (on Windows or a Mac) or AltStore. With a
free Apple ID, the app stops opening after 7 days, and you sign and install it again.

## Signing in

Sign in, in More options, opens Suno's own sign-in page. For a Suno account that signs in with Google, use Sign
in with Google, the button above the page: Google doesn't allow its sign-in inside an app's page. The iPhone asks
whether Tin Pan may use suno.com to sign in; after Continue, Safari's sign-in sheet opens with the Google accounts
saved in Safari, and the page closes by itself once you're signed in. Other ways of signing in (email, Apple,
Discord and the rest) work on Suno's page as they do on the desktop.

The sheet's sign-in comes back the way Suno's own iPhone app's does, since Suno's sign-in service only sends it to
addresses Suno has allowed.

## The main screen

- The line at the top is what Tin Pan last said. VoiceOver reads each line as it's said.
- Below it is your library, or the list you opened. Double-tap a song to play it.
- A song's actions (Like, Download, Lyrics, Make from it and the rest) are in VoiceOver's actions rotor: swipe up
  or down on the song. They also come up when you touch and hold it. Mark or unmark is among them.
- Below the list are the player buttons: previous, play or pause, next, back 10 seconds, stop and forward 10
  seconds. Songs go on playing with the phone locked, and the lock screen, Control Center and a headset's buttons
  work too.
- Close, at the top left, closes the list or tab you're on. VoiceOver's two-finger scrub does the same.

## The menus

- Navigation, at the top left: your library, playlists, the trash, personas, searching, Trending, Explore,
  contests, listen history, hooks and notifications.
- Make and More options, at the top right. Make has Create a song, uploading and the other ways of making songs
  and sounds. More options has Playback, Download all, the marked songs, your account, Listen for Credits,
  Settings, help, Refresh, and Sign in or out.

Help for here, in More options, says how to use the screen you're on.

## Tabs

Create a song, and whatever you make from a song, open as tabs in a bar at the bottom of the screen, after the
list's own button. A tab stays open after you send it, so you can make another variation. Close tab is at the end
of each form, in the tab button's actions, and in its touch-and-hold menu.

## Where downloads go

Downloads are in the Files app, under On My iPhone, Tin Pan. The lyrics, timed lyrics, details and cover you choose
in Settings go next to each song.

## How it differs from the desktop and Android

- There are no keyboard shortcuts. Everything is in the menus and a song's actions.
- Where sound goes is the iPhone's own choice: Audio output, in Playback, opens the iPhone's picker, the same as in
  Control Center. There's no second output to switch to.
- Songs are turned into WAV files before they play, because the iPhone's player can't be relied on to play
  Suno's songs as they come. This takes a moment when a song starts.
- Clean-up runs on the phone itself, with sunscreen built in, as on Android.

## Not finished on iPhone

- It hasn't been run on a real iPhone.
- There's no signed build, release or App Store listing. Check for updates finds nothing, since no release has a
  TinPan.ipa.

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
