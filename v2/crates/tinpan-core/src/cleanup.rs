//! Clean-up with sunscreen (built in and pinned to one version, as in Tin Pan 1): it removes the haze and
//! buzz in Suno songs and saves "<name> (clean).wav" next to the download. MP3 and WAV go in as they are;
//! other files (Suno's free M4A) are decoded to a WAV first, by the caller, which has the decoder.

use std::path::{Path, PathBuf};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::config::CleanupConfig;
use crate::error::{Error, Result};
use crate::i18n::{t, tf};

pub const VERSION: &str = "0.8.0";

/// SHA-256 of sunscreen-v0.8.0-x86_64-pc-windows-msvc.zip's sunscreen.exe, from its GitHub release.
pub const PINNED_SHA256: &str = "8AF737D15E03503BE57AE8798CA7ACF71C934D72BC795700DF85503C73D1878E";

/// SHA-256 of the sunscreen that comes next to Tin Pan elsewhere: in Tin Pan.app on macOS (from
/// sunscreen-v0.8.0-aarch64-apple-darwin.tar.gz, and for Intel Macs, as sunscreen-x86_64, from the
/// x86_64-apple-darwin one), in the AppImage on Linux (from the x86_64-unknown-linux-gnu one).
#[cfg(not(any(windows, target_os = "android", target_os = "ios")))]
const PINNED_SHA256_BESIDE: &str = if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
    "DD729F4FFEF9568E99CB2C87202719C2D43FF3F1A1814FE7688C9F2B8C23AFA3"
} else if cfg!(target_os = "macos") {
    "CC5ADF426165A2896F0A147BBFD2828E8788581E60505EB3960EDAD9C49EB277"
} else {
    "0323F13D82DD0677272A538A680BB6C69C75DFDBCB744E4460DB845E9D1358D3"
};

/// Its file name there. Tin Pan.app runs on Intel and Apple silicon Macs, so it carries one of each.
#[cfg(not(any(windows, target_os = "android", target_os = "ios")))]
const SUNSCREEN_BESIDE: &str = if cfg!(all(target_os = "macos", target_arch = "x86_64")) { "sunscreen-x86_64" } else { "sunscreen" };

const TITLE: &str = "song";
const LIMIT: Duration = Duration::from_secs(15 * 60);

#[cfg(windows)]
const SUNSCREEN: &[u8] = include_bytes!("../../../../deps/sunscreen/sunscreen.exe");

/// "<name> (clean).wav" next to the download.
pub fn cleaned_path(audio: &Path) -> PathBuf {
    let stem = audio.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    audio.with_file_name(format!("{stem} (clean).wav"))
}

/// sunscreen's command line for these options. Numbers always use a dot.
pub fn arguments(input: &Path, out_dir: &Path, o: &CleanupConfig) -> Vec<String> {
    let n = |v: f64| {
        let text = format!("{v:.3}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    let mut args = vec![input.display().to_string(), out_dir.display().to_string(), TITLE.to_string()];
    if !o.debuzz {
        args.push("--no-debuzz".into());
    }
    if !o.gate {
        args.push("--no-gate".into());
    }
    if o.smooth {
        args.push(format!("--smooth={}", n(o.smooth_ms)));
    }
    if o.widen {
        args.push(format!("--widen={}", n(o.widen_amount)));
    }
    if o.excite {
        args.push(format!("--excite={}", n(o.excite_db)));
    }
    if o.matching {
        args.push(if o.match_reference.trim().is_empty() { "--match".into() } else { format!("--match={}", o.match_reference) });
    }
    if o.master {
        args.push(format!("--master={}", n(o.master_lufs)));
    }
    args
}

/// The built-in sunscreen, unpacked where Tin Pan 1 unpacks it (so both share one copy) and checked
/// against the pinned hash.
pub fn unpack(native_dir: &Path) -> Result<PathBuf> {
    #[cfg(windows)]
    {
        use sha2::{Digest, Sha256};
        let hash = hex::encode_upper(Sha256::digest(SUNSCREEN));
        if hash != PINNED_SHA256 {
            return Err(Error::api(t("This copy of Tin Pan has no clean-up tool built in.")));
        }
        let path = native_dir.join(&hash[..16]).join("sunscreen.exe");
        let current = std::fs::read(&path).ok().is_some_and(|bytes| hex::encode_upper(Sha256::digest(&bytes)) == hash);
        if !current {
            let written = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, SUNSCREEN));
            if let Err(e) = written {
                log::warn!("Couldn't unpack sunscreen: {e}");
                return Err(Error::api(t("Couldn't unpack the clean-up tool.")));
            }
        }
        Ok(path)
    }
    // On Android and iOS it's built in as a library, from the same version's source: there's no program to find.
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = native_dir;
        Ok(PathBuf::from("sunscreen"))
    }
    // Elsewhere it comes next to Tin Pan (inside Tin Pan.app, or the AppImage), checked against its pinned hash too.
    #[cfg(not(any(windows, target_os = "android", target_os = "ios")))]
    {
        use sha2::{Digest, Sha256};
        let _ = native_dir;
        let path = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join(SUNSCREEN_BESIDE)));
        match path {
            Some(path) if std::fs::read(&path).is_ok_and(|bytes| hex::encode_upper(Sha256::digest(&bytes)) == PINNED_SHA256_BESIDE) => Ok(path),
            _ => Err(Error::api(t("This copy of Tin Pan has no clean-up tool built in."))),
        }
    }
}

