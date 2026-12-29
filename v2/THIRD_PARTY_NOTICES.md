# Third-Party Notices and Licenses for Tin Pan

## Dedication

First and foremost, all my apps, vibecoded assisted and otherwise, are dedicated to Jenni and Diana, until my end of life, Someone takes over one of my apps or projects, or either of them are no longer with me or become unfaithful.

---

## Components built into Tin Pan

Tin Pan is by Ernesto Melendez. It is an unofficial client for Suno and is not affiliated with Suno. Tin Pan's own code is licensed under the GNU General Public License, version 3 or later, with the additional terms in NOTICE.md (shown at the top of Help, Licenses and notices).

These components keep their own licenses inside TinPan.exe:

- **wxWidgets**, by Julian Smart, Vadim Zeitlin and the wxWidgets team. wxWindows Library Licence 3.1, which allows it to be built into Tin Pan.
- **wxDragon**, Rust bindings for wxWidgets, by the wxDragon contributors and trypsynth. MIT or Apache License 2.0.
- **quiet-list**, **live-region** and **prismer**, by trypsynth. MIT License. The list Tin Pan's songs are shown in, the hidden text that carries Tin Pan's messages to the screen reader, and speech through the screen reader when Tin Pan is in the background.
- **rodio** and **cpal**, by the RustAudio contributors. MIT or Apache License 2.0, and Apache License 2.0. Playing songs and choosing the audio output.
- **Symphonia**, by Philip Deljanov and contributors. Mozilla Public License 2.0; its source is at github.com/pdeljanov/Symphonia. Reading Suno's M4A, AAC and MP3 files.
- **libopus**, by Xiph.Org and contributors, through symphonia-adapter-libopus and opusic-sys. BSD 3-Clause License, and MIT or Apache License 2.0. Decoding Opus.
- **hound**, by Ruud van Asseldonk. Apache License 2.0. Writing the WAV a song is decoded to before clean-up, or before it's made into an MP3.
- **LAME** 4.1, by the LAME developers, https://lame.sourceforge.io/, through mp3lame-encoder and mp3lame-sys, by DoumanAsh. GNU Library General Public License 2 or later, and GNU Lesser General Public License 3.0. Making the MP3 that Upload to AnyAudio sends, on macOS, Linux, Android and iPhone; Tin Pan for Windows uses Windows' own encoder and doesn't include LAME. The source of all three is on crates.io, in the versions v2/Cargo.lock names.
- **Stratum DSP**, by HLLMR Ventures, https://github.com/HLLMR-VENTURES/stratum-dsp. MIT or Apache License 2.0. Working out a song's tempo and key.
- **RTen**, by Robert Knight, https://github.com/robertknight/rten. MIT or Apache License 2.0. Running the models that split a song into stems.
- **RustFFT**, by Allen Welkie, Elliott Mahler and contributors. MIT or Apache License 2.0. The frequencies those models work on.
- **reqwest**, **rustls** and **ring**, by their contributors. MIT or Apache License 2.0, and ISC-style licenses. Talking to Suno and GitHub over HTTPS.
- **ed25519-dalek**, by the dalek-cryptography contributors. BSD 3-Clause License. Checking the signature of updates.
- **webview2-com** and **windows**, by Bill Avery and Microsoft. MIT License, and MIT or Apache License 2.0. Suno's sign-in page and its captcha, and Windows' own functions.
- **Microsoft Edge WebView2**, by Microsoft. Its WebView2 SDK license; the WebView2 Runtime itself is part of Windows.
- **sunscreen** 0.8.0 (`sunscreen.exe`, Windows x86_64 build from its GitHub release), by Alan Bradburne. MIT License. Tin Pan carries it unchanged inside TinPan.exe, checks its SHA-256 before running it, and uses it for the optional clean-up of downloads. The Android app builds the same version's library in from its source (the v0.8.0 tag's commit, 8bd6daaa), unchanged, for the same clean-up. Its license text follows these notices in Help, Licenses and notices; source at github.com/abradburne/sunscreen.
- Other Rust crates, among them serde, chrono, sha2, aes and log, under the MIT, Apache 2.0, BSD and similar permissive licenses. v2/Cargo.lock lists every one.

## Models Tin Pan downloads

These aren't part of Tin Pan. When you first make stems on your computer, it downloads the one you chose from the address its publisher gives it, checks its SHA-256 and uses it unchanged:

- **UVR-MDX-NET Inst HQ 5**, for vocals and instrumental, by Ultimate Vocal Remover (UVR) and its developers, Anjok07 and aufr33, https://github.com/Anjok07/ultimatevocalremovergui. UVR asks apps that use its models to honor the MIT License by crediting UVR and its developers. Tin Pan isn't made or endorsed by them.
- **SC-Former** (`scformer_fp16_musdb_moises_sdr_9.3759`), for vocals, bass, drums and other, by Roman Solovyev (ZFTurbo), https://github.com/ZFTurbo/Music-Source-Separation-Training. MIT License. The copy Tin Pan uses was converted to ONNX by FuouM, https://huggingface.co/FuouM/Sabitori_UVR. How Tin Pan prepares sound for it follows that project's code.

## Ideas and API notes

Tin Pan's Suno sign-in, endpoints and request shapes were worked out with the help of these projects. None of their code is included:

- Nsomnia/chadvis-projectm-qt, Nsomnia/suno-power-exporter and Nsomnia/suno-api-local-manager-frontend
- paperfoot/suno-cli
- gcui-art/suno-api

Tin Pan's window and lists follow trypsynth/fedra, and its updates keep a few touches of trypsynth/ship-shape. Its keyboard and speech design borrows from the BrailleNote QT and its KeySoft software, by HumanWare.
