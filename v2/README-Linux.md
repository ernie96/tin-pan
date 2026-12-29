# Tin Pan on Linux

Tin Pan for Linux is an early test version, built on GitHub as an AppImage for 64-bit PCs (x86_64). It is
written to speak through Orca or Linda, but nobody has run it with either on a real Linux desktop yet, so
expect rough edges, and please report what you find: Ctrl+Shift+B reports a problem and Ctrl+Shift+F suggests a feature (both in the Help menu too). Reports go privately to Tin Pan's
author and say they come from Linux, which distribution, desktop and display server (Wayland or X11), and
what speech goes through; a problem report can include Tin Pan's log, with your user name taken out.

## What your system needs

Tin Pan uses your desktop's own GTK 3 and web engine, which most desktops that run Orca or Linda already have. On
Ubuntu or Debian these are:

```sh
sudo apt install libgtk-3-0 libwebkit2gtk-4.1-0 libglibmm-2.68-1 libfuse2t64
```

On older Ubuntu (22.04), the last one is `libfuse2`. Other distributions have the same libraries under their
own names: GTK 3, WebKitGTK 4.1, glibmm 2.68 and FUSE 2 (for AppImages).

You also need a keyring for the saved sign-in: GNOME Keyring, or KWallet with its Secret Service turned on.
Without one, Tin Pan works, but you sign in each time you start it.

## Getting it

Download TinPan.AppImage from the newest release on the repository's Releases page, then make it runnable
and start it:

```sh
chmod +x TinPan.AppImage
./TinPan.AppImage
```

## Keys

The keys are the same as on Windows: Ctrl+1 for the Library, F8 to play or pause, the Applications key or
Shift+F10 for a song's menu, F10 for the menu bar (Alt on its own doesn't open it on Linux), Ctrl+F1 for all commands, and so on.

A few desktops take some keys for themselves. If one doesn't reach Tin Pan, its command is also in the menu
bar, or you can free the key in your desktop's keyboard settings. Keys to watch for:

- Alt+F4 is your desktop's own "close window", which closes Tin Pan, as it should.
- F11 is "full screen" in some desktops' window managers.
- Ctrl+Alt with arrow keys, or with function keys, switch workspaces or consoles. Tin Pan doesn't use them.

## Speech

Tin Pan is written to speak through Orca or through Linda (NVDA for Linux). This section says how that is
meant to work; none of it has been tried on a real desktop yet. While Tin Pan is the active window, its
messages are announcements your screen reader reads in its own voice. When you switch away, it still speaks:
- with a recent Orca, or with Linda, through the screen reader itself (Linda answers Orca's way of being
  spoken to);
- with an older Orca, or with Linda's speak service turned off (LINDA_SPEAK_SERVICE=off), straight through
  speech-dispatcher, which may use a different voice from your screen reader's.

Without Orca or Linda running, Tin Pan doesn't speak at all; its messages are still in Help, Message history.

"Tin Pan speaks", in Settings under Speech, decides how much.

## Signing in

Settings, Suno account, Sign in, opens Suno's sign-in page in a Tin Pan window, which closes by itself once you're in. The
sign-in is saved in your keyring, and so is your AnyAudio API key if you set one.

Signing in with Google may be refused ("this browser or app may not be secure"). If it is, please report it.
Signing in with an email code, or another account type, should work.

## Not finished or not tested on Linux

- Tin Pan updates itself when it runs as an AppImage, from the AppImage and its signature on the Releases
  page. Nobody has seen that work on a real Linux desktop yet; if it fails, download the new AppImage by
  hand.
- WMA files can't be uploaded on Linux. MP3, M4A, WAV, FLAC, OGG and AAC can.
- There is no build for ARM computers (a Raspberry Pi, say) yet.

Clean-up (Settings, Clean-up) is included in the AppImage and works as on Windows.

## Building it yourself

On Ubuntu 24.04:

```sh
sudo apt install build-essential cmake ninja-build pkg-config clang libclang-dev libgtk-3-dev \
  libwebkit2gtk-4.1-dev libasound2-dev libsecret-1-dev libdbus-1-dev libglibmm-2.68-dev
cd v2
cargo build --release -p tinpan
```

Install Rust from rustup.rs first. The first build compiles the window toolkit and takes a while. The program is
`target/release/tinpan`. For an AppImage, see `packaging/linux/make-appimage.sh`, which
`.github/workflows/build-linux.yml` runs.