/// Cleans up a download. `decode` turns a file sunscreen can't read (M4A) into a WAV at the path it's given.
/// Removes the download afterwards unless the options keep it. Returns the cleaned file's path.
pub fn clean(audio: &Path, options: &CleanupConfig, native_dir: &Path, decode: impl FnOnce(&Path, &Path) -> std::result::Result<(), String>) -> Result<PathBuf> {
    let name = audio.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    if !audio.exists() {
        return Err(Error::api(tf("Couldn't find the downloaded file for {0}.", &[&name])));
    }
    if options.matching && !options.match_reference.trim().is_empty() && !Path::new(options.match_reference.trim()).exists() {
        return Err(Error::api(t("The reference song for tone matching isn't there any more. Choose another in Settings, or clear it.")));
    }
    let exe = unpack(native_dir)?;
    let work = std::env::temp_dir().join("TinPanCleanup").join(uuid::Uuid::new_v4().simple().to_string());
    let result = (|| {
        std::fs::create_dir_all(&work).map_err(|_| Error::Io(t("Couldn't save the cleaned-up file. Check the download folder in Settings.")))?;
        let extension = audio.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let input = if extension == "mp3" || extension == "wav" {
            audio.to_path_buf()
        } else {
            let wav = work.join("input.wav");
            decode(audio, &wav).map_err(|e| {
                log::warn!("Couldn't decode .{extension} for clean-up: {e}");
                let kind = extension.to_uppercase();
                Error::api(if cfg!(windows) { tf("Windows couldn't read this {0} file to clean it up.", &[&kind]) } else { tf("Tin Pan couldn't read this {0} file to clean it up.", &[&kind]) })
            })?;
            wav
        };
        let out_dir = work.join("out");
        run(&exe, &arguments(&input, &out_dir, options), &name)?;
        // The last stage's file is the one with the most "+" in its name.
        let finished = std::fs::read_dir(&out_dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&format!("{TITLE} - Clean")) && n.to_string_lossy().ends_with(".wav")))
            .max_by_key(|p| p.file_name().map_or(0, |n| n.to_string_lossy().matches('+').count()))
            .ok_or_else(|| Error::api(tf("sunscreen didn't write a cleaned-up file for {0}.", &[&name])))?;
        let target = cleaned_path(audio);
        move_file(&finished, &target).map_err(|_| Error::Io(t("Couldn't save the cleaned-up file. Check the download folder in Settings.")))?;
        if !options.keep_original && target != audio {
            let _ = std::fs::remove_file(audio);
        }
        log::info!("Cleaned up with sunscreen {VERSION}");
        Ok(target)
    })();
    if let Err(e) = std::fs::remove_dir_all(&work) {
        log::warn!("Couldn't remove a clean-up work folder: {e}");
    }
    result
}

/// A rename, or a copy when the work folder and the download folder are on different drives.
pub fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    let staged = to.with_file_name(format!(".{}.part", uuid::Uuid::new_v4()));
    let result = std::fs::copy(from, &staged).and_then(|_| std::fs::rename(&staged, to));
    if result.is_err() {
        let _ = std::fs::remove_file(staged);
    }
    result
}

/// On Android and iOS: sunscreen's own library, in this thread, given the arguments its program gets; stopped after
/// the same 15 minutes. Its progress lines go to the log.
#[cfg(any(target_os = "android", target_os = "ios"))]
fn run(_exe: &Path, args: &[String], name: &str) -> Result<()> {
    run_in_process(args, name)
}

