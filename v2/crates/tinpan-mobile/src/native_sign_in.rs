//! Google through the phone's own sign-in sheet (tinpan_core::native_sign_in): the start and the finish run
//! off the app's main thread, and come back as events.
//!
//! - `oauth_start {strategy}` → `oauth_open {url, scheme}`: the app opens `url` in its sign-in sheet, which
//!   waits for an address starting with `scheme`.
//! - `oauth_finish {came_back}` (the address the sheet came back with) → `oauth_done {jar}`: the cookies, which
//!   the app sends with `sign_in` as it does with the sign-in page's. Named `jar`, so they're kept only once
//!   the sign-in has worked.
//! - `oauth_cancel`: the sheet was closed; nothing is said.
//!
//! What goes wrong comes as `oauth_failed {error}`, with what to do.

use std::sync::{Mutex, PoisonError};

use serde_json::json;
use tinpan_core::i18n::t;
use tinpan_core::native_sign_in::{self as core, RETURN_SCHEME, Started};

use crate::post;

/// The sign-in waiting for the sheet to come back. One at a time; a new start replaces it.
static WAITING: Mutex<Option<Started>> = Mutex::new(None);

const STRATEGIES: [&str; 1] = ["oauth_google"];

pub(crate) fn start(strategy: &str) {
    let strategy = if STRATEGIES.contains(&strategy) { strategy.to_string() } else { STRATEGIES[0].to_string() };
    std::thread::spawn(move || match core::start(&tinpan_core::clerk::http_client(), &strategy) {
        Ok(started) => {
            let url = started.url.clone();
            *WAITING.lock().unwrap_or_else(PoisonError::into_inner) = Some(started);
            post(json!({ "event": "oauth_open", "url": url, "scheme": RETURN_SCHEME }));
        }
        Err(e) => post(failed(&e.to_string())),
    });
}

pub(crate) fn finish(came_back: &str) {
    let came_back = came_back.to_string();
    let Some(started) = WAITING.lock().unwrap_or_else(PoisonError::into_inner).take() else {
        return post(failed(&t("The Google sign-in didn't finish. Try again, or sign in on Suno's page.")));
    };
    std::thread::spawn(move || match core::finish(&tinpan_core::clerk::http_client(), &started, &came_back) {
        Ok(cookies) => {
            log::info!("The Google sign-in finished with Suno; signing in with its cookies");
            post(json!({ "event": "oauth_done", "jar": cookies.to_header() }))
        }
        Err(e) => post(failed(&e.to_string())),
    });
}

/// `why` is the sheet's own reason it closed, for the log.
pub(crate) fn cancel(why: &str) {
    log::info!("The Google sign-in sheet closed without coming back: {}", if why.is_empty() { "closed" } else { why });
    WAITING.lock().unwrap_or_else(PoisonError::into_inner).take();
}

/// Its own event: the sign-in page in front says it, and the main screen under it doesn't keep it to say again.
fn failed(error: &str) -> serde_json::Value {
    json!({ "event": "oauth_failed", "error": error, "level": "error" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finishing_with_nothing_started_says_so() {
        cancel("");
        finish("suno://callback?rotating_token_nonce=x");
        let events = std::mem::take(&mut *crate::OUTSIDE.lock().unwrap());
        assert!(events.iter().any(|e| e["event"] == "oauth_failed" && !e["error"].as_str().unwrap_or("").is_empty()));
    }
}
