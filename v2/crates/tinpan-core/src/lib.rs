//! Everything in Tin Pan that isn't the window: Suno's API and sign-in, song files, settings and
//! translations. No user interface here, so it can be tested on its own and used on any platform.

pub mod anyaudio;
pub mod api;
pub mod billing;
pub mod c2pa;
pub mod captcha_page;
pub mod library_filters;
pub mod logging;
pub mod cleanup;
pub mod clerk;
pub mod clip;
pub mod config;
pub mod cookies;
pub mod create;
pub mod discover;
pub mod downloaded;
pub mod drm;
pub mod error;
pub mod export;
pub mod family;
pub mod fetch;
pub mod files;
pub mod i18n;
pub mod json;
pub mod link;
pub mod listen;
pub mod lyrics;
pub mod native_sign_in;
pub mod obfuscate;
pub mod periodic;
pub mod personas;
pub mod pictures;
pub mod playlist;
pub mod report;
pub mod secrets;
pub mod sleep;
pub mod studio;
pub mod times;
pub mod update;
pub mod upload;
pub mod voice;

pub use error::{Error, Result};

/// Tin Pan's version, as in Cargo.toml.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
