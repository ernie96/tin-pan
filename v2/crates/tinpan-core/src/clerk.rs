//! Suno signs in through Clerk. The browser's "__client" cookie identifies the device; from it Tin Pan
//! reads the active session, then mints short-lived (about 60 second) tokens for Suno's API.
//! Blocking calls: they run on Tin Pan's network thread, never the window's.

use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::blocking::Client;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, COOKIE, SET_COOKIE};
use serde_json::Value;

use crate::cookies::{SunoCookies, jwt_lifetime};
use crate::error::{Error, Result};
use crate::i18n::{t, tf};

/// auth.suno.com is what suno.com uses now; clerk.suno.com is the older name.
pub(crate) const CLERK_BASES: [&str; 2] = ["https://auth.suno.com", "https://clerk.suno.com"];
pub(crate) const CLERK_QUERY: &str = "__clerk_api_version=2025-11-10&_clerk_js_version=5.117.0";
const REFRESH_MARGIN: chrono::TimeDelta = chrono::TimeDelta::seconds(15);
/// How long a token is taken to last when it doesn't say.
const UNREAD_LIFETIME: chrono::TimeDelta = chrono::TimeDelta::seconds(50);

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";

/// What a refusal from Clerk, Suno's sign-in service, means: a wait when it's busy (429 or 430, with
/// Retry-After when it says), a sign-in that has to be done again for the codes that mean so, or `fallback`.
fn refusal(response: reqwest::blocking::Response, fallback: String) -> Error {
    let status = response.status().as_u16();
    let wait = response.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<i64>().ok());
    let body = response.text().unwrap_or_default();
    refusal_of(status, wait, &body, fallback)
}

fn refusal_of(status: u16, wait: Option<i64>, body: &str, fallback: String) -> Error {
    if matches!(status, 429 | 430) {
        let message = match wait.filter(|s| *s > 0) {
            Some(seconds) => crate::i18n::plural(seconds, "Suno's sign-in is busy. Try again in {0} second.", "Suno's sign-in is busy. Try again in {0} seconds."),
            None => t("Suno's sign-in is busy. Try again in a minute."),
        };
        return Error::api_status(message, status);
    }
    let code = serde_json::from_str::<Value>(body).ok().and_then(|v| v.get("errors")?.get(0)?.get("code")?.as_str().map(str::to_string)).unwrap_or_default();
    match code.as_str() {
        "session_not_found" | "client_not_found" | "resource_not_found" | "form_identifier_not_found" | "form_password_incorrect" | "verification_failed" => {
            Error::SignInRequired(t("Suno no longer accepts this sign-in. Sign in again."))
        }
        "requires_captcha" | "captcha_missing_token" => Error::SignInRequired(t("Suno wants you to sign in again in its sign-in window, where it can show its check.")),
        _ => Error::api_status(fallback, status),
    }
}

/// The HTTP client every Suno call shares: one connection pool, a browser's user agent, no cookie jar
/// of its own (Tin Pan sends its cookies itself).
pub fn http_client() -> Client {
    builder().build().expect("the HTTP client builds")
}

/// The same, for asking where a link leads without going there.
pub(crate) fn no_redirects_client() -> Client {
    builder().redirect(reqwest::redirect::Policy::none()).build().expect("the HTTP client builds")
}

fn builder() -> reqwest::blocking::ClientBuilder {
    use_ring();
    Client::builder().user_agent(USER_AGENT).timeout(Duration::from_secs(30))
}

/// ring as rustls' crypto, picked once for the whole process. Every client is built after this.
pub(crate) fn use_ring() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

pub struct ClerkSession {
    http: Client,
    pub cookies: SunoCookies,
    clerk_base: Option<&'static str>,
    session_id: Option<String>,
    /// The last token and when it ends, by this computer's own clock.
    jwt: Option<(String, DateTime<Utc>)>,
    /// The signed-in account's username, or full name.
    pub user_name: Option<String>,
    /// Set when Clerk rotated the cookies, so they can be saved again.
    pub cookies_changed: bool,
}

impl ClerkSession {
    pub fn new(http: Client, cookies: SunoCookies) -> Self {
        Self { http, cookies, clerk_base: None, session_id: None, jwt: None, user_name: None, cookies_changed: false }
    }

