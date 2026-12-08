//! Suno's API, as Tin Pan 1's SunoApiService talks to it: the same hosts, headers, retries and replies.
//! Blocking; it runs on Tin Pan's network thread.

use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use reqwest::Method;
use reqwest::blocking::Client;
use serde_json::Value;

use crate::clerk::ClerkSession;
use crate::config::LibraryConfig;
use crate::cookies::SunoCookies;
use crate::error::{Error, Result};
use crate::i18n::{t, tf};
use crate::json as sj;

// The rest of what SunoApi does is in these, and in discover.rs, playlist.rs, personas.rs, upload.rs, voice.rs
// and listen.rs.
mod downloads;
mod making;
mod songs;

pub use songs::{ANY, FEED_FILTERS, HIDE, ONLY};

/// Where the API answers, in order. Suno's site moved to suno.com/a/api on 2026-10-24; the old host is the fallback.
pub(crate) const HOSTS: [&str; 2] = ["https://suno.com/a", "https://studio-api-prod.suno.com"];

/// Suno's website: the Origin every request names, and where links to songs and creators start.
pub(crate) const SITE: &str = "https://suno.com";

/// After the new host fails and the old one answers, the old one goes first for this long.
const PREFER_OLD_FOR: Duration = Duration::from_secs(10 * 60);
const RATE_LIMIT_RETRIES: u32 = 2;

/// The signed-in account, as the API needs it.
struct Account {
    session: ClerkSession,
    device_id: String,
}

impl Account {
    fn new(session: ClerkSession, fallback_device_id: &str) -> Self {
        let device_id = session.cookies.anonymous_id().unwrap_or(fallback_device_id).to_string();
        Self { session, device_id }
    }

    fn cookies(&self) -> &SunoCookies {
        &self.session.cookies
    }

    /// Whether Clerk rotated the cookies since the last call; they should be saved again.
    fn take_cookies_changed(&mut self) -> bool {
        std::mem::take(&mut self.session.cookies_changed)
    }
}

pub struct SunoApi {
    http: Client,
    account: Mutex<Option<Account>>,
    old_first_until: Mutex<Option<Instant>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub songs: Option<i64>,
}

impl std::fmt::Display for Workspace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.songs {
            Some(n) => write!(f, "{}, {}", self.name, crate::i18n::plural(n, "{0} song", "{0} songs")),
            None => write!(f, "{}", self.name),
        }
    }
}

/// What the library asks for: a page after `cursor`, optionally a search, with the chosen filters.
#[derive(Debug, Clone, Default)]
pub struct LibraryQuery {
    pub cursor: Option<String>,
    pub search: Option<String>,
    pub library: LibraryConfig,
}

impl SunoApi {
    pub fn new(http: Client) -> Self {
        Self { http, account: Mutex::new(None), old_first_until: Mutex::new(None) }
    }

    /// Signs in with saved or fresh cookies. SignInRequired when they no longer work.
    pub fn sign_in(&self, cookies: &str, device_id: &str) -> Result<String> {
        let mut session = ClerkSession::new(self.http.clone(), SunoCookies::parse(Some(cookies)));
        session.initialize()?;
        session.token(false)?;
        let name = session.user_name.clone().unwrap_or_default();
        *self.account.lock().unwrap() = Some(Account::new(session, device_id));
        Ok(name)
    }

    pub fn sign_out(&self) {
        *self.account.lock().unwrap() = None;
    }

    /// The cookies to save, when Clerk has rotated them since this was last asked.
    pub fn rotated_cookies(&self) -> Option<String> {
        let mut guard = self.account.lock().unwrap();
        let account = guard.as_mut()?;
        account.take_cookies_changed().then(|| account.cookies().to_header())
    }

    pub(crate) fn token(&self, force_refresh: bool) -> Result<(String, String)> {
        let mut guard = self.account.lock().unwrap();
        let account = guard.as_mut().ok_or_else(|| Error::SignInRequired(t("Not signed in. Sign in from Settings.")))?;
        match account.session.token(force_refresh) {
            Ok(token) => Ok((token, account.device_id.clone())),
            Err(e @ Error::SignInRequired(_)) => {
                *guard = None;
                Err(e)
            }
            Err(e) => Err(e),
        }
    }

