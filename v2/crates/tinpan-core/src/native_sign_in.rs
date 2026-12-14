//! Signing in with Google through the phone's own sign-in sheet (Safari's, on the iPhone), which Google
//! allows where it turns away a web page inside an app. Clerk, Suno's sign-in service, starts the sign-in the
//! way it does for Suno's own phone app: Google's page opens in the sheet, and when you've chosen your account
//! the sheet comes back to Suno's app address with a one-time code. Tin Pan then finishes the sign-in with
//! Clerk, which gives the same "__client" cookie a browser gets, and signs in with it as usual.
//!
//! Clerk sends the finished sign-in only to addresses Suno has allowed. Tin Pan's own isn't one; Suno's phone
//! app's `suno://callback` is, and the sheet catches it before anything else on the phone sees it.
//! Blocking calls: they run off the app's main thread.

use reqwest::blocking::{Client, Response};
use reqwest::header::{CONTENT_TYPE, COOKIE, SET_COOKIE};
use serde_json::Value;

use crate::clerk::{CLERK_BASES, CLERK_QUERY};
use crate::cookies::SunoCookies;
use crate::error::{Error, Result};
use crate::i18n::t;

/// The scheme the sign-in sheet waits for, and the whole address Clerk sends the sign-in back to.
pub const RETURN_SCHEME: &str = "suno";
pub const RETURN_ADDRESS: &str = "suno://callback";

/// A sign-in that's waiting for Google: the page to open, and what finishing it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Started {
    pub url: String,
    pub sign_in_id: String,
    pub cookies: SunoCookies,
}

/// Starts a sign-in with `strategy` ("oauth_google"). The answer's `url` is Google's page, to open in the sheet.
pub fn start(http: &Client, strategy: &str) -> Result<Started> {
    let url = format!("{}/v1/client/sign_ins?_is_native=1&{CLERK_QUERY}", CLERK_BASES[0]);
    let form = format!("strategy={}&redirect_url={}", form_encode(strategy), form_encode(RETURN_ADDRESS));
    let response = http.post(url).header(CONTENT_TYPE, "application/x-www-form-urlencoded").body(form).send().map_err(not_reached)?;
    let mut cookies = SunoCookies::default();
    let body = read(response, &mut cookies)?;
    started(&body, cookies)
}

/// Finishes the sign-in with the address the sheet came back with. The cookies to sign in with, or why not.
pub fn finish(http: &Client, started: &Started, came_back: &str) -> Result<SunoCookies> {
    let nonce = nonce(came_back).ok_or_else(didnt_finish)?;
    let url = format!(
        "{}/v1/client/sign_ins/{}?rotating_token_nonce={}&_is_native=1&{CLERK_QUERY}",
        CLERK_BASES[0],
        started.sign_in_id,
        form_encode(&nonce)
    );
    let mut cookies = started.cookies.clone();
    let response = http.get(url).header(COOKIE, cookies.to_header()).send().map_err(not_reached)?;
    let body = read(response, &mut cookies)?;
    if finished(&body) && cookies.has_client() { Ok(cookies) } else { Err(didnt_finish()) }
}

/// Clerk's answer, with the cookies it set kept. A refusal becomes an error with Clerk's own words when it has some.
fn read(response: Response, cookies: &mut SunoCookies) -> Result<Value> {
    for set in response.headers().get_all(SET_COOKIE) {
        if let Ok(text) = set.to_str() {
            cookies.merge_set_cookie(text);
        }
    }
    let status = response.status();
    let body: Value = response.json().unwrap_or(Value::Null);
    if status.is_success() {
        return Ok(body);
    }
    log::warn!("Clerk refused the phone sign-in ({status}): {}", error_code(&body).unwrap_or_default());
    Err(Error::api(clerk_message(&body).unwrap_or_else(|| t("Suno's sign-in service didn't accept the sign-in. Try again later."))))
}

fn started(body: &Value, cookies: SunoCookies) -> Result<Started> {
    let sign_in = body.get("response").unwrap_or(&Value::Null);
    let id = sign_in.get("id").and_then(Value::as_str).unwrap_or_default();
    let url = sign_in.pointer("/first_factor_verification/external_verification_redirect_url").and_then(Value::as_str).unwrap_or_default();
    if id.is_empty() || !url.starts_with("https://") || !cookies.has_client() {
        return Err(Error::api(t("Suno's sign-in service sent a reply this app doesn't understand.")));
    }
    Ok(Started { url: url.to_string(), sign_in_id: id.to_string(), cookies })
}

