import AuthenticationServices
import UIKit
import WebKit

/// A web view's name for itself as Safari on the phone: Google turns away sign-ins from pages inside apps.
let safariAgent = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1"

/// Suno's own sign-in page. Once the page holds a signed-in Clerk "__client" cookie, the cookies are tried, and the
/// page closes by itself when they work, as on the desktop.
///
/// Google turns away its sign-in inside the page, so Sign in with Google, above it, uses the iPhone's own sign-in
/// sheet instead ("Tin Pan wants to use suno.com to sign in"). Tin Pan's own code starts and finishes that sign-in with Suno; its cookies are then tried the same way.
final class SignInViewController: UIViewController, ASWebAuthenticationPresentationContextProviding, WKNavigationDelegate, WKUIDelegate {
    private var web: WKWebView!
    private var timer: Timer?
    private var tried = ""
    private var trying = false
    private var listener = 0
    private var sheet: ASWebAuthenticationSession?
    /// The sheet was asked for, and its address is on the way: a second tap doesn't ask again.
    private var starting = false
    /// A sign-in from the sheet is being tried: what goes wrong with it is said here.
    private var viaSheet = false

    override func viewDidLoad() {
        super.viewDidLoad()
        title = Core.text("sign_in_to_suno")
        view.backgroundColor = .systemBackground
        let setup = WKWebViewConfiguration()
        setup.websiteDataStore = .default()
        web = WKWebView(frame: .zero, configuration: setup)
        web.customUserAgent = safariAgent
        web.navigationDelegate = self
        web.uiDelegate = self
        web.allowsBackForwardNavigationGestures = true
        let google = UIButton(type: .system)
        google.setTitle(Core.text("sign_in_google"), for: .normal)
        google.titleLabel?.font = .preferredFont(forTextStyle: .headline)
        google.titleLabel?.adjustsFontForContentSizeCategory = true
        google.addAction(UIAction { [weak self] _ in self?.startSheet() }, for: .touchUpInside)
        let page = UIStackView(arrangedSubviews: [google, web])
        page.axis = .vertical
        page.spacing = 8
        page.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(page)
        NSLayoutConstraint.activate([
            page.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 8),
            page.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            page.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            page.trailingAnchor.constraint(equalTo: view.trailingAnchor),
        ])
        navigationItem.leftBarButtonItem = UIBarButtonItem(title: Core.text("cancel"), style: .plain, target: self, action: #selector(close))
        if let url = URL(string: "https://suno.com/sign-in") { web.load(URLRequest(url: url)) }
        listener = Core.listen { [weak self] event in
            guard let self else { return }
            switch event.str("event") {
            case "signed_in": self.close()
            case "sign_in_failed", "failed":
                self.trying = false
                self.starting = false
                // It wasn't Suno that said no (the network was away): the page's cookies are worth another try.
                if event.str("event") == "sign_in_failed", !event.bool("sign_in_needed") {
                    DispatchQueue.main.asyncAfter(deadline: .now() + 5) { [weak self] in self?.tried = "" }
                }
                if self.viaSheet {
                    self.viaSheet = false
                    self.say(event.str("error"))
                }
            case "oauth_open": self.openSheet(event.str("url"), scheme: event.str("scheme"))
            case "oauth_done":
                // Tried as the page's cookies are, and kept once they work.
                self.viaSheet = true
                self.trying = true
                Core.send(["op": "sign_in", "cookies": event.str("jar"), "device_id": Secrets.deviceId, "fresh": true])
            case "oauth_failed":
                self.starting = false
                self.say(event.str("error"))
            default: break
            }
        }
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        timer = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in self?.tryCookies() }
    }

    override func viewWillDisappear(_ animated: Bool) {
        timer?.invalidate()
        super.viewWillDisappear(animated)
    }

    @objc private func close() {
        Core.unlisten(listener)
        timer?.invalidate()
        sheet?.cancel()
        closePage()
    }

    // ── Sign in with Google, in the iPhone's sign-in sheet ──────────────

    private func startSheet() {
        guard sheet == nil, !starting, !trying else { return }
        starting = true
        Core.send(["op": "oauth_start", "strategy": "oauth_google"])
    }

    private func openSheet(_ address: String, scheme: String) {
        starting = false
        guard sheet == nil, let url = URL(string: address), !scheme.isEmpty else { return }
        let made = ASWebAuthenticationSession(url: url, callbackURLScheme: scheme) { [weak self] cameBack, error in
            DispatchQueue.main.async {
                self?.sheet = nil
                if let cameBack { return Core.send(["op": "oauth_finish", "came_back": cameBack.absoluteString]) }
                let why = (error as NSError?).map { "\($0.domain) \($0.code)" } ?? ""
                Core.send(["op": "oauth_cancel", "why": why])
                // Cancel in the sheet needs nothing said; anything else is a failure.
                if let error = error as? ASWebAuthenticationSessionError, error.code == .canceledLogin { return }
                if error != nil { self?.say(Core.text("went_wrong")) }
            }
        }
        made.presentationContextProvider = self
        // A clean sheet, without Safari's cookies: with them, Tin Pan's sign-in came back empty, likely
        // because Suno's server finished it on the Suno sign-in Safari already had. Saved passwords and passkeys are still offered.
        made.prefersEphemeralWebBrowserSession = true
        sheet = made
        if !made.start() {
            sheet = nil
            Core.send(["op": "oauth_cancel"])
            say(Core.text("went_wrong"))
        }
    }

    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        view.window ?? ASPresentationAnchor()
    }

    /// Says what went wrong, here, where the person is: in a message that stays until it's closed, since the
    /// sign-in sheet closing moves VoiceOver and cuts a spoken announcement short.
    private func say(_ text: String) {
        guard !text.isEmpty else { return }
        Core.remember(text)
        show(text, tries: 20)
    }

    /// Waits for the sheet to finish closing (up to five seconds), then shows `text` until it's closed.
    private func show(_ text: String, tries: Int) {
        guard view.window != nil else { return Core.announce(text) }
        if let showing = presentedViewController {
            if tries > 0, showing.isBeingDismissed || showing.isBeingPresented || !(showing is UIAlertController) {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { [weak self] in self?.show(text, tries: tries - 1) }
                return
            }
            if !(showing is UIAlertController) { return Core.announce(text) }
        }
        let message = UIAlertController(title: nil, message: text, preferredStyle: .alert)
        message.addAction(UIAlertAction(title: Core.text("close"), style: .default))
        (presentedViewController ?? self).present(message, animated: true)
    }

    /// The page stays in Tin Pan: once signed in, Suno's page goes on to a suno.com address the iPhone would
    /// otherwise open in Suno's own app. Addresses for other apps (suno://) aren't followed at all.
    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        let scheme = action.request.url?.scheme?.lowercased() ?? ""
        guard ["http", "https", "about", "blob", "data"].contains(scheme) else { return decisionHandler(.cancel) }
        // WebKit's "allow, without trying the app that claims the address" (allow + 2); plain allow elsewhere.
        decisionHandler(WKNavigationActionPolicy(rawValue: WKNavigationActionPolicy.allow.rawValue + 2) ?? .allow)
    }

    /// A sign-in that opens in a window of its own (another service's) opens in this page: it has no other windows.
    func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration, for action: WKNavigationAction,
                 windowFeatures: WKWindowFeatures) -> WKWebView? {
        webView.load(action.request)
        return nil
    }

    /// VoiceOver's escape (a two-finger scrub) goes back from a page a link opened, as Android's Back does, and otherwise
    /// closes the sign-in page. Cancel always closes it.
    override func accessibilityPerformEscape() -> Bool {
        if web.canGoBack { web.goBack() } else { close() }
        return true
    }

    /// The sites whose cookies go with the sign-in; later ones win a name clash, the order sign-in works with on
    /// the desktop.
    private static let sites = ["suno.com", "auth.suno.com", "clerk.suno.com"]

    private func tryCookies() {
        web.configuration.websiteDataStore.httpCookieStore.getAllCookies { [weak self] cookies in
            guard let self else { return }
            var jar: [(String, String)] = []
            for site in Self.sites {
                for cookie in cookies where cookie.domain.trimmingCharacters(in: CharacterSet(charactersIn: ".")) == site {
                    jar.removeAll { $0.0 == cookie.name }
                    jar.append((cookie.name, cookie.value))
                }
            }
            guard let client = jar.first(where: { $0.0 == "__client" })?.1 else { return }
            // Other cookies change all the time; only a new __client, or a session appearing, is worth a try.
            let state = client + String(jar.contains { $0.0 == "__session" })
            guard !self.trying, state != self.tried else { return }
            self.tried = state
            self.trying = true
            let all = jar.map { "\($0.0)=\($0.1)" }.joined(separator: "; ")
            Core.send(["op": "sign_in", "cookies": all, "device_id": Secrets.deviceId, "fresh": true])
        }
    }
}
