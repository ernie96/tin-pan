import UIKit
import WebKit

/// Suno's captcha, passed the way the desktop app passes it: Suno's own widget is run on suno.com/create in a web
/// view signed in as the user (it shares the sign-in page's cookies). The scripts come from Tin Pan's own code.
/// The first try shows nothing to press; if that isn't enough, the page comes again with the check box on it. The
/// token goes back to Tin Pan's code, which then makes the song.
final class CaptchaViewController: UIViewController {
    private enum Step { case loading, waitingForScript, settling, solving }

    private let check: Json
    private var web: WKWebView!
    private let status = UILabel()
    private var timer: Timer?
    private var step = Step.loading
    private var since = Date()
    /// The check box is on the page for the user to press.
    private var shown = false
    private var reloads = 0
    private var asking = false
    private var over = false

    init(_ check: Json) {
        self.check = check
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        status.numberOfLines = 0
        status.text = check.str("said")
        let setup = WKWebViewConfiguration()
        setup.websiteDataStore = .default()
        web = WKWebView(frame: .zero, configuration: setup)
        web.customUserAgent = safariAgent
        // Suno's page has nothing to do for a screen reader until there's a box to press.
        web.accessibilityElementsHidden = true
        let page = UIStackView(arrangedSubviews: [status, web])
        page.axis = .vertical
        page.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(page)
        NSLayoutConstraint.activate([
            page.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            page.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            page.leadingAnchor.constraint(equalTo: view.layoutMarginsGuide.leadingAnchor),
            page.trailingAnchor.constraint(equalTo: view.layoutMarginsGuide.trailingAnchor),
        ])
        navigationItem.leftBarButtonItem = UIBarButtonItem(title: Core.text("cancel"), style: .plain, target: self, action: #selector(cancel))
        load()
        timer = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self] _ in self?.look() }
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        Core.announce(status.text ?? "")
    }

    private func load() {
        if let url = URL(string: check.str("url")) { web.load(URLRequest(url: url)) }
        next(.loading)
    }

    private func next(_ step: Step) {
        self.step = step
        since = Date()
    }

    /// One look at the page, twice a second.
    private func look() {
        guard !over, !asking else { return }
        let waited = Date().timeIntervalSince(since)
        switch step {
        case .loading:
            read("loaded") { state in
                if state == self.check.str("loaded_value") {
                    self.loadCaptchaScript()
                    self.next(.waitingForScript)
                } else if waited > 90 {
                    self.notPassed()
                }
            }
        case .waitingForScript:
            read("ready") { ready in
                if ready == "true" { self.next(.settling) } else if waited > 20 { self.notPassed() }
            }
        case .settling:
            // Let the captcha script finish wiring itself up.
            guard waited > 2 else { return }
            read("ready") { ready in
                if ready == "true" {
                    self.run(self.check.str("reset"))
                    self.run(self.check.str(self.shown ? "solve_shown" : "solve_hidden"))
                    self.next(.solving)
                } else {
                    self.reloads += 1
                    if self.reloads > 3 { self.notPassed() } else {
                        self.loadCaptchaScript()
                        self.next(.waitingForScript)
                    }
                }
            }
        case .solving:
            read("result") { result in
                if !result.isEmpty && !result.hasPrefix("ERR:") {
                    self.end(result)
                } else if result.hasPrefix("ERR:") || waited > (self.shown ? 180 : 20) {
                    NSLog("TinPan: Suno's captcha failed (\(self.shown ? "shown" : "unseen")): \(result)")
                    self.notPassed()
                }
            }
        }
    }

    /// Runs one of the check's scripts and hands over what it gives, as text.
    private func read(_ script: String, then: @escaping (String) -> Void) {
        asking = true
        web.evaluateJavaScript(check.str(script)) { [weak self] value, _ in
            guard let self else { return }
            self.asking = false
            if !self.over { then((value as? String) ?? "") }
        }
    }

    private func run(_ script: String) {
        web.evaluateJavaScript(script, completionHandler: nil)
    }

    /// Turnstile's script is added to the page; hCaptcha comes with Suno's page, so there's none for it.
    private func loadCaptchaScript() {
        if check.has("load") { run(check.str("load")) }
    }

    /// The unseen try wasn't enough: the page comes again with the check box to press. The second time, it's over.
    private func notPassed() {
        if shown { return end(nil) }
        shown = true
        reloads = 0
        web.accessibilityElementsHidden = false
        status.text = check.str("shown_said")
        Core.announce(status.text ?? "")
        load()
    }

    @objc private func cancel() { end(nil) }

    /// VoiceOver's escape (a two-finger scrub) is Cancel: Tin Pan's code hears there's no token.
    override func accessibilityPerformEscape() -> Bool {
        cancel()
        return true
    }

    /// Gone some other way: the check still ends, so the song waiting for it isn't left waiting.
    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        if isBeingDismissed || navigationController?.isBeingDismissed == true { end(nil) }
    }

    /// Hands the token to Tin Pan's code, or tells it there's none, and closes.
    private func end(_ token: String?) {
        guard !over else { return }
        over = true
        timer?.invalidate()
        let done = check.str("done_op").isEmpty ? "captcha_done" : check.str("done_op")
        let failed = check.str("failed_op").isEmpty ? "captcha_failed" : check.str("failed_op")
        Core.send(token.map { ["op": done, "token": $0] } ?? ["op": failed])
        dismiss(animated: true)
    }
}
