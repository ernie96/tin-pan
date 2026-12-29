# Tin Pan

An unofficial client for [Suno](https://suno.com). Browse and play your library and playlists, make songs, extend, cover and remaster them, and download them. Not affiliated with Suno.

Tin Pan, like all my apps, is dedicated to Jenni and Diana.

The current app is in the `v2` folder. It runs on Windows, and there are early test builds for macOS, Linux and Android, and a work-in-progress iPhone app.

## Get it

All five downloads are on the [latest release](https://github.com/ernie96/tin-pan/releases/latest).

- Windows: download `TinPan.exe` and run it. It is one file and needs nothing installed (it uses the WebView2 that comes with Windows 10 and 11).
- macOS: `TinPan.dmg`, one app for Intel Macs and Macs with Apple silicon, on macOS 13 or later. It is an early test build: it isn't signed with an Apple developer certificate, updating itself (new in 3.0) hasn't been tried on a real Mac, nobody has tried it with VoiceOver, and the Intel side hasn't been run on an Intel Mac. [v2/README-macOS.md](v2/README-macOS.md) covers installing it and how the keys differ on a Mac.
- Linux: `TinPan.AppImage` for 64-bit PCs (x86_64). It is an early test build that nobody has run with Orca or Linda on a real desktop yet. [v2/README-Linux.md](v2/README-Linux.md) covers what your system needs and how to run it.
- Android: `TinPan.apk` for 64-bit phones on Android 8.0 or later. It is an early test build, tried on one phone and the emulator so far. [v2/README-Android.md](v2/README-Android.md) covers installing it and how it differs from the desktop.
- iPhone: `TinPan.ipa` for iOS 15 or later. It is a work in progress: parts of it don't work yet, and it has been tried on one iPhone. It isn't signed, so you sign and install it yourself with Sideloadly or AltStore. [v2/README-iOS.md](v2/README-iOS.md) covers installing it and what doesn't work yet.

Press F1 anywhere for help where you are, and Ctrl+F1 (Cmd+F1 on a Mac) for every command; the first item in that list is the full key guide. On Windows, Alt or F10 opens the menu bar.

[v2/README.md](v2/README.md) says more about it, and [v2/CHANGELOG.md](v2/CHANGELOG.md) says what changed in each version.

## Build

Tin Pan is written in Rust. Building on Windows is in [v2/README.md](v2/README.md); building on macOS and Linux, and building the Android and iPhone apps, is in [v2/README-macOS.md](v2/README-macOS.md), [v2/README-Linux.md](v2/README-Linux.md), [v2/README-Android.md](v2/README-Android.md) and [v2/README-iOS.md](v2/README-iOS.md).

## Tin Pan 1

Tin Pan 1, in the `TinPan` folder, is the older Windows-only version (C#, .NET 10). Tin Pan 1.2.0 or later offers the update to the current app by itself, and that uses its settings and saved sign-in. Its guide, with how to build it, is [TinPan/README.md](TinPan/README.md), and its history is [TinPan/CHANGELOG.md](TinPan/CHANGELOG.md).

## License

Copyright (C) 2026 Ernesto Melendez. Tin Pan is free software under the [GNU General Public License, version 3 or later](LICENSE), with additional terms under section 7 in [NOTICE.md](NOTICE.md): copies and changed versions must keep the author's credit and the dedication visible in their About or credits screen, and changed versions must be marked as changed. Those terms don't limit anything else the GPL lets you do.

See [v2/THIRD_PARTY_NOTICES.md](v2/THIRD_PARTY_NOTICES.md) for the dedication and the components Tin Pan ships with, and [TinPan/THIRD_PARTY_NOTICES.md](TinPan/THIRD_PARTY_NOTICES.md) for Tin Pan 1's. The `deps` folder holds the components Tin Pan carries as files, each with its license.
