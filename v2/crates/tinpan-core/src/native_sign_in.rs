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
use crate::i18n::{t, tf};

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
///
/// Suno's sign-in server does Google's part on its own pages (auth.suno.com/social/...), with the client
/// named in the address, and may come back with no one-time code: the client is then signed in already. So a
/// code is used when there is one, and either way the client is read to see whether it now has a session.
pub fn finish(http: &Client, started: &Started, came_back: &str) -> Result<SunoCookies> {
    let back = reqwest::Url::parse(came_back).ok().filter(|u| u.scheme() == RETURN_SCHEME);
    let Some(back) = back else { return Err(didnt_finish("no return address")) };
    // Some servers put what they send back after "#" rather than "?": both are read.
    let names: Vec<String> = pairs(&back).into_iter().map(|(name, _)| name).collect();
    log::info!("The Google sign-in came back to {}{} with: {}", back.host_str().unwrap_or(""), back.path(), names.join(", "));
    if let Some(refused) = param(&back, "error_description").or_else(|| param(&back, "error")) {
        return Err(didnt_finish(&refused));
    }
    let mut cookies = started.cookies.clone();
    // A new client in the address replaces the one the sign-in started with.
    if let Some(client) = param(&back, "__client") {
        cookies.merge_set_cookie(&format!("__client={client}"));
    }
    let mut status = String::new();
    if let Some(nonce) = param(&back, "rotating_token_nonce") {
        let url = format!(
            "{}/v1/client/sign_ins/{}?rotating_token_nonce={}&_is_native=1&{CLERK_QUERY}",
            CLERK_BASES[0],
            started.sign_in_id,
            form_encode(&nonce)
        );
        let response = http.get(url).header(COOKIE, cookies.to_header()).send().map_err(not_reached)?;
        match read(response, &mut cookies) {
            Ok(body) if finished(&body) && cookies.has_client() => return Ok(cookies),
            Ok(body) => status = body.pointer("/response/status").and_then(Value::as_str).unwrap_or_default().to_string(),
            Err(e) => log::warn!("Clerk didn't take the one-time code: {e}"),
        }
    }
    let url = format!("{}/v1/client?_is_native=1&{CLERK_QUERY}", CLERK_BASES[0]);
    let response = http.get(url).header(COOKIE, cookies.to_header()).send().map_err(not_reached)?;
    let body = read(response, &mut cookies)?;
    if client_signed_in(&body) && cookies.has_client() {
        return Ok(cookies);
    }
    if status.is_empty() {
        status = body.pointer("/response/sign_in/status").and_then(Value::as_str).unwrap_or("none").to_string();
    }
    log_sign_in(http, started, &cookies);
    let shown = if names.is_empty() { "nothing".to_string() } else { names.join(", ") };
    log::warn!("The Google sign-in didn't finish: came back with {shown}; sign-in {status}");
    Err(didnt_finish(&format!("came back with {shown}; sign-in {status}")))
}

/// Whether the client Clerk reads back has a session: the sign-in worked.
fn client_signed_in(body: &Value) -> bool {
    let client = body.get("response").unwrap_or(&Value::Null);
    let active = client.get("last_active_session_id").and_then(Value::as_str).is_some_and(|s| !s.is_empty());
    let sessions = client.get("sessions").and_then(Value::as_array).is_some_and(|s| !s.is_empty());
    let complete = client.pointer("/sign_in/status").and_then(Value::as_str) == Some("complete");
    active || sessions || complete
}

/// For the log when the sign-in didn't finish: what Clerk says of the sign-in itself. No values that sign in.
fn log_sign_in(http: &Client, started: &Started, cookies: &SunoCookies) {
    let url = format!("{}/v1/client/sign_ins/{}?_is_native=1&{CLERK_QUERY}", CLERK_BASES[0], started.sign_in_id);
    let Ok(response) = http.get(url).header(COOKIE, cookies.to_header()).send() else { return };
    let code = response.status();
    let body: Value = response.json().unwrap_or(Value::Null);
    let text = |path: &str| body.pointer(path).and_then(Value::as_str).unwrap_or("-").to_string();
    log::info!(
        "Clerk's sign-in ({code}): status {}, Google step {}, its error {}, session {}, error {}",
        text("/response/status"),
        text("/response/first_factor_verification/status"),
        text("/response/first_factor_verification/error/code"),
        if text("/response/created_session_id") == "-" { "none" } else { "made" },
        error_code(&body).unwrap_or_else(|| "-".into())
    );
}

