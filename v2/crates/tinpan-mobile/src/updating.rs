//! Updates and the message about Tin Pan, as the desktop has them where it can't install an update itself: a
//! quiet check at start (when Settings allows it) that speaks only of a version you haven't declined, Check for
//! updates, which always answers, and the release page opened for the new version. A release counts for the
//! phone only when it has a TinPan.apk, or a TinPan.ipa on an iPhone (tinpan-core's update.rs). The message is shown once, when its number is
//! higher than the last one shown.

use serde_json::{Value, json};
use tinpan_core::i18n::{t, tf};
use tinpan_core::update::{self, UpdateInfo, Version};
use tinpan_net::Command;

use crate::{State, failure, say};

/// Settings' key for the check at start, on as on the desktop.
pub const AT_START: &str = "check_updates";

fn current() -> Version {
    Version::parse(tinpan_core::version()).expect("the crate version parses")
}

/// What was kept: the version declined, and the last message shown.
pub fn kept(request: &Value, state: &mut State) {
    state.skipped_version = request["skipped_version"].as_str().unwrap_or("").to_string();
    state.seen_message = request["seen_message"].as_i64().or_else(|| request["seen_message"].as_str().and_then(|n| n.parse().ok())).unwrap_or(0);
}

/// At start: the message, and the quiet check when Settings allows it.
pub fn at_start(request: &Value) -> Vec<Command> {
    let mut asked = vec![Command::CheckMessage];
    if request[AT_START].as_bool().unwrap_or(true) {
        asked.push(Command::CheckForUpdates { manual: false });
    }
    asked
}

/// More options, Check for updates.
pub fn check(state: &mut State) -> Result<Option<Command>, String> {
    if state.update_checking {
        return Err(t("Already checking for updates."));
    }
    state.update_checking = true;
    Ok(Some(Command::CheckForUpdates { manual: true }))
}

/// The answer: up to date, a failure (said only when asked for), or the new version offered with what's new.
pub fn checked(result: Result<Option<UpdateInfo>, String>, manual: bool, state: &mut State) -> Option<Value> {
    if manual {
        state.update_checking = false;
    }
    let update = match result {
        Ok(Some(update)) => update,
        Ok(None) => return manual.then(|| say(tf("Tin Pan is up to date, version {0}.", &[&current().short()]))),
        Err(why) => {
            log::warn!("Update: {why}");
            return manual.then(|| failure("failed", &tinpan_core::Error::api(why), json!({})));
        }
    };
    let version = update.version.short();
    if !manual && state.skipped_version == version {
        return None;
    }
    let notes = update::plain_text(&update::changes_only(&update.notes));
    let whats_new = if notes.is_empty() { String::new() } else { format!("{}\n{notes}\n\n", t("What's new:")) };
    let reminder = if manual { String::new() } else { format!("\n\n{}", t("If you choose No, Tin Pan won't remind you about this version. Help, Check for updates still finds it.")) };
    let intro = format!("{}\n\n{whats_new}", tf("Tin Pan {0} is available. You have {1}.", &[&version, &current().short()]));
    // The phone installs it from the release page, as the desktop does where it can't update itself.
    let text = format!("{intro}{}{reminder}", t("This copy of Tin Pan can't update itself. Open the release page?"));
    let mut offer = json!({ "event": "confirm", "title": t("Tin Pan update"), "text": text, "ok": t("Open"), "request": { "op": "open_url", "url": update.page_url } });
    if !manual {
        // The text says what No does, so that's the button's name.
        offer["no"] = json!(t("No"));
        offer["no_request"] = json!({ "op": "skip_update", "version": version });
    }
    Some(offer)
}

/// The version offered at start was declined: it isn't offered at start again.
pub fn skip(version: &str, state: &mut State) -> Value {
    state.skipped_version = version.to_string();
    json!({ "event": "say", "said": "", "settings": { "skipped_version": version } })
}

/// The message about Tin Pan: shown once, when its number is higher than the last one shown.
pub fn message(result: Result<Option<(i64, String)>, String>, state: &mut State) -> Option<Value> {
    match result {
        Ok(Some((number, text))) if number > state.seen_message => {
            state.seen_message = number;
            let mut page = crate::page(t("Message about Tin Pan"), text);
            // Kept once it's shown, so it isn't shown again; a message the app couldn't show yet isn't lost.
            page["keep_when_shown"] = json!({ "seen_message": number.to_string() });
            Some(page)
        }
        Ok(_) => None,
        Err(why) => {
            log::warn!("Message check: {why}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn newer() -> UpdateInfo {
        UpdateInfo {
            version: Version::parse("99.0.0").unwrap(),
            notes: "### Added\n* Tabs".into(),
            download_url: "https://x/TinPan.apk".into(),
            signature_url: "https://x/TinPan.apk.sig".into(),
            page_url: "https://github.com/ernie96/tin-pan/releases/tag/v99.0.0".into(),
        }
    }

    #[test]
    fn a_new_version_is_offered_and_one_declined_isnt_offered_at_start_again() {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        let offer = checked(Ok(Some(newer())), false, &mut state).unwrap();
        assert_eq!((&offer["event"], &offer["request"]["op"]), (&json!("confirm"), &json!("open_url")));
        assert!(offer["text"].as_str().unwrap().contains("99.0.0") && offer["text"].as_str().unwrap().contains("Tabs"));
        assert_eq!(offer["no_request"]["version"], "99.0.0");
        skip("99.0.0", &mut state);
        assert!(checked(Ok(Some(newer())), false, &mut state).is_none(), "declined");
        assert!(checked(Ok(Some(newer())), true, &mut state).unwrap()["no_request"].is_null(), "asked for: always offered, nothing skipped");
        assert!(checked(Ok(None), false, &mut state).is_none(), "the quiet check says nothing");
        assert_eq!(checked(Ok(None), true, &mut state).unwrap()["event"], "say");
    }

    #[test]
    fn the_message_is_shown_once() {
        let mut state = State::new(PathBuf::new(), PathBuf::new());
        kept(&json!({ "seen_message": "3" }), &mut state);
        assert!(message(Ok(Some((3, "Old".into()))), &mut state).is_none());
        let shown = message(Ok(Some((4, "New".into()))), &mut state).unwrap();
        assert_eq!((&shown["event"], &shown["keep_when_shown"]["seen_message"]), (&json!("page"), &json!("4")));
        assert!(message(Ok(Some((4, "New".into()))), &mut state).is_none());
        assert!(at_start(&json!({ "check_updates": false })).len() == 1, "the message only");
    }
}