#[cfg(any(target_os = "android", target_os = "ios", test))]
fn run_in_process(args: &[String], name: &str) -> Result<()> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let cancel = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    {
        let (cancel, done) = (cancel.clone(), done.clone());
        std::thread::spawn(move || {
            let started = Instant::now();
            while !done.load(Ordering::Relaxed) {
                if started.elapsed() > LIMIT {
                    cancel.store(true, Ordering::Relaxed);
                    return;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
    }
    // Its program is given its own name first, as every program is.
    let argv: Vec<String> = std::iter::once("sunscreen".to_string()).chain(args.iter().cloned()).collect();
    let result = sunscreen::run_with(argv, |line| log::debug!("sunscreen: {line}"), cancel.clone());
    done.store(true, Ordering::Relaxed);
    match result {
        Ok(()) => Ok(()),
        Err(_) if cancel.load(Ordering::Relaxed) => Err(Error::api(tf("Cleaning up {0} took too long, so it was stopped.", &[&name]))),
        Err(e) => {
            log::warn!("sunscreen stopped: {e}");
            Err(Error::api(tf("sunscreen couldn't clean up {0}. Details are in the log.", &[&name])))
        }
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn run(exe: &Path, args: &[String], name: &str) -> Result<()> {
    let mut command = Command::new(exe);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window flashing up.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|e| {
        log::warn!("Couldn't start sunscreen: {e}");
        Error::api(t("Couldn't start the clean-up tool. Your antivirus may have blocked it."))
    })?;
    let couldnt = || Error::api(tf("sunscreen couldn't clean up {0}. Details are in the log.", &[&name]));
    // Read while it runs: a program that writes more than a pipe holds waits until someone reads it.
    let written = [child.stdout.take().map(read_apart), child.stderr.take().map(read_apart)];
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() > LIMIT => {
                let _ = child.kill();
                return Err(Error::api(tf("Cleaning up {0} took too long, so it was stopped.", &[&name])));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(200)),
            Err(e) => {
                log::warn!("Waiting for sunscreen: {e}");
                let _ = child.kill();
                return Err(couldnt());
            }
        }
    };
    if !status.success() {
        let text: Vec<String> = written.into_iter().flatten().filter_map(|reading| reading.join().ok()).collect();
        let lines: Vec<&str> = text.iter().flat_map(|t| t.lines()).map(str::trim).filter(|l| !l.is_empty()).collect();
        log::warn!("sunscreen exited with {status}: {}", lines[lines.len().saturating_sub(3)..].join(" | "));
        return Err(couldnt());
    }
    Ok(())
}

/// Reads all of what a program writes, on a thread of its own.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn read_apart(mut pipe: impl std::io::Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = pipe.read_to_end(&mut out);
        String::from_utf8_lossy(&out).into_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line_is_sunscreens_own() {
        let mut o = CleanupConfig::default();
        let args = arguments(Path::new("in.wav"), Path::new("out"), &o);
        assert_eq!(args, ["in.wav", "out", "song", "--smooth=85", "--widen=1", "--excite=-3", "--match", "--master=-14"]);
        o.debuzz = false;
        o.gate = false;
        o.smooth = false;
        o.widen_amount = 0.5;
        o.match_reference = "ref.mp3".into();
        let args = arguments(Path::new("in.wav"), Path::new("out"), &o);
        assert_eq!(&args[3..], ["--no-debuzz", "--no-gate", "--widen=0.5", "--excite=-3", "--match=ref.mp3", "--master=-14"]);
    }

    #[test]
    fn a_failed_replacement_keeps_the_existing_clean_file() {
        let folder = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&folder).unwrap();
        let target = folder.join("clean.wav");
        std::fs::write(&target, b"prior result").unwrap();
        assert!(move_file(&folder.join("missing.wav"), &target).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"prior result");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_program_that_writes_a_lot_still_finishes() {
        // Over 100 KB, more than a pipe holds.
        let args = ["/C", "for /L %i in (1,1,3000) do @echo 0123456789012345678901234567890123456789"].map(String::from);
        run(Path::new("cmd"), &args, "x").unwrap();
        let failing = ["/C", "echo no & exit 3"].map(String::from);
        assert_eq!(run(Path::new("cmd"), &failing, "Song").unwrap_err().to_string(), "sunscreen couldn't clean up Song. Details are in the log.");
    }

    #[test]
    fn the_cleaned_file_sits_next_to_the_download() {
        assert_eq!(cleaned_path(Path::new("dir/Song (1a2b).m4a")), Path::new("dir/Song (1a2b) (clean).wav"));
    }

    #[cfg(windows)]
    #[test]
    fn the_built_in_sunscreen_is_the_pinned_one() {
        use sha2::{Digest, Sha256};
        assert_eq!(hex::encode_upper(Sha256::digest(SUNSCREEN)), PINNED_SHA256);
    }

    /// What Android does: sunscreen's library, given the desktop's own arguments, writes the cleaned file
    /// clean() looks for.
    #[test]
    fn the_library_cleans_up_with_the_programs_arguments() {
        let work = std::env::temp_dir().join(format!("tinpan-sunscreen-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&work).unwrap();
        let input = work.join("in.wav");
        let spec = hound::WavSpec { channels: 2, sample_rate: 48_000, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut writer = hound::WavWriter::create(&input, spec).unwrap();
        let mut seed = 7u32;
        for i in 0..48_000 * 6 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let tone = (2.0 * std::f64::consts::PI * 440.0 * f64::from(i) / 48_000.0).sin() * 8000.0;
            let hiss = f64::from((seed >> 16) % 600) - 300.0;
            for _ in 0..2 {
                writer.write_sample((tone + hiss) as i16).unwrap();
            }
        }
        writer.finalize().unwrap();
        let out = work.join("out");
        let mut options = CleanupConfig::default();
        // The quickest steps: the result's name is what's checked.
        (options.matching, options.master, options.excite, options.widen, options.smooth) = (false, false, false, false, false);
        run_in_process(&arguments(&input, &out, &options), "in").unwrap();
        let written: Vec<String> = std::fs::read_dir(&out).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        assert!(written.iter().any(|n| n.starts_with(&format!("{TITLE} - Clean")) && n.ends_with(".wav")), "{written:?}");
        let _ = std::fs::remove_dir_all(work);
    }
}
