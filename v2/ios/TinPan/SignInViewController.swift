import UIKit
import WebKit

/// A web view's name for itself as Safari on the phone: Google turns away sign-ins from pages inside apps.
let safariAgent = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1"

/// Suno's own sign-in page. Once the page holds a signed-in Clerk "__client" cookie, the cookies are tried, and the
/// page closes by itself when they work, as on the desktop.
final class SignInViewController: UIViewController {
    private var web: WKWebView!
    private var timer: Timer?
    private var tried = ""
    private var trying = false
    private var listener = 0

    override func viewDidLoad() {
        super.viewDidLoad()
        title = Core.text("sign_in_to_suno")
        view.backgroundColor = .systemBackground
        let setup = WKWebViewConfiguration()
        setup.websiteDataStore = .default()
        web = WKWebView(frame: .zero, configuration: setup)
        web.customUserAgent = safariAgent
        web.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(web)
        NSLayoutConstraint.activate([
            web.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            web.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            web.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            web.trailingAnchor.constraint(equalTo: view.trailingAnchor),
        ])
        navigationItem.leftBarButtonItem = UIBarButtonItem(title: Core.text("cancel"), style: .plain, target: self, action: #selector(close))
        if let url = URL(string: "https://suno.com/sign-in") { web.load(URLRequest(url: url)) }
        listener = Core.listen { [weak self] event in
            switch event.str("event") {
            case "signed_in": self?.close()
            case "sign_in_failed", "failed": self?.trying = false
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
        dismiss(animated: true)
    }

    /// VoiceOver's escape (a two-finger scrub) closes the sign-in page.
    override func accessibilityPerformEscape() -> Bool {
        close()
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