    fn host_order(&self) -> [&'static str; 2] {
        match *self.old_first_until.lock().unwrap() {
            Some(until) if Instant::now() < until => [HOSTS[1], HOSTS[0]],
            _ => HOSTS,
        }
    }

    fn request(&self, method: Method, url: &str, token: &str, device_id: &str, site_host: bool) -> reqwest::blocking::RequestBuilder {
        let mut request = self
            .http
            .request(method, url)
            .header("Authorization", format!("Bearer {token}"))
            .header("Device-Id", device_id)
            .header("Browser-Token", browser_token(chrono::Utc::now().timestamp_millis()))
            .header("Origin", SITE)
            .header("Referer", format!("{SITE}/"))
            .header("Accept", "application/json");
        // The site host reads the signed-in session as a browser sends it, a __session cookie.
        if site_host {
            request = request.header("Cookie", format!("__session={token}"));
        }
        request
    }

    /// Sends a request to Suno and returns the reply's text, trying the other host when this one didn't
    /// take it, a fresh token when Suno calls this one stale, and waiting out "too many requests".
    pub fn send(&self, method: Method, path: &str, body: Option<&Value>) -> Result<String> {
        self.send_with(method, path, body, true, 0)
    }

    fn send_with(&self, method: Method, path: &str, body: Option<&Value>, retry_auth: bool, rate_limited: u32) -> Result<String> {
        let (token, device_id) = self.token(!retry_auth)?;
        let hosts = self.host_order();
        for (i, host) in hosts.iter().enumerate() {
            let last = i == hosts.len() - 1;
            let mut request = self.request(method.clone(), &format!("{host}{path}"), &token, &device_id, *host == HOSTS[0]);
            if let Some(body) = body {
                request = request.header("Content-Type", "application/json").body(body.to_string());
            }
            let response = match request.send() {
                Ok(r) => r,
                // No connection to this host. Only reads move on: a POST may already have arrived.
                Err(e) if !last && method == Method::GET && !e.is_timeout() => {
                    log::warn!("{method} {} couldn't reach {host}; trying the other host", queryless(path));
                    continue;
                }
                Err(e) if e.is_timeout() => {
                    return Err(Error::api(if method == Method::GET {
                        t("Suno didn't answer in time. Try again.")
                    } else {
                        t("Suno didn't answer in time. It may still have done it, so refresh to check before trying again.")
                    }));
                }
                Err(e) => {
                    log::error!("{method} {} failed: {e}", queryless(path));
                    return Err(cant_reach_suno());
                }
            };
            let status = response.status().as_u16();
            let retry_after = response.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<u64>().ok());
            let text = response.text().unwrap_or_default();
            if !last && not_taken_here(&method, status, &text, *host == HOSTS[0]) {
                log::warn!("{method} {} on {host} answered {status}; trying the other host", queryless(path));
                continue;
            }
            if i > 0 && *host == HOSTS[1] && (200..300).contains(&status) {
                *self.old_first_until.lock().unwrap() = Some(Instant::now() + PREFER_OLD_FOR);
            }
            if (200..300).contains(&status) {
                return Ok(text);
            }
            let wait_note = retry_after.map(|s| format!(" (retry after {s} s)")).unwrap_or_default();
            log::warn!("{method} {} returned {status}{wait_note}: {}", queryless(path), truncate(&text.replace(['\r', '\n'], " "), 300));
            // Suno rejects tokens it considers stale even before they expire; one fresh token fixes it.
            if retry_auth && (status == 401 || status == 403 || looks_like_stale_token(&text)) {
                return self.send_with(method, path, body, false, rate_limited);
            }
            // A longer wait than 10 seconds isn't waited out here (it would hold up everything else), and asking
            // again before it is over only fails again.
            if status == 429 && rate_limited < RATE_LIMIT_RETRIES && retry_after.is_none_or(|s| s <= 10) && (retryable_rate_limit(&text) || retry_after.is_some()) {
                let wait = retry_after.map_or(Duration::from_secs(if rate_limited == 0 { 2 } else { 5 }), Duration::from_secs);
                thread::sleep(wait);
                return self.send_with(method, path, body, retry_auth, rate_limited + 1);
            }
            return Err(Error::api_status(describe_failure(status, &text), status));
        }
        Err(cant_reach_suno())
    }

    // ── Account ─────────────────────────────────────────────────────────

    pub fn billing_info(&self) -> Result<crate::billing::BillingInfo> {
        let mut info = crate::billing::BillingInfo::read(&self.send(Method::GET, "/api/billing/info/", None)?)?;
        // Models shared with you join the plan's; the plan's models still work without them.
        match self.send(Method::GET, "/api/custom-model/shared", None).and_then(|reply| sj::parse(&reply)) {
            Ok(root) => crate::create::add_shared_models(&mut info.models, crate::create::read_shared_models(&root)),
            Err(e) => log::warn!("Shared models didn't load: {e}"),
        }
        Ok(info)
    }

    /// Whether Suno shapes style ideas and boosts to your taste (GET /api/personalization/settings); None if unknown.
    pub fn style_personalization(&self) -> Result<Option<bool>> {
        let reply = self.send(Method::GET, "/api/personalization/settings", None)?;
        Ok(serde_json::from_str::<Value>(&reply).ok().and_then(|v| v.get("styles_augmentation").and_then(Value::as_bool)))
    }
}

