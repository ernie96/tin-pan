import UIKit
import WebKit

/// Tin Pan's main screen: the library, and the lists opened on top of it, with the player's buttons and the bar of
/// tabs at the bottom. What the lists hold, what can be done with a row and what the menus offer all come from Tin
/// Pan's own code (Core); this screen shows them. Back is VoiceOver's escape (a two-finger scrub), or Close.
final class MainViewController: UIViewController, UITableViewDataSource, UITableViewDelegate, UIDocumentPickerDelegate {
    private var screens: [Screen] = []
    private let status = UILabel()
    private let signInButton = UIButton(type: .system)
    private let table = UITableView(frame: .zero, style: .plain)
    private let content = UIView()
    private let playback = UIStackView()
    private let nowPlaying = UIButton(type: .system)
    private let playPause = UIButton(type: .system)
    private let tabBar = UIStackView()
    private let tabScroller = UIScrollView()

    private var signedIn = false
    private var userName = ""
    private var loading = false
    /// Where the next page of the library starts; nil when there's no more.
    private var nextCursor: String?
    /// What to do once the library page asked for is in.
    private var afterPage: (() -> Void)?
    /// The library changed while a page of it was on its way: that page isn't shown, and the library is read again.
    private var pageOutdated = false
    private var inFront = false
    private var saidMeanwhile: String?
    /// How the line of the event being handled is to be spoken: "quiet" news, "error", or asked for ("").
    private var eventLevel = ""

