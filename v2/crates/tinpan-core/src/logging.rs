//! A small append-only log, the same for the desktop and the phone apps; each says where its file is. Over
//! 1 MB at start, it becomes .old. Never log tokens, cookies, or paths with the user name in them.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

use log::{Level, LevelFilter, Log, Metadata, Record};

use crate::report;

const MAX_BYTES: u64 = 1024 * 1024;

struct FileLog(Mutex<Option<File>>);

impl Log for FileLog {
    fn enabled(&self, metadata: &Metadata) -> bool {
        // Only Tin Pan's own lines; libraries' chatter stays out.
        metadata.level() <= Level::Info && metadata.target().starts_with("tinpan")
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        if let Ok(mut file) = self.0.lock()
            && let Some(file) = file.as_mut()
        {
            // One line per entry, so text from Suno can't fake log lines.
            let message = record.args().to_string().replace(['\r', '\n'], " ");
            let _ = writeln!(file, "{} {} {message}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), record.level());
        }
    }

    fn flush(&self) {
        if let Ok(mut file) = self.0.lock()
            && let Some(file) = file.as_mut()
        {
            let _ = file.flush();
        }
    }
}

static LOGGER: FileLog = FileLog(Mutex::new(None));

/// Starts logging to `path`. Logging never stops the app: if the file can't be opened, nothing is written.
pub fn init(path: &Path) {
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = fs::rename(path, path.with_extension("log.old"));
    }
    if let Ok(mut file) = LOGGER.0.lock() {
        *file = OpenOptions::new().create(true).append(true).open(path).ok();
    }
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(LevelFilter::Info);
    }
}

/// The end of the log at `path` (with its .old part before it), for a problem report, with the user name
/// taken out.
pub fn recent(path: &Path, user: Option<&str>) -> String {
    let mut text = String::new();
    for p in [path.with_extension("log.old"), path.to_path_buf()] {
        if let Ok(part) = fs::read_to_string(&p) {
            text.push_str(&part);
        }
    }
    if text.len() > report::MAX_LOG {
        let mut cut = text.len() - report::MAX_LOG;
        while !text.is_char_boundary(cut) {
            cut += 1;
        }
        text = text[cut..].to_string();
    }
    report::anonymize(&text, user)
}
