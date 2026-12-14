//! Where the desktop's log lives: tinpan2.log in the "logs" folder of Tin Pan's local data (%LOCALAPPDATA%\Tin
//! Pan on Windows), next to Tin Pan 1's, or TINPAN_LOG when set. The logger itself is the shared one in
//! tinpan_core::logging.

use std::path::PathBuf;

/// Tin Pan's own folder for local data, the same one as Tin Pan 1's.
pub fn local_data_dir() -> PathBuf {
    dirs::data_local_dir().unwrap_or_default().join(if cfg!(any(windows, target_os = "macos")) { "Tin Pan" } else { "tin-pan" })
}

pub fn path() -> PathBuf {
    match std::env::var("TINPAN_LOG") {
        Ok(path) if !path.is_empty() => PathBuf::from(path),
        _ => local_data_dir().join("logs").join("tinpan2.log"),
    }
}

/// Starts logging. Logging never stops the app: if the file can't be opened, nothing is written.
pub fn init() {
    tinpan_core::logging::init(&path());
}