    // ── Building the screen ─────────────────────────────────────────────

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        status.numberOfLines = 0
        status.font = .preferredFont(forTextStyle: .footnote)
        status.adjustsFontForContentSizeCategory = true
        signInButton.setTitle(Core.text("sign_in"), for: .normal)
        signInButton.addAction(UIAction { [weak self] _ in self?.openSignIn() }, for: .touchUpInside)
        table.dataSource = self
        table.delegate = self
        table.register(UITableViewCell.self, forCellReuseIdentifier: "row")
        content.addSubview(table)
        pin(table, in: content)
        func button(_ text: String, _ made: UIButton = UIButton(type: .system), _ action: @escaping () -> Void) -> UIButton {
            made.setTitle(Core.text(text), for: .normal)
            made.titleLabel?.adjustsFontForContentSizeCategory = true
            made.titleLabel?.numberOfLines = 2
            made.titleLabel?.textAlignment = .center
            easyToTap(made)
            made.addAction(UIAction { _ in action() }, for: .touchUpInside)
            return made
        }
        func row(_ buttons: [UIButton]) -> UIStackView {
            let made = UIStackView(arrangedSubviews: buttons)
            made.distribution = .fillEqually
            return made
        }
        // The song, and whether it's playing; double-tapped, it says where the song is.
        nowPlaying.titleLabel?.font = .preferredFont(forTextStyle: .headline)
        nowPlaying.titleLabel?.adjustsFontForContentSizeCategory = true
        nowPlaying.titleLabel?.numberOfLines = 2
        nowPlaying.setTitleColor(.label, for: .normal)
        nowPlaying.contentHorizontalAlignment = .leading
        easyToTap(nowPlaying)
        nowPlaying.addAction(UIAction { _ in Playback.nowPlaying() }, for: .touchUpInside)
        playback.axis = .vertical
        playback.isLayoutMarginsRelativeArrangement = true
        playback.layoutMargins = UIEdgeInsets(top: 0, left: 16, bottom: 0, right: 16)
        playback.addArrangedSubview(nowPlaying)
        playback.addArrangedSubview(row([button("previous") { Playback.previous() }, button("play", playPause) { [weak self] in self?.playOrPause() }, button("next") { Playback.next(atEnd: false) }]))
        playback.addArrangedSubview(row([button("back") { Playback.seekBy(-Playback.seekSeconds) }, button("stop") { Playback.stop(said: true) }, button("forward") { Playback.seekBy(Playback.seekSeconds) }]))
        tabBar.spacing = 12
        tabBar.translatesAutoresizingMaskIntoConstraints = false
        tabScroller.addSubview(tabBar)
        NSLayoutConstraint.activate([
            tabBar.topAnchor.constraint(equalTo: tabScroller.contentLayoutGuide.topAnchor),
            tabBar.bottomAnchor.constraint(equalTo: tabScroller.contentLayoutGuide.bottomAnchor),
            tabBar.leadingAnchor.constraint(equalTo: tabScroller.contentLayoutGuide.leadingAnchor, constant: 8),
            tabBar.trailingAnchor.constraint(equalTo: tabScroller.contentLayoutGuide.trailingAnchor, constant: -8),
            tabBar.heightAnchor.constraint(equalTo: tabScroller.frameLayoutGuide.heightAnchor),
            tabScroller.heightAnchor.constraint(equalToConstant: 48),
        ])
        tabScroller.isHidden = true
        // The line said at the top starts where the list's rows do.
        let said = UIStackView(arrangedSubviews: [status])
        said.isLayoutMarginsRelativeArrangement = true
        said.layoutMargins = UIEdgeInsets(top: 4, left: 16, bottom: 4, right: 16)
        let page = UIStackView(arrangedSubviews: [said, signInButton, content, playback, tabScroller])
        page.axis = .vertical
        page.spacing = 4
        page.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(page)
        NSLayoutConstraint.activate([
            page.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            page.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor),
            page.leadingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.leadingAnchor),
            page.trailingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.trailingAnchor),
        ])
        Core.listen { [weak self] event in self?.heard(event) }
        Playback.playingChanged = { [weak self] in self?.playingChanged() }
        Playback.stateChanged = { [weak self] in self?.showPlayer() }
        showPlayer()
        // VoiceOver reached the playing song: a click, when Settings asks for one, as the desktop's arrow keys get.
        NotificationCenter.default.addObserver(forName: UIAccessibility.elementFocusedNotification, object: nil, queue: .main) { [weak self] note in
            guard let self, Core.cueClicks, let cell = note.userInfo?[UIAccessibility.focusedElementUserInfoKey] as? UITableViewCell,
                  let at = self.table.indexPath(for: cell), at.row < self.shownRows.count else { return }
            let row = self.shownRows[at.row]
            if row.isSong && row.id == Playback.playing { Playback.click() }
        }
        showMenus()
        // Now that what comes can be shown: the message about Tin Pan, and the quiet update check.
        Core.send(["op": "startup_checks", "check_updates": Core.checksUpdates])
        if let cookies = Secrets.load() { signIn(cookies) } else { showSignedOut(Core.text("not_signed_in")) }
    }

    /// The line about the song, and what the button under it does now.
    private func showPlayer() {
        let state = Playback.state
        // It's there with nothing playing too: coming and going, it would move the list VoiceOver is in.
        let line = state.map { Core.text($0.playing ? "playing_song" : "paused_song").replacingOccurrences(of: "{0}", with: $0.title) } ?? Core.text("nothing_playing")
        // Set only when they change: VoiceOver may be on them.
        if nowPlaying.title(for: .normal) != line { nowPlaying.setTitle(line, for: .normal) }
        let does = Core.text(state?.playing == true ? "pause" : "play")
        if playPause.title(for: .normal) != does { playPause.setTitle(does, for: .normal) }
    }

    /// At least as tall as a finger needs.
    private func easyToTap(_ button: UIButton) {
        button.heightAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
    }

    private func pin(_ inner: UIView, in outer: UIView) {
        inner.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            inner.topAnchor.constraint(equalTo: outer.topAnchor),
            inner.bottomAnchor.constraint(equalTo: outer.bottomAnchor),
            inner.leadingAnchor.constraint(equalTo: outer.leadingAnchor),
            inner.trailingAnchor.constraint(equalTo: outer.trailingAnchor),
        ])
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        inFront = true
        if let line = saidMeanwhile {
            saidMeanwhile = nil
            status.text = line
            Core.announceAfterOpening(line)
        }
        showPageLater()
        current?.form.shown()
    }

    override func viewWillDisappear(_ animated: Bool) {
        inFront = false
        super.viewWillDisappear(animated)
    }

    /// Says one line: shown at the top, and read by the screen reader. A line that comes while another screen is in
    /// front waits until this one is back.
    private func say(_ text: String, _ level: String? = nil) {
        guard !text.isEmpty else { return }
        let level = level ?? eventLevel
        Core.remember(text)
        guard Core.spoken(level) else { return }
        guard inFront else {
            if !Core.formShowing { saidMeanwhile = text }
            return
        }
        status.text = text
        Core.announce(text)
    }

    // ── What Tin Pan's network thread reports ───────────────────────────

    private func heard(_ event: Json) {
        let outer = eventLevel
        eventLevel = event.str("level")
        defer { eventLevel = outer }
        switch event.str("event") {
        case "signed_in": showSignedIn(event.str("user_name"), event.str("said"))
        // Cookies from the sign-in page that don't work yet leave that page open.
        case "sign_in_failed": if !event.bool("fresh") { failed(event) }
        case "signed_out": showSignedOut(event.str("said"))
        case "library": showLibraryPage(event)
        case "list": openList(event)
        case "page": showTextPage(event)
        case "captcha": presentOnTop(CaptchaViewController(event))
        // Create and the forms made from a song open as tabs, which stay for more variations; others as a page.
        case "form": if event.bool("tab") { openTab(event) } else { presentOnTop(FormViewController(event)) }
        case "listen_task": presentOnTop(ListenViewController(event))
        case "save_file": saveFile(event)
        case "confirm": confirm(event)
        case "added":
            // New songs go at the top of the library; one already there is brought up to date.
            if let library = screens.first {
                for json in event.list("rows").reversed() {
                    let row = Row(json)
                    library.rows.removeAll { $0.id == row.id }
                    library.rows.insert(row, at: 0)
                }
                if screens.count == 1 { show() }
            }
            say(event.str("said"))
        case "copy":
            UIPasteboard.general.string = event.str("text")
            say(event.str("said"))
        // Playback has started it by now; here it's said.
        case "song": if Playback.playing == event.str("id") { say(event.str("said")) }
        case "song_failed": if Playback.gaveUp(on: event.str("id")) { failed(event) }
        case "row":
            for screen in screens { for row in screen.rows where row.isSong && row.id == event.str("id") { row.redraw(event.obj("change") ?? [:]) } }
            refreshRows()
            say(event.str("said"))
        case "removed":
            let ids = (event["ids"] as? [String]) ?? []
            for screen in screens {
                screen.rows.removeAll { $0.isSong && ids.contains($0.id) }
                screen.marked.removeAll { ids.contains($0) }
            }
            show()
            closeEmptyQueue()
            say(event.str("said"))
        case "say": if inFront || !event.bool("now_only") { say(event.str("said")) }
        // Core has kept or forgotten it.
        case "any_audio_key": say(event.str("said"))
        case "settings_saved":
            refreshRows()
            say(event.str("said"))
        // New Library filters, or songs changed together: the library is read again.
        case "filters_saved", "reload_library":
            say(event.str("said"))
            reloadLibrary()
        // The library didn't load (why comes next, as "failed"): it can be asked for again.
        case "library_failed":
            loading = false
            if !readAgain() { afterPage = nil }
        case "failed": failed(event)
        default: break
        }
    }

    // ── Signing in and out ──────────────────────────────────────────────

    private func signIn(_ cookies: String) {
        Core.send(["op": "sign_in", "cookies": cookies, "device_id": Secrets.deviceId])
    }

    private func showSignedIn(_ name: String, _ said: String) {
        signedIn = true
        userName = name
        screens.removeAll()
        let library = Screen(title: Core.text("library"), request: nil, end: Core.text("end_of_library"))
        library.more = { [weak self] then in
            guard let self, self.nextCursor != nil else { return false }
            if self.loading {
                if self.afterPage == nil { self.afterPage = then }
            } else {
                self.loadLibrary(more: true, then: then)
            }
            return true
        }
        screens.append(library)
        signInButton.isHidden = true
        playback.isHidden = false
        showTab(nil)
        showMenus()
        show()
        say(said)
        loadLibrary(more: false)
    }

    private func showSignedOut(_ said: String) {
        signedIn = false
        // The tabs stay, hidden, with what's typed in them; they come back with the next sign-in.
        showTab(nil)
        Playback.stop()
        screens.removeAll()
        userName = ""
        nextCursor = nil
        loading = false
        afterPage = nil
        pageOutdated = false
        signInButton.isHidden = false
        table.isHidden = true
        playback.isHidden = true
        showMenus()
        show()
        say(said)
    }

    private func openSignIn() {
        presentOnTop(SignInViewController())
    }

    /// Opens a page over whatever is showing. A page fills the screen, so this one knows it's behind and keeps
    /// what's said for when it's back, and the page closes only through its own Cancel or Close. A page still
    /// closing is waited for, so what comes meanwhile isn't lost.
    private func presentOnTop(_ shown: UIViewController) {
        let page: UIViewController
        if shown is UIAlertController || shown is UIDocumentPickerViewController {
            page = shown
        } else {
            page = UINavigationController(rootViewController: shown)
            page.modalPresentationStyle = .fullScreen
        }
        present(page: page)
    }

    private func present(page: UIViewController) {
        var top: UIViewController = self
        while let over = top.presentedViewController {
            if over.isBeingDismissed {
                let again: () -> Void = { [weak self] in self?.present(page: page) }
                if let closing = over.transitionCoordinator {
                    closing.animate(alongsideTransition: nil) { _ in again() }
                } else {
                    DispatchQueue.main.asyncAfter(deadline: .now() + 0.5, execute: again)
                }
                return
            }
            top = over
        }
        top.present(page, animated: true)
    }

    private func signOut() {
        Secrets.forget()
        // The sign-in page's own copy of the sign-in goes too, so the next sign-in starts clean.
        WKWebsiteDataStore.default().removeData(ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(), modifiedSince: .distantPast) {}
        Core.send(["op": "sign_out"])
    }

    /// Something didn't work: it's said, and when Suno has ended the sign-in, the app is signed out.
    private func failed(_ event: Json) {
        if event.bool("sign_in_needed") {
            Secrets.forget()
            // Tin Pan's own code forgets the account too: its name, plan, personas and lists. Up next and Resume stay,
            // as it's most often the same person who signs in again.
            Core.send(["op": "sign_out", "ended": true])
            showSignedOut(event.str("error"))
        } else {
            say(event.str("error"), "error")
        }
    }

    // ── The lists ───────────────────────────────────────────────────────

    private var shownRows: [Row] { screens.last?.rows ?? [] }

    /// The rows on screen say again what they are (playing, marked, changed) without the list being rebuilt, so
    /// VoiceOver stays on the row it's on.
    private func refreshRows() {
        guard current == nil, table.numberOfRows(inSection: 0) == shownRows.count, let onScreen = table.indexPathsForVisibleRows else {
            return table.reloadData()
        }
        table.reconfigureRows(at: onScreen)
    }

    /// Another song plays, or none. One that came from Up next leaves that list when it's the one showing.
    private func playingChanged() {
        if let top = screens.last, top.isQueue {
            let waiting = Set(Playback.queued().map(\.id))
            let played = top.rows.indices.filter { !waiting.contains(top.rows[$0].id) }
            let shownWhole = current == nil && table.numberOfRows(inSection: 0) == top.rows.count
            top.rows.removeAll { !waiting.contains($0.id) }
            if top.rows.isEmpty { return closeEmptyQueue() }
            // Only those rows go, so VoiceOver stays on the one it's on.
            if shownWhole && !played.isEmpty { table.deleteRows(at: played.map { IndexPath(row: $0, section: 0) }, with: .none) }
        }
        refreshRows()
    }

    /// Up next closes once nothing is left in it, as when its last song is taken out by hand.
    private func closeEmptyQueue() {
        if let top = screens.last, top.isQueue, top.rows.isEmpty { openQueue(replace: true) }
    }

    /// Puts the list on top on screen, with its name in the title.
    private func show() {
        table.reloadData()
        if current == nil { title = listTitle() }
        showTabBar()
        showMenus()
    }

    private func listTitle() -> String {
        if let screen = screens.last, screens.count > 1 { return screen.title }
        return userName.isEmpty ? "Tin Pan" : "Tin Pan - \(userName)"
    }

    /// The first page of the library again, or the next one; `then` runs once a next page is in.
    private func loadLibrary(more: Bool, then: (() -> Void)? = nil) {
        guard signedIn, !loading, !(more && nextCursor == nil) else { return }
        loading = true
        afterPage = then
        var request: Json = ["op": "library", "more": more]
        if more, let cursor = nextCursor { request["cursor"] = cursor }
        if let refused = Core.ask(request) {
            loading = false
            afterPage = nil
            say(refused, "error")
        }
    }

    /// The library from its start again; a page of it that's on its way comes first, and isn't shown.
    private func reloadLibrary() {
        if loading { pageOutdated = true } else { loadLibrary(more: false) }
    }

    /// Reads the library again if it changed while the page that has just come, or failed, was on its way.
    private func readAgain() -> Bool {
        guard pageOutdated else { return false }
        pageOutdated = false
        // A song waiting for the page to go on (the last one ended) waits for this one instead.
        loadLibrary(more: false, then: afterPage)
        return true
    }

    private func showLibraryPage(_ event: Json) {
        guard let library = screens.first else { return }
        loading = false
        if readAgain() { return }
        if !event.bool("more") { library.rows.removeAll() }
        let before = library.rows.count
        for json in event.list("rows") {
            let row = Row(json)
            // A page asked for twice would otherwise put its songs in twice.
            if !library.rows.contains(where: { $0.id == row.id }) { library.rows.append(row) }
        }
        nextCursor = event["next_cursor"] as? String
        if !event.bool("more") { library.marked.removeAll { id in !library.rows.contains { $0.id == id } } }
        if screens.count == 1 {
            if event.bool("more"), current == nil, table.numberOfRows(inSection: 0) == before {
                // The next page goes in under the rows there, so VoiceOver keeps its place.
                table.insertRows(at: (before..<library.rows.count).map { IndexPath(row: $0, section: 0) }, with: .none)
            } else {
                show()
            }
        }
        if library.rows.isEmpty { say(Core.text("no_songs")) }
        let then = afterPage
        afterPage = nil
        then?()
    }

    /// A list that came back: it opens on top, or takes the place of itself when it's the one showing. One read
    /// again after a change (`refresh`) is only shown in place of itself.
    private func openList(_ event: Json) {
        let request = event.obj("request")
        guard signedIn else {
            // Contact's addresses, which need no account and no screen for lists.
            if Self.withoutAccount.contains(request?.str("op") ?? "") { pickFrom(event) }
            return
        }
        let title = event.str("title")
        let said = event.str("said")
        let refresh = event.bool("refresh")
        let showing = screens.count > 1 && screens.last?.title == title
        if refresh && !showing { return say(said) }
        // Refresh sends the request the list answers again; one read again after a change keeps the first one's.
        let screen = Screen(title: title, request: refresh ? screens.last?.request : request, end: event.str("end").isEmpty ? nil : event.str("end"))
        screen.rows = event.list("rows").map(Row.init)
        if showing, let replaced = screens.popLast() {
            // What's playing from the list goes on from the list that takes its place, and so do its marks.
            Playback.moved(replaced, screen)
            screen.marked = replaced.marked.filter { id in screen.rows.contains { $0.id == id } }
        }
        screens.append(screen)
        show()
        if !refresh && current != nil { showTab(nil) }
        // Only with the list showing: under a tab the table has no rows to go to.
        let rowsShown = table.numberOfRows(inSection: 0)
        if let select = event["select"] as? String, let at = screen.rows.firstIndex(where: { $0.id == select }), at < rowsShown {
            table.scrollToRow(at: IndexPath(row: at, section: 0), at: .middle, animated: false)
        } else if !refresh, rowsShown > 0 {
            table.scrollToRow(at: IndexPath(row: 0, section: 0), at: .top, animated: false)
        }
        if !said.isEmpty { say(said) } else if !refresh { say(title) }
    }

    /// A list as a sheet to pick from, with no screen for lists (signed out).
    private func pickFrom(_ event: Json) {
        let sheet = UIAlertController(title: event.str("title"), message: nil, preferredStyle: .actionSheet)
        for row in event.list("rows").map(Row.init) {
            sheet.addAction(UIAlertAction(title: row.text, style: .default) { [weak self] _ in self?.activate(row) })
        }
        sheet.addAction(UIAlertAction(title: Core.text("cancel"), style: .cancel))
        sheet.popoverPresentationController?.barButtonItem = navigationItem.rightBarButtonItems?.first
        presentOnTop(sheet)
    }

    /// Sends a request. False, having said why, when it can't be done.
    @discardableResult
    private func open(_ request: Json) -> Bool {
        guard let refused = Core.ask(request) else { return true }
        say(refused, "error")
        return false
    }

    /// Sends what a row, one of its actions or a menu entry asks for: after the line it needs has been typed
    /// (`ask`), after a yes (`confirm`), or with a file chosen (`pick`). `then` runs once it has been sent.
    private func perform(_ wanted: Json, _ request: Json, then: @escaping () -> Void = {}) {
        if playerAsked(request) { return then() }
        if let pick = wanted.obj("pick") {
            picking = (pick, request, then)
            present(Picked.picker((pick["types"] as? [String]) ?? [pick.str("mime")], for: self), animated: true)
        } else if let ask = wanted.obj("ask") {
            let dialog = UIAlertController(title: ask.str("title"), message: ask.str("intro").isEmpty ? nil : ask.str("intro"), preferredStyle: .alert)
            dialog.addTextField { line in
                line.accessibilityLabel = ask.str("label").isEmpty ? ask.str("title") : ask.str("label")
                line.text = ask.str("value")
            }
            dialog.addAction(UIAlertAction(title: Core.text("cancel"), style: .cancel))
            dialog.addAction(UIAlertAction(title: ask.str("ok"), style: .default) { [weak self] _ in
                var sent = request
                sent[ask.str("field")] = dialog.textFields?.first?.text ?? ""
                if self?.open(sent) == true { then() }
            })
            present(dialog, animated: true)
        } else if let confirm = wanted.obj("confirm") {
            let dialog = UIAlertController(title: nil, message: confirm.str("text"), preferredStyle: .alert)
            dialog.addAction(UIAlertAction(title: Core.text("cancel"), style: .cancel))
            dialog.addAction(UIAlertAction(title: confirm.str("ok"), style: .default) { [weak self] _ in if self?.open(request) == true { then() } })
            present(dialog, animated: true)
        } else if open(request) {
            then()
        }
    }

    /// A question from Tin Pan's own code: its yes sends the request; a No that's remembered sends that too.
    private func confirm(_ event: Json) {
        let dialog = UIAlertController(title: event.str("title").isEmpty ? nil : event.str("title"), message: event.str("text"), preferredStyle: .alert)
        dialog.addAction(UIAlertAction(title: event.str("no").isEmpty ? Core.text("cancel") : event.str("no"), style: .cancel) { _ in
            if let no = event.obj("no_request") { Core.send(no) }
        })
        dialog.addAction(UIAlertAction(title: event.str("ok"), style: .default) { [weak self] _ in
            guard let self, let request = event.obj("request") else { return }
            if !self.playerAsked(request) { self.open(request) }
        })
        // It may come while a page is open (the update offer, the WAV question from a form): it goes on top.
        presentOnTop(dialog)
    }

    private func closeTopList() {
        if screens.count > 1 { screens.removeLast() }
        show()
    }

    /// Back: from a tab to the list; from a list to the one under it.
    override func accessibilityPerformEscape() -> Bool {
        if current != nil {
            showTab(nil)
            focusShown()
            return true
        }
        guard screens.count > 1 else { return false }
        screens.removeLast()
        show()
        say(screens.last?.title ?? "", "")
        return true
    }

    @objc private func back() { _ = accessibilityPerformEscape() }

    private func refresh() {
        if !signedIn {
            if let cookies = Secrets.load() { signIn(cookies) }
        } else if screens.last?.isQueue == true {
            openQueue(replace: true)
        } else if screens.count > 1, let request = screens.last?.request {
            // A list of what the player is set to is asked for with what that is now.
            if !playerAsked(request) { open(request) }
        } else {
            reloadLibrary()
        }
    }

    // ── The table ───────────────────────────────────────────────────────

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int { current == nil ? shownRows.count : 0 }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "row", for: indexPath)
        let row = shownRows[indexPath.row]
        // The playing song, when Settings asks, and a marked song say so after themselves, as on the desktop.
        var label = row.text
        if row.isSong && row.id == Playback.playing && Core.cueSays { label += ", \(Core.text("playing_row"))" }
        if row.isSong && (screens.last?.marked.contains(row.id) ?? false) { label += ", \(Core.text("marked"))" }
        var shown = cell.defaultContentConfiguration()
        shown.text = label
        shown.textProperties.numberOfLines = 0
        cell.contentConfiguration = shown
        cell.accessibilityCustomActions = customActions(row)
        return cell
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: false)
        activate(shownRows[indexPath.row])
    }

    /// The list's next page, as the end comes near.
    func tableView(_ tableView: UITableView, willDisplay cell: UITableViewCell, forRowAt indexPath: IndexPath) {
        if screens.count == 1 && indexPath.row >= shownRows.count - 5 { loadLibrary(more: true) }
    }

    /// Touch and hold: the same actions as VoiceOver's actions rotor, for everyone.
    func tableView(_ tableView: UITableView, contextMenuConfigurationForRowAt indexPath: IndexPath, point: CGPoint) -> UIContextMenuConfiguration? {
        let row = shownRows[indexPath.row]
        let actions = customActions(row).map { action in UIAction(title: action.name) { _ in _ = action.actionHandler?(action) } }
        guard !actions.isEmpty else { return nil }
        return UIContextMenuConfiguration(identifier: nil, previewProvider: nil) { _ in UIMenu(children: actions) }
    }

    /// A row's actions in VoiceOver's actions rotor: play and mark for a song, then the row's own.
    private func customActions(_ row: Row) -> [UIAccessibilityCustomAction] {
        var all: [UIAccessibilityCustomAction] = []
        if row.isSong {
            all.append(UIAccessibilityCustomAction(name: Core.text("mark")) { [weak self] _ in self?.toggleMark(row); return true })
        }
        for action in row.actions {
            all.append(UIAccessibilityCustomAction(name: action.str("label")) { [weak self] _ in self?.run(row, action); return true })
        }
        return all
    }

    /// Double-tap: plays a song, opens anything else.
    private func activate(_ row: Row) {
        if row.isSong { return play(row) }
        guard let request = row.open else { return }
        perform(row.json, request) { [weak self] in if row.once { self?.closeTopList() } }
    }

    /// Runs one of a row's actions, asking first when the action says to.
    private func run(_ row: Row, _ action: Json) {
        var request = action.obj("request") ?? [:]
        switch request.str("op") {
        case "queue_add": return Playback.enqueue(row, first: false)
        case "queue_next": return Playback.enqueue(row, first: true)
        case "queue_remove":
            Playback.unqueue(row)
            return openQueue(replace: true)
        default: break
        }
        if row.isSong {
            request["clip"] = row.clip
            request["mine"] = row.json.bool("mine")
        }
        // Make from it goes with the list's marked songs, for Mashup with the marked song.
        if action.bool("marks") { request["clips"] = clips(onlyMarked: true) }
        perform(action, request)
    }

    // ── Marks ───────────────────────────────────────────────────────────

    private func countMarked(_ screen: Screen) -> String { Core.text("count_marked").replacingOccurrences(of: "{0}", with: "\(screen.marked.count)") }

    private func toggleMark(_ row: Row) {
        guard let screen = screens.last else { return }
        let marked = !screen.marked.contains(row.id)
        if marked { screen.marked.append(row.id) } else { screen.marked.removeAll { $0 == row.id } }
        refreshRows()
        say("\(Core.text(marked ? "marked_now" : "unmarked_now")) \(countMarked(screen))")
    }

    private func markAll() {
        guard let screen = screens.last else { return }
        let songs = screen.rows.filter(\.isSong)
        if songs.isEmpty { return say(Core.text("no_songs")) }
        for row in songs where !screen.marked.contains(row.id) { screen.marked.append(row.id) }
        refreshRows()
        say(countMarked(screen))
    }

    private func clearMarks() {
        guard let screen = screens.last else { return }
        if screen.marked.isEmpty { return say(countMarked(screen)) }
        screen.marked.removeAll()
        refreshRows()
        say(Core.text("marks_cleared"))
    }

    /// The songs of the list showing, in its order: every one, or only the marked ones.
    private func clips(onlyMarked: Bool) -> [Json] {
        guard let screen = screens.last else { return [] }
        return screen.rows.filter { $0.isSong && (!onlyMarked || screen.marked.contains($0.id)) }.map(\.clip)
    }

    // ── Playing ─────────────────────────────────────────────────────────

    /// A song picked in Up next plays from there and leaves it; any other plays from its list.
    private func play(_ row: Row) {
        let screen = screens.last
        guard screen?.isQueue == true else { return Playback.play(row, from: screen) }
        Playback.playQueued(row)
        openQueue(replace: true)
    }

    /// With nothing playing, the first song of the list showing plays.
    private func playOrPause() {
        if !Playback.playOrPause(), let first = screens.last?.rows.first(where: { $0.isSong && $0.canPlay }) { play(first) }
    }

    /// The Playback list's entries, and others the app does itself. False for any other request.
    private func playerAsked(_ request: Json) -> Bool {
        switch request.str("op") {
        case "now_playing": Playback.nowPlaying()
        case "seek_percent": Playback.seekPercent(request.int("by"))
        case "restart": Playback.restart()
        case "resume": Playback.resume()
        case "up_next": openQueue(replace: false)
        case "queue_clear":
            Playback.clearQueue()
            if screens.last?.isQueue == true { openQueue(replace: true) }
        case "speeds": open(Playback.askForSpeeds())
        case "speed": Playback.playAt(request.int("percent"), said: request.str("said"))
        case "sleep_times": open(Playback.askForSleepTimes())
        case "sleep": Playback.sleep(seconds: request.int("seconds"), atSongEnd: request.bool("song_end"), said: request.str("said"))
        case "live_lyrics": Playback.toggleLiveLyrics()
        case "all_lyric_lines": Playback.toggleAllLines()
        // The iPhone chooses where sound goes itself: its own route picker, as Control Center has.
        case "output", "second_output", "toggle_output": showRoutePicker()
        // Contact and Donate: the address in the browser or the mail app.
        case "open_url":
            if let url = URL(string: request.str("url")) { UIApplication.shared.open(url) }
        default: return false
        }
        return true
    }

    private func showRoutePicker() {
        presentOnTop(OutputViewController())
    }

    /// Up next, as a list made here from the player's queue.
    private func openQueue(replace: Bool) {
        let queued = Playback.queued()
        if queued.isEmpty && !replace { return say(Core.text("queue_empty")) }
        let screen = Screen(title: Core.text("up_next"), request: nil, end: Core.text("queue_empty"))
        screen.isQueue = true
        // An action only the list a row is in gives it (`list_only`).
        let remove: Json = ["label": Core.text("remove_from_queue"), "request": ["op": "queue_remove"], "list_only": true]
        for row in queued {
            var json = row.json
            // Without the ones that act on the list the song was queued from (Remove from playlist, Move up).
            json["actions"] = [remove] + row.actions.filter { !$0.bool("list_only") }
            screen.rows.append(Row(json))
        }
        if replace && screens.last?.isQueue == true { screens.removeLast() }
        // Emptied: the list closes; what was taken out has been said already.
        if !replace || !screen.rows.isEmpty { screens.append(screen) }
        show()
        if !replace {
            if current != nil { showTab(nil) }
            say(screen.title)
        }
    }

    // ── Pages, files and the menus ──────────────────────────────────────

    /// A page waiting for this screen to be in front (the message about Tin Pan, which comes by itself).
    private var pageLater: Json?

    private func showTextPage(_ event: Json) {
        let keep = event.obj("keep_when_shown")
        if keep != nil && (!inFront || presentedViewController != nil) {
            pageLater = event
            // A dialog over this screen (the update offer) closes without telling it: looked for again in a moment.
            if inFront { DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in self?.showPageLater() } }
            return
        }
        presentOnTop(TextViewController(title: event.str("title"), text: event.str("text")))
        if let keep { Core.keep(keep) }
    }

    private func showPageLater() {
        guard let page = pageLater else { return }
        pageLater = nil
        showTextPage(page)
    }

    /// A request waiting for a file to be chosen: the field its path goes in, and what runs once it's sent.
    private var picking: (pick: Json, request: Json, then: () -> Void)?
    /// A file Tin Pan wrote, waiting for the place to save it.
    private var saving: Json?

    private func saveFile(_ event: Json) {
        saving = event
        let picker = UIDocumentPickerViewController(forExporting: [URL(fileURLWithPath: event.str("path"))], asCopy: true)
        picker.delegate = self
        presentOnTop(picker)
    }

    func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        if let written = saving {
            saving = nil
            try? FileManager.default.removeItem(atPath: written.str("path"))
            let name = urls.first?.lastPathComponent ?? written.str("name")
            return say(written.str("said").replacingOccurrences(of: "{name}", with: name), "")
        }
        guard let chosen = urls.first else { return }
        if let into = pickingInto {
            pickingInto = nil
            guard let name = Picked.keep(chosen, in: into.folder) else { return say(Core.text("went_wrong"), "error") }
            return into.done(name)
        }
        guard let waiting = picking else { return }
        picking = nil
        guard let copy = Picked.toSend(chosen) else { return say(Core.text("went_wrong"), "error") }
        var request = waiting.request
        request[waiting.pick.str("field")] = copy.path
        if !waiting.pick.str("name").isEmpty { request[waiting.pick.str("name")] = chosen.lastPathComponent }
        if open(request) { waiting.then() }
    }

    func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
        if let written = saving { try? FileManager.default.removeItem(atPath: written.str("path")) }
        saving = nil
        picking = nil
        pickingInto = nil
    }

    /// Navigation at the top left; Make and More options at the top right. Close is there while a list or a tab is
    /// over the library.
    private func showMenus() {
        // Built again only when they change: buttons put back would throw VoiceOver off the one it's on.
        let hasClose = current != nil || screens.count > 1
        let shape = "\(signedIn) \(hasClose)"
        guard shape != menusShape else { return }
        menusShape = shape
        let navigation = UIBarButtonItem(title: Core.text("navigation"), style: .plain, target: self, action: #selector(showNavigation))
        var left = [navigation]
        if hasClose { left.append(UIBarButtonItem(title: Core.text("close"), style: .plain, target: self, action: #selector(back))) }
        navigationItem.leftBarButtonItems = signedIn ? left : []
        let more = UIBarButtonItem(title: Core.text("more_options"), style: .plain, target: self, action: #selector(showMore))
        let make = UIBarButtonItem(title: Core.text("make"), style: .plain, target: self, action: #selector(showMake))
        navigationItem.rightBarButtonItems = signedIn ? [more, make] : [more]
    }

    private var menusShape = ""

    @objc private func showNavigation() { showMenu("places") }
    @objc private func showMake() { showMenu("make") }

    private func entries(_ group: String) -> [Json] { Core.menu.filter { $0.str("group") == group } }

    private func showMenu(_ group: String) {
        let sheet = UIAlertController(title: Core.text(group == "places" ? "navigation" : "make"), message: nil, preferredStyle: .actionSheet)
        if group == "places" { sheet.addAction(UIAlertAction(title: Core.text("library"), style: .default) { [weak self] _ in self?.showLibrary() }) }
        for entry in entries(group) {
            sheet.addAction(UIAlertAction(title: entry.str("label"), style: .default) { [weak self] _ in self?.choose(entry) })
        }
        sheet.addAction(UIAlertAction(title: Core.text("cancel"), style: .cancel))
        sheet.popoverPresentationController?.barButtonItem = group == "places" ? navigationItem.leftBarButtonItem : navigationItem.rightBarButtonItems?.last
        present(sheet, animated: true)
    }

    private static let withoutAccount: Set<String> = ["report_form", "contact", "help", "repeat", "message_history", "licenses", "about"]

    @objc private func showMore() {
        let sheet = UIAlertController(title: Core.text("more_options"), message: nil, preferredStyle: .actionSheet)
        // Signed out, the entries that need no account: help, the messages, and Report a problem, so a
        // sign-in that fails can be reported.
        for entry in entries("more") where signedIn || Self.withoutAccount.contains(entry.obj("request")?.str("op") ?? "") {
            sheet.addAction(UIAlertAction(title: entry.str("label"), style: .default) { [weak self] _ in self?.choose(entry) })
        }
        if signedIn || Secrets.load() != nil {
            sheet.addAction(UIAlertAction(title: Core.text("refresh"), style: .default) { [weak self] _ in self?.refresh() })
        }
        sheet.addAction(UIAlertAction(title: Core.text(signedIn ? "sign_out" : "sign_in"), style: .default) { [weak self] _ in
            guard let self else { return }
            if self.signedIn { self.signOut() } else { self.openSignIn() }
        })
        sheet.addAction(UIAlertAction(title: Core.text("cancel"), style: .cancel))
        sheet.popoverPresentationController?.barButtonItem = navigationItem.rightBarButtonItems?.first
        present(sheet, animated: true)
    }

    /// The library, in front of any tab and other list.
    private func showLibrary() {
        while screens.count > 1 { screens.removeLast() }
        show()
        if current != nil { showTab(nil) }
        say(Core.text("library"))
    }

    /// Sends a menu entry's request, after asking for the line it needs when it needs one.
    private func choose(_ entry: Json) {
        var request = entry.obj("request") ?? [:]
        switch request.str("op") {
        // The marks are the app's own.
        case "mark_all": return markAll()
        case "clear_marks": return clearMarks()
        // What was said is the app's: Repeat says the last line again; the history opens as a page.
        case "repeat":
            let last = Core.last ?? Core.text("nothing_said")
            status.text = last
            return Core.announce(last)
        case "message_history":
            let lines = Core.messages()
            if lines.isEmpty { return say(Core.text("no_messages"), "") }
            return presentOnTop(TextViewController(title: Core.text("history_title"), text: lines.joined(separator: "\n")))
        // Help for here: the screen showing is the app's.
        case "help_here":
            let help = current != nil ? "help_tab" : screens.last?.isQueue == true ? "help_queue" : screens.count > 1 ? "help_list" : "help_library"
            return say(Core.text(help), "")
        // The Settings form starts from the settings as they're kept.
        case "settings_form": request["current"] = Core.currentSettings()
        default: break
        }
        // Download all sends the list's songs; the "marked songs" entries send the marked ones.
        if entry.bool("list") { request["clips"] = clips(onlyMarked: false) }
        if entry.bool("marks") { request["clips"] = clips(onlyMarked: true) }
        if entry.bool("marks_or_list") { request["clips"] = clips(onlyMarked: !(screens.last?.marked.isEmpty ?? true)) }
        perform(entry, request)
    }

    // ── Tabs ────────────────────────────────────────────────────────────

    /// A form that stays open as a tab (Create, Cover of a song...): its request goes and the form stays as it is,
    /// so another variation can be sent, until the tab is closed. What's said goes in the line at the top.
    private final class Tab: FormHost {
        weak var owner: MainViewController?
        var form: FormView!
        let label: String
        let button = UIButton(type: .system)
        var menu: TabMenu?

        init(_ described: Json, label: String, owner: MainViewController) {
            self.label = label
            self.owner = owner
            form = FormView(described, host: self)
        }

        var showing: Bool { (owner?.inFront ?? false) && owner?.current === self }
        var speaksEvents: Bool { false }
        var presenter: UIViewController { owner ?? UIViewController() }

        // A line from a tab not on screen (lyrics written while you're in the list) says which tab it's from.
        func say(_ text: String, level: String) {
            owner?.say(owner?.current === self || text.isEmpty ? text : "\(label): \(text)", level)
        }

        func sent() {}

        // A file chosen from the tab's form (Create's MIDI melody), kept in the app's own folder.
        func pick(types: [String], folder: String, done: @escaping (String) -> Void) {
            owner?.pickIntoFolder(types: types, folder: folder, done: done)
        }
    }

    /// A file being chosen from a tab's form: the folder it's kept in, and what's told its name.
    private var pickingInto: (folder: String, done: (String) -> Void)?

    fileprivate func pickIntoFolder(types: [String], folder: String, done: @escaping (String) -> Void) {
        pickingInto = (folder, done)
        presentOnTop(Picked.picker(types, for: self))
    }

    private var tabs: [Tab] = []
    /// The tab on screen; nil for the list.
    private var current: Tab?
    /// The bar's first button: the list, named after the one showing.
    private lazy var listButton: UIButton = {
        let made = UIButton(type: .system)
        self.configure(made, Core.text("library"), nil)
        return made
    }()

    private func openTab(_ described: Json) {
        // Two tabs of the same name (two Create tabs) are told apart by a number.
        let title = described.str("title")
        let same = tabs.filter { $0.form.title == title }.count
        let tab = Tab(described, label: same == 0 ? title : "\(title) \(same + 1)", owner: self)
        tab.form.addButton(Core.text("close_tab")) { [weak self, weak tab] in if let tab { self?.closeTab(tab) } }
        configure(tab.button, tab.label, tab)
        tabs.append(tab)
        content.addSubview(tab.form.view)
        pin(tab.form.view, in: content)
        tabBar.addArrangedSubview(tab.button)
        showTab(tab)
        say(described.str("said").isEmpty ? tab.label : described.str("said"), "")
    }

    private func closeTab(_ tab: Tab) {
        guard let at = tabs.firstIndex(where: { $0 === tab }) else { return }
        tab.form.close()
        tabs.remove(at: at)
        tab.form.view.removeFromSuperview()
        tab.button.removeFromSuperview()
        if current === tab {
            // The tab before it, or the list; VoiceOver goes there, off the form that's gone.
            showTab(at > 0 ? tabs[at - 1] : nil)
            focusShown()
        } else {
            showTabBar()
        }
    }

    /// Shows a tab, or the list for nil, and marks it chosen in the bar.
    private func showTab(_ tab: Tab?) {
        // The keyboard goes with the form it was typing in.
        if current !== tab { current?.form.view.endEditing(true) }
        current = tab
        table.isHidden = tab != nil || !signedIn
        table.reloadData()
        for each in tabs { each.form.view.isHidden = each !== tab || !signedIn }
        if inFront { tab?.form.shown() }
        title = tab?.form.title ?? listTitle()
        showTabBar()
        showMenus()
    }

    /// The bar at the bottom: the list's button, then one for each tab, the one on screen chosen. The buttons
    /// stay, so VoiceOver keeps its place on them. Only with tabs open.
    private func showTabBar() {
        tabScroller.isHidden = tabs.isEmpty || !signedIn
        if listButton.superview == nil { tabBar.insertArrangedSubview(listButton, at: 0) }
        let listName = screens.last?.title ?? Core.text("library")
        if listButton.title(for: .normal) != listName { listButton.setTitle(listName, for: .normal) }
        mark(listButton, chosen: current == nil)
        for tab in tabs { mark(tab.button, chosen: current === tab) }
    }

    /// After a tab is closed or left, VoiceOver moves to what's shown now: its button in the bar (which says its
    /// name), or the list when no tab is left.
    private func focusShown() {
        guard inFront else { return }
        let target: UIView = tabScroller.isHidden ? table : (current?.button ?? listButton)
        UIAccessibility.post(notification: .layoutChanged, argument: target)
    }

    private func mark(_ button: UIButton, chosen: Bool) {
        button.isSelected = chosen
        if chosen { button.accessibilityTraits.insert(.selected) } else { button.accessibilityTraits.remove(.selected) }
    }

    private func configure(_ button: UIButton, _ label: String, _ tab: Tab?) {
        button.setTitle(label, for: .normal)
        // Weakly: the button holds the action.
        button.addAction(UIAction { [weak self, weak tab, weak button] _ in
            guard let self else { return }
            self.showTab(tab)
            self.say(tab?.label ?? button?.title(for: .normal) ?? "", "")
        }, for: .touchUpInside)
        if let tab {
            button.accessibilityCustomActions = [UIAccessibilityCustomAction(name: Core.text("close_tab")) { [weak self, weak tab] _ in
                if let tab { self?.closeTab(tab) }
                return true
            }]
            // The interaction holds its menu weakly; the tab keeps it, and it goes with the tab.
            let menu = TabMenu { [weak self, weak tab] in if let tab { self?.closeTab(tab) } }
            tab.menu = menu
            button.addInteraction(UIContextMenuInteraction(delegate: menu))
        }
    }
}

/// A tab button's touch-and-hold menu: Close tab.
private final class TabMenu: NSObject, UIContextMenuInteractionDelegate {
    private let close: () -> Void

    init(_ close: @escaping () -> Void) {
        self.close = close
        super.init()
    }

    func contextMenuInteraction(_ interaction: UIContextMenuInteraction, configurationForMenuAtLocation location: CGPoint) -> UIContextMenuConfiguration? {
        UIContextMenuConfiguration(identifier: nil, previewProvider: nil) { [close] _ in
            UIMenu(children: [UIAction(title: Core.text("close_tab"), attributes: .destructive) { _ in close() }])
        }
    }
}
