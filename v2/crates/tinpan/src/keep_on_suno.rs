//! For the hidden player and the captcha page, as in Tin Pan 1: the page may not open pop-up windows or take the
//! signed-in browser away from Suno. Frames inside the page (the captcha's) are not affected. The sign-in page
//! isn't guarded, as in Tin Pan 1: signing in goes through Google and other sites.

use wxdragon::event::WebViewEvents;
use wxdragon::widgets::WebView;

/// https on suno.com or one of its subdomains.
pub fn is_suno(url: &str) -> bool {
    const SCHEME: &str = "https://";
    let Some(start) = url.get(..SCHEME.len()) else { return false };
    if !start.eq_ignore_ascii_case(SCHEME) {
        return false;
    }
    // The host: up to the path, without a name and password before it or a port after it. Browsers read "\" as "/".
    let rest = &url[SCHEME.len()..];
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("");
    let host = host.split(':').next().unwrap_or("").to_ascii_lowercase();
    host == "suno.com" || host.ends_with(".suno.com")
}

/// Whether the page itself (not a frame in it) may go to `url`: a blank page, or Suno.
pub fn may_go_to(url: &str) -> bool {
    url == "about:blank" || is_suno(url)
}

/// Keeps `view` on Suno; `what` names the page in the log ("player", "captcha").
pub fn guard(view: &WebView, what: &'static str) {
    view.on_new_window(move |event| {
        event.event.event.veto();
        log::warn!("The {what} page tried to open a window; blocked");
    });
    // wxWidgets marks the page's own navigations (not its frames') with 1 on Windows and macOS. Its Linux
    // backend doesn't say which is which, and the captcha's frames must load, so there only windows are blocked.
    if cfg!(any(windows, target_os = "macos")) {
        view.on_navigating(move |event| {
            if event.get_int() != Some(1) || event.get_url().is_some_and(|url| may_go_to(&url)) {
                return;
            }
            event.event.event.veto();
            log::warn!("The {what} page tried to leave Suno; blocked");
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_suno_and_its_subdomains_are_suno() {
        for url in ["https://suno.com", "https://suno.com/song/abc#cv=0.80", "HTTPS://Suno.com/create", "https://auth.suno.com/x?y=1", "https://suno.com:443/create", "https://a.b.suno.com"] {
            assert!(is_suno(url), "{url}");
        }
        for url in [
            "http://suno.com/",
            "https://notsuno.com/",
            "https://suno.com.example.org/",
            "https://example.org/suno.com",
            "https://suno.com@example.org/",
            "https://example.org\\@suno.com/",
            "https://example.org#.suno.com",
            "https://example.org?.suno.com",
            "about:blank",
            "data:text/html,suno.com",
            "",
        ] {
            assert!(!is_suno(url), "{url}");
        }
    }

    #[test]
    fn the_page_may_go_to_a_blank_page_or_suno_only() {
        assert!(may_go_to("about:blank"));
        assert!(may_go_to("https://suno.com/create"));
        assert!(!may_go_to("about:srcdoc"));
        assert!(!may_go_to("https://accounts.google.com/"));
    }
}