/// What to say when the network, not Suno, is why nothing came back.
pub(crate) fn cant_reach_suno() -> Error {
    Error::api(t("Can't reach Suno. Check your internet connection."))
}

/// {"token":"base64 of {"timestamp":ms}"}, as the Suno web app sends.
fn browser_token(now_ms: i64) -> String {
    let payload = format!(r#"{{"timestamp":{now_ms}}}"#);
    format!(r#"{{"token":"{}"}}"#, base64::engine::general_purpose::STANDARD.encode(payload))
}

/// The host didn't take the request, so the other may: the route isn't there (404, 405: nothing was done),
/// the site host doesn't accept this sign-in (401), or a web page came back instead of JSON (a gateway).
/// Reads also move on from a server error page. Any other JSON answer is Suno's own.
fn not_taken_here(method: &Method, status: u16, body: &str, site_host: bool) -> bool {
    if (200..300).contains(&status) {
        return false;
    }
    if status == 404 || status == 405 || (status == 401 && site_host) {
        return true;
    }
    let trimmed = body.trim_start();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return false;
    }
    matches!(status, 403 | 421 | 502 | 503 | 520..=524) || (*method == Method::GET && status >= 500)
}

fn looks_like_stale_token(body: &str) -> bool {
    let lower = body.to_lowercase();
    ["token validation failed", "jwt expired", "jwt is expired", "invalid jwt", "not authenticated", "unauthenticated"]
        .iter()
        .any(|s| lower.contains(s))
}

/// Suno's 429 body says {"retryable": true} when the request may simply be sent again.
fn retryable_rate_limit(body: &str) -> bool {
    serde_json::from_str::<Value>(body).ok().and_then(|v| v.get("retryable").and_then(Value::as_bool)).unwrap_or(false)
}

fn describe_failure(status: u16, body: &str) -> String {
    let lower = body.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    // A whole word, as Tin Pan 1's \b(pro|premier|plan)\b: "pro" but not "problem".
    let word = |w: &str| lower.split(|c: char| !c.is_alphanumeric()).any(|x| x == w);
    match status {
        401 => t("Suno turned the request down. If it keeps happening, sign in again from Settings."),
        403 if word("pro") || word("premier") || word("plan") || has(&["subscri"]) => t("That needs a Pro or Premier plan."),
        403 => t("Suno says this account can't do that."),
        402 => t("Not enough credits."),
        404 => t("Suno couldn't find that song, or this feature moved."),
        400 | 422 if has(&["credit"]) => t("Not enough credits."),
        400 | 422 if has(&["moderat", "inappropriate", "policy"]) => t("Suno's content rules blocked this. Try different words."),
        400 | 422 if has(&["captcha"]) => t("Suno didn't accept the captcha. Try again."),
        400 | 422 if has(&["length", "too long"]) => t("Something is too long for this model."),
        400 | 422 => t("Suno didn't accept those settings.") + &detail_from(body),
        429 => t("Suno says too many requests. Wait a minute and try again."),
        500.. => tf("Suno had a problem on its side ({0}). Try again later.", &[&status]),
        _ => tf("Suno refused the request ({0}).", &[&status]),
    }
}

/// Suno's own "detail" text, when it's short enough to read out.
fn detail_from(body: &str) -> String {
    match sj::try_read_string(body, "detail").map(|d| d.trim().to_string()).filter(|d| !d.is_empty() && d.chars().count() <= 160) {
        Some(detail) => format!(" {}", tf("Suno says: {0}", &[&detail])),
        None => String::new(),
    }
}

pub(crate) fn escape(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn queryless(path: &str) -> &str {
    path.split('?').next().unwrap_or(path)
}

fn truncate(s: &str, max: usize) -> &str {
    match s.char_indices().nth(max) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_other_host_is_tried_only_when_this_one_did_nothing() {
        assert!(not_taken_here(&Method::POST, 404, "{}", false));
        assert!(not_taken_here(&Method::POST, 401, "{}", true));
        assert!(!not_taken_here(&Method::POST, 401, "{}", false));
        assert!(not_taken_here(&Method::POST, 403, "<html>blocked</html>", false));
        assert!(!not_taken_here(&Method::POST, 403, r#"{"detail":"no"}"#, false));
        assert!(not_taken_here(&Method::GET, 500, "oops", false));
        assert!(!not_taken_here(&Method::POST, 500, "oops", false), "a POST may already have been done");
    }

    #[test]
    fn stale_tokens_and_retryable_rate_limits_are_recognised() {
        assert!(looks_like_stale_token(r#"{"detail":"JWT expired"}"#));
        assert!(!looks_like_stale_token(r#"{"detail":"nope"}"#));
        assert!(retryable_rate_limit(r#"{"retryable":true}"#));
        assert!(!retryable_rate_limit("<html>"));
    }

    #[test]
    fn requests_carry_the_headers_suno_s_site_sends() {
        assert_eq!(HOSTS, ["https://suno.com/a", "https://studio-api-prod.suno.com"]);
        let api = SunoApi::new(crate::clerk::http_client());
        let header = |request: &reqwest::blocking::Request, name: &str| request.headers().get(name).map(|v| v.to_str().unwrap().to_string());
        let site = api.request(Method::GET, "https://suno.com/a/api/x", "tok", "dev", true).build().unwrap();
        assert_eq!(header(&site, "Authorization").as_deref(), Some("Bearer tok"));
        assert_eq!(header(&site, "Device-Id").as_deref(), Some("dev"));
        assert_eq!(header(&site, "Origin").as_deref(), Some("https://suno.com"));
        assert_eq!(header(&site, "Referer").as_deref(), Some("https://suno.com/"));
        assert_eq!(header(&site, "Accept").as_deref(), Some("application/json"));
        assert_eq!(header(&site, "Cookie").as_deref(), Some("__session=tok"));
        assert!(header(&site, "Browser-Token").is_some_and(|b| b.starts_with(r#"{"token":""#)));
        let old = api.request(Method::GET, "https://studio-api-prod.suno.com/api/x", "tok", "dev", false).build().unwrap();
        assert_eq!((header(&old, "Cookie"), header(&old, "Origin").as_deref()), (None, Some("https://suno.com")));
    }

    #[test]
    fn the_browser_token_wraps_the_time() {
        assert_eq!(browser_token(1), r#"{"token":"eyJ0aW1lc3RhbXAiOjF9"}"#);
    }

    #[test]
    fn failures_are_said_plainly() {
        assert_eq!(describe_failure(402, ""), "Not enough credits.");
        assert_eq!(describe_failure(403, "Upgrade to Pro to use this"), "That needs a Pro or Premier plan.");
        assert_eq!(describe_failure(403, "A problem with this account"), "Suno says this account can't do that.");
        assert_eq!(describe_failure(422, r#"{"detail":"Lyrics are too long"}"#), "Something is too long for this model.");
        assert_eq!(describe_failure(422, r#"{"detail":"Bad tag"}"#), "Suno didn't accept those settings. Suno says: Bad tag");
        assert_eq!(describe_failure(403, "Upgrade to a Premier plan"), "That needs a Pro or Premier plan.");
        assert_eq!(describe_failure(503, ""), "Suno had a problem on its side (503). Try again later.");
    }
}