/// Whether Clerk says the sign-in is done: complete, or the client now has a session.
fn finished(body: &Value) -> bool {
    let complete = body.pointer("/response/status").and_then(Value::as_str) == Some("complete");
    let session = body.pointer("/client/last_active_session_id").and_then(Value::as_str).is_some_and(|s| !s.is_empty());
    complete || session
}

/// The one-time code in the address the sheet came back with, if it's one Clerk sent.
fn nonce(came_back: &str) -> Option<String> {
    let url = reqwest::Url::parse(came_back).ok()?;
    if url.scheme() != RETURN_SCHEME {
        return None;
    }
    url.query_pairs().find(|(name, _)| name == "rotating_token_nonce").map(|(_, value)| value.into_owned()).filter(|v| !v.is_empty())
}

fn form_encode(text: &str) -> String {
    reqwest::Url::parse_with_params("https://x/", [("v", text)]).ok().and_then(|u| u.query().map(|q| q[2..].to_string())).unwrap_or_default()
}

fn error_code(body: &Value) -> Option<String> {
    body.pointer("/errors/0/code").and_then(Value::as_str).map(str::to_string)
}

fn clerk_message(body: &Value) -> Option<String> {
    let error = body.pointer("/errors/0")?;
    error.get("long_message").or_else(|| error.get("message")).and_then(Value::as_str).filter(|m| !m.is_empty()).map(str::to_string)
}

fn not_reached(e: reqwest::Error) -> Error {
    log::warn!("The phone sign-in couldn't reach Suno: {e}");
    Error::api(t("Suno sign-in service didn't answer."))
}

fn didnt_finish() -> Error {
    Error::api(t("The Google sign-in didn't finish. Try again, or sign in on Suno's page."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_started_sign_in_has_googles_page_and_the_client() {
        let body = json!({ "response": { "id": "sia_1", "first_factor_verification": { "status": "unverified", "external_verification_redirect_url": "https://accounts.google.com/o/oauth2/auth?x=1" } } });
        let cookies = SunoCookies::parse(Some("__client=abc; __client_uat=1"));
        let started = started(&body, cookies.clone()).unwrap();
        assert_eq!((started.sign_in_id.as_str(), started.url.as_str()), ("sia_1", "https://accounts.google.com/o/oauth2/auth?x=1"));
        assert_eq!(started.cookies, cookies);
        // No client cookie, or no page to open: there's nothing to go on with.
        assert!(super::started(&body, SunoCookies::default()).is_err());
        assert!(super::started(&json!({ "response": { "id": "sia_1" } }), cookies).is_err());
    }

    #[test]
    fn the_code_comes_only_from_the_return_address() {
        assert_eq!(nonce("suno://callback?rotating_token_nonce=n%2B1&x=2").as_deref(), Some("n+1"));
        assert_eq!(nonce("suno://callback?error=access_denied"), None);
        assert_eq!(nonce("https://evil.example/callback?rotating_token_nonce=n"), None);
        assert_eq!(nonce("not a url"), None);
        assert_eq!(form_encode("n+1/="), "n%2B1%2F%3D");
    }

    #[test]
    fn finished_means_complete_or_a_session() {
        assert!(finished(&json!({ "response": { "status": "complete" } })));
        assert!(finished(&json!({ "response": { "status": "needs_second_factor" }, "client": { "last_active_session_id": "sess_1" } })));
        assert!(!finished(&json!({ "response": { "status": "needs_identifier" }, "client": { "last_active_session_id": null } })));
    }

    /// Asks Suno's real sign-in service; run by hand with --ignored. No account is involved.
    #[test]
    #[ignore]
    fn suno_starts_a_google_sign_in_for_the_phone() {
        let started = start(&crate::clerk::http_client(), "oauth_google").expect("Clerk starts it");
        assert!(started.url.starts_with("https://"));
        assert!(started.cookies.has_client());
    }

    #[test]
    fn clerks_own_words_are_kept() {
        let body = json!({ "errors": [{ "code": "redirect_url_not_allowed", "message": "short", "long_message": "The redirect URL isn't allowed." }] });
        assert_eq!(clerk_message(&body).as_deref(), Some("The redirect URL isn't allowed."));
        assert_eq!(error_code(&body).as_deref(), Some("redirect_url_not_allowed"));
    }
}