    /// Finds the active session. SignInRequired when there's none.
    pub fn initialize(&mut self) -> Result<()> {
        if !self.cookies.has_client() {
            return Err(Error::SignInRequired(t("Not signed in.")));
        }
        let mut last = None;
        for base in CLERK_BASES {
            let response = match self.send(reqwest::Method::GET, &format!("{base}/v1/client?{CLERK_QUERY}"), None) {
                Ok(r) => r,
                Err(e) => {
                    log::error!("Clerk client lookup on {base} failed: {e}");
                    last = Some(e);
                    continue;
                }
            };
            let status = response.status();
            if status.as_u16() == 404 {
                continue;
            }
            if !status.is_success() {
                log::warn!("Clerk client lookup on {base} returned {status}");
                let fallback = tf("Suno sign-in check failed ({0}).", &[&status.as_u16()]);
                match refusal(response, fallback) {
                    e @ Error::SignInRequired(_) => return Err(e),
                    e => last = Some(e),
                }
                continue;
            }
            let Ok(root) = response.json::<Value>() else {
                last = Some(Error::api(t("Suno's sign-in service sent a reply this app doesn't understand.")));
                continue;
            };
            // Clerk answers {"response": null} when this browser has no signed-in client left.
            let client = root.get("response").unwrap_or(&root);
            let Some(sid) = client.get("last_active_session_id").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
                return Err(Error::SignInRequired(t("Not signed in.")));
            };
            self.user_name = user_name(client, sid);
            self.session_id = Some(sid.to_string());
            self.clerk_base = Some(base);
            log::info!("Clerk session found via {base}");
            return Ok(());
        }
        Err(last.unwrap_or_else(|| Error::api(t("Suno sign-in service didn't answer."))))
    }

    /// A token good for at least a few more seconds.
    pub fn token(&mut self, force_refresh: bool) -> Result<String> {
        if !force_refresh
            && let Some((jwt, expires)) = &self.jwt
            && Utc::now() < *expires - REFRESH_MARGIN
        {
            return Ok(jwt.clone());
        }
        if self.session_id.is_none() {
            self.initialize()?;
        }
        let (base, sid) = (self.clerk_base.unwrap_or(CLERK_BASES[0]), self.session_id.clone().unwrap_or_default());
        let url = format!("{base}/v1/client/sessions/{sid}/tokens?{CLERK_QUERY}");
        let asked = Utc::now();
        let response = self.send(reqwest::Method::POST, &url, Some("{}"))?;
        let status = response.status().as_u16();
        if matches!(status, 401 | 403 | 404) {
            self.session_id = None;
            return Err(Error::SignInRequired(t("Not signed in.")));
        }
        if !response.status().is_success() {
            let error = refusal(response, tf("Couldn't refresh the Suno sign-in ({0}).", &[&status]));
            if matches!(error, Error::SignInRequired(_)) {
                self.session_id = None;
            }
            return Err(error);
        }
        let body: Value = response.json().map_err(|_| Error::api(t("Suno's sign-in service sent a reply this app doesn't understand.")))?;
        let jwt = body.get("jwt").and_then(Value::as_str).filter(|j| !j.is_empty()).ok_or_else(|| Error::api(t("Suno sign-in returned no token.")))?;
        self.jwt = Some((jwt.to_string(), asked + jwt_lifetime(jwt).unwrap_or(UNREAD_LIFETIME)));
        Ok(jwt.to_string())
    }

    fn send(&mut self, method: reqwest::Method, url: &str, body: Option<&str>) -> Result<reqwest::blocking::Response> {
        // Clerk's native flow takes the raw __client value, not "Bearer ...". No Origin or Referer:
        // with them Clerk treats this as a browser call, and sign-in stops working.
        let mut request = self
            .http
            .request(method, url)
            .header(AUTHORIZATION, self.cookies.client().unwrap_or_default())
            .header(COOKIE, self.cookies.to_header());
        if let Some(body) = body {
            request = request.header(CONTENT_TYPE, "application/json").body(body.to_string());
        }
        let response = request.send().map_err(|_| crate::api::cant_reach_suno())?;
        let before = self.cookies.client().map(str::to_string);
        for value in response.headers().get_all(SET_COOKIE) {
            if let Ok(text) = value.to_str() {
                self.cookies.merge_set_cookie(text);
            }
        }
        if self.cookies.client().map(str::to_string) != before {
            self.cookies_changed = true;
        }
        Ok(response)
    }
}

fn user_name(client: &Value, sid: &str) -> Option<String> {
    let session = client.get("sessions")?.as_array()?.iter().find(|s| s.get("id").and_then(Value::as_str) == Some(sid))?;
    let user = session.get("user")?;
    let text = |name: &str| user.get(name).and_then(Value::as_str).unwrap_or("").trim().to_string();
    let username = text("username");
    if !username.is_empty() {
        return Some(username);
    }
    let full = format!("{} {}", text("first_name"), text("last_name")).trim().to_string();
    (!full.is_empty()).then_some(full)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals_say_what_to_do() {
        let busy = refusal_of(429, Some(12), "", "x".into());
        assert_eq!((busy.to_string(), busy.status()), ("Suno's sign-in is busy. Try again in 12 seconds.".to_string(), Some(429)));
        assert_eq!(refusal_of(430, None, "", "x".into()).to_string(), "Suno's sign-in is busy. Try again in a minute.");
        assert!(matches!(refusal_of(400, None, r#"{"errors":[{"code":"session_not_found","long_message":"secret"}]}"#, "x".into()), Error::SignInRequired(_)));
        assert!(matches!(refusal_of(422, None, r#"{"errors":[{"code":"requires_captcha"}]}"#, "x".into()), Error::SignInRequired(_)));
        assert_eq!(refusal_of(500, None, "not json", "Fallback".into()).to_string(), "Fallback");
    }

    #[test]
    fn reads_the_username_or_the_full_name() {
        let client = serde_json::json!({"sessions": [{"id": "s1", "user": {"username": null, "first_name": "Ana", "last_name": "Pop"}}]});
        assert_eq!(user_name(&client, "s1").as_deref(), Some("Ana Pop"));
        assert_eq!(user_name(&client, "other"), None);
    }

    #[test]
    fn without_a_client_cookie_it_asks_to_sign_in() {
        let mut session = ClerkSession::new(http_client(), SunoCookies::parse(Some("__session=x")));
        assert!(matches!(session.initialize(), Err(Error::SignInRequired(_))));
    }
}
