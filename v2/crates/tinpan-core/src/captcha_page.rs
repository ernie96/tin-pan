//! The scripts that pass Suno's captcha on suno.com/create, for whichever web view runs them: the desktop's
//! check window or a phone's. The page is signed in as the user; Suno's own widget is rendered on it and run,
//! and the token it gives is left in `window.__tinpanCaptcha` for the app to read.
//!
//! A provider is 1 (hCaptcha), 2 (Turnstile, for making songs) or 3 (Turnstile, for Listen for Credits).

const HCAPTCHA_SITE_KEY: &str = "d65453de-3f1a-4aac-9366-a0f06e52b2ce";
const TURNSTILE_SITE_KEY: &str = "0x4AAAAAADI7xDNyj-3LcIbi";
/// Listen for Credits' own Turnstile key (provider 3).
const TURNSTILE_EARN_SITE_KEY: &str = "0x4AAAAAAFbwlz819p030ewM";

/// The page the captcha runs on.
pub const URL: &str = "https://suno.com/create";
/// Gives `LOADED_VALUE` once the page itself is fully loaded.
pub const LOADED: &str = "location.hostname + '|' + document.readyState";
pub const LOADED_VALUE: &str = "suno.com|complete";
/// Empties the place the token is left in, before a try.
pub const RESET: &str = "window.__tinpanCaptcha = ''; 'ok'";
/// The token, "ERR:" and why it failed, or nothing yet.
pub const RESULT: &str = "String(window.__tinpanCaptcha || '')";

/// Adds Turnstile's script to the page if it isn't there; hCaptcha comes with Suno's page, so there's none for it.
pub fn load(provider: i32) -> Option<&'static str> {
    (provider != 1).then_some(
        "if (!window.turnstile && !document.querySelector('script[src*=\"challenges.cloudflare.com/turnstile\"]')) { const s = document.createElement('script'); s.src = 'https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit'; document.head.appendChild(s); } 'ok'",
    )
}

/// Gives "true" once the captcha script is on the page and ready to render.
pub fn ready(provider: i32) -> &'static str {
    if provider != 1 { "String(typeof turnstile !== 'undefined' && !!turnstile.render)" } else { "String(typeof hcaptcha !== 'undefined' && !!hcaptcha.render)" }
}

/// Starts the check: unseen first, then (`visible`) with the box to press on the page.
pub fn solve(provider: i32, visible: bool) -> String {
    match provider {
        1 => hcaptcha(visible),
        2 => turnstile(visible, TURNSTILE_SITE_KEY),
        _ => turnstile(visible, TURNSTILE_EARN_SITE_KEY),
    }
}

fn hcaptcha(visible: bool) -> String {
    let (place, size) = if visible { ("position:fixed;top:40px;left:40px;z-index:2147483647;", "normal") } else { ("position:fixed;top:-9999px;left:-9999px;", "invisible") };
    format!(
        "(async () => {{ try {{ const div = document.createElement('div'); div.style.cssText = '{place}'; document.body.appendChild(div);
        const id = hcaptcha.render(div, {{ sitekey: '{HCAPTCHA_SITE_KEY}', size: '{size}', sentry: false,
          endpoint: 'https://hcaptcha-endpoint-prod.suno.com', assethost: 'https://hcaptcha-assets-prod.suno.com',
          imghost: 'https://hcaptcha-imgs-prod.suno.com', reportapi: 'https://hcaptcha-reportapi-prod.suno.com' }});
        const r = await hcaptcha.execute(id, {{ async: true }}); window.__tinpanCaptcha = (r && r.response) ? r.response : 'ERR:no response';
        }} catch (e) {{ window.__tinpanCaptcha = 'ERR:' + String(e); }} }})(); 'started'"
    )
}

fn turnstile(visible: bool, site_key: &str) -> String {
    let (appearance, timeout) = if visible { ("always", 175_000) } else { ("interaction-only", 15_000) };
    format!(
        "(() => {{ const div = document.createElement('div'); div.style.cssText = 'position:fixed;top:40px;left:40px;z-index:2147483647;'; document.body.appendChild(div);
        let settled = false; const finish = v => {{ if (!settled) {{ settled = true; clearTimeout(timer); window.__tinpanCaptcha = v; }} }};
        const timer = setTimeout(() => finish('ERR:Turnstile timed out'), {timeout});
        try {{ const w = turnstile.render(div, {{ sitekey: '{site_key}', execution: 'execute', appearance: '{appearance}',
          callback: t => finish(t), 'error-callback': c => finish('ERR:Turnstile ' + c), 'timeout-callback': () => finish('ERR:Turnstile challenge timed out') }});
          turnstile.execute(w); }} catch (e) {{ finish('ERR:' + String(e)); }} }})(); 'started'"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_provider_gets_its_own_widget_and_key() {
        assert!(solve(1, false).contains(HCAPTCHA_SITE_KEY) && solve(1, false).contains("invisible"));
        assert!(solve(2, true).contains(TURNSTILE_SITE_KEY) && solve(2, true).contains("always"));
        assert!(solve(3, false).contains(TURNSTILE_EARN_SITE_KEY));
        assert!(load(1).is_none() && load(2).is_some());
        assert!(ready(1).contains("hcaptcha") && ready(3).contains("turnstile"));
    }
}