/// The address's parameters, after "?" and after "#".
fn pairs(url: &reqwest::Url) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = url.query_pairs().map(|(n, v)| (n.into_owned(), v.into_owned())).collect();
    if let Some(fragment) = url.fragment() {
        all.extend(reqwest::Url::parse(&format!("https://x/?{fragment}")).map(|u| u.query_pairs().map(|(n, v)| (n.into_owned(), v.into_owned())).collect::<Vec<_>>()).unwrap_or_default());
    }
    all
}

fn param(url: &reqwest::Url, name: &str) -> Option<String> {
    pairs(url).into_iter().find(|(n, _)| n == name).map(|(_, v)| v).filter(|v| !v.is_empty())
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

/// What happened goes in the words, so a failure that's read out says why.
fn didnt_finish(detail: &str) -> Error {
    Error::api(tf("The Google sign-in didn't finish ({0}). Try again, or sign in on Suno's page.", &[&detail]))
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
    fn parameters_are_read_after_the_hash_too() {
        let url = reqwest::Url::parse("suno://callback?a=1#rotating_token_nonce=abc&b=").unwrap();
        assert_eq!(param(&url, "a").as_deref(), Some("1"));
        assert_eq!(param(&url, "rotating_token_nonce").as_deref(), Some("abc"));
        assert_eq!(param(&url, "b"), None);
        assert_eq!(param(&url, "c"), None);
    }

    #[test]
    fn only_the_return_address_is_taken() {
        let started = Started { url: "https://x".into(), sign_in_id: "sia_1".into(), cookies: SunoCookies::parse(Some("__client=abc")) };
        let http = crate::clerk::http_client();
        for wrong in ["https://evil.example/callback?rotating_token_nonce=n", "not a url"] {
            assert!(finish(&http, &started, wrong).unwrap_err().to_string().contains("no return address"));
        }
        // Google said no: its words are kept, and Suno isn't asked.
        let refused = finish(&http, &started, "suno://callback?error=access_denied").unwrap_err().to_string();
        assert!(refused.contains("access_denied"), "{refused}");
        let url = reqwest::Url::parse("suno://callback?rotating_token_nonce=n%2B1&x=2").unwrap();
        assert_eq!(param(&url, "rotating_token_nonce").as_deref(), Some("n+1"));
        assert_eq!(param(&url, "missing"), None);
        assert_eq!(form_encode("n+1/="), "n%2B1%2F%3D");
    }

    #[test]
    fn a_client_with_a_session_is_signed_in() {
        assert!(client_signed_in(&json!({ "response": { "last_active_session_id": "sess_1" } })));
        assert!(client_signed_in(&json!({ "response": { "sessions": [{ "id": "sess_1" }] } })));
        assert!(client_signed_in(&json!({ "response": { "sign_in": { "status": "complete" } } })));
        assert!(!client_signed_in(&json!({ "response": { "sessions": [], "last_active_session_id": null, "sign_in": { "status": "needs_identifier" } } })));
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
        // Back with no code before Google was done: Suno reads the client, which isn't signed in yet.
        let error = finish(&crate::clerk::http_client(), &started, "suno://callback").unwrap_err().to_string();
        assert!(error.contains("came back with nothing; sign-in"), "{error}");
    }

    #[test]
    fn clerks_own_words_are_kept() {
        let body = json!({ "errors": [{ "code": "redirect_url_not_allowed", "message": "short", "long_message": "The redirect URL isn't allowed." }] });
        assert_eq!(clerk_message(&body).as_deref(), Some("The redirect URL isn't allowed."));
        assert_eq!(error_code(&body).as_deref(), Some("redirect_url_not_allowed"));
    }
}
