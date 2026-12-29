import AVFoundation
import UIKit

/// Listen for Credits: one task to rate, as the desktop's window has it. Its songs play here, on a player of their
/// own (what was playing pauses first), and the seconds each has been heard are counted. Its questions follow; one
/// asked only after a certain answer shows once that answer is given. Send rating checks it all with Tin Pan's own
/// code; Skip moves on; Cancel leaves the task for Suno to give again.
final class ListenViewController: UIViewController {
    private let task: Json
    private let texts: Json
    private let other: String
    private let minSeconds: Int
    private let status = UILabel()
    private let scroller = FieldsView()
    private let page = UIStackView()
    private var player: AVPlayer?
    private var current = -1
    private var heard: [Int]
    private var done = false
    private var opened = false
    private var inFront = false
    private var timer: Timer?
    private var listener = 0

    /// Each question's controls: what's chosen, its Other words, and the views to show or hide.
    private struct Asked {
        let key: String
        let chosen: () -> [String]
        let other: UITextField?
        let views: [UIView]
        let shownWhen: Json?
        let otherViews: [UIView]
    }

    private var asked: [Asked] = []

    init(_ task: Json) {
        self.task = task
        texts = task.obj("texts") ?? [:]
        other = task.str("other")
        minSeconds = task.int("min_seconds")
        heard = Array(repeating: 0, count: task.list("songs").count)
        super.init(nibName: nil, bundle: nil)
        title = task.str("title")
    }

    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        status.numberOfLines = 0
        status.font = .preferredFont(forTextStyle: .footnote)
        page.axis = .vertical
        page.spacing = 8
        page.translatesAutoresizingMaskIntoConstraints = false
        scroller.addSubview(page)
        NSLayoutConstraint.activate([
            page.topAnchor.constraint(equalTo: scroller.contentLayoutGuide.topAnchor, constant: 8),
            page.bottomAnchor.constraint(equalTo: scroller.contentLayoutGuide.bottomAnchor, constant: -16),
            page.leadingAnchor.constraint(equalTo: scroller.frameLayoutGuide.leadingAnchor, constant: 16),
            page.trailingAnchor.constraint(equalTo: scroller.frameLayoutGuide.trailingAnchor, constant: -16),
        ])
        let said = UIStackView(arrangedSubviews: [status])
        said.isLayoutMarginsRelativeArrangement = true
        said.layoutMargins = UIEdgeInsets(top: 4, left: 16, bottom: 4, right: 16)
        let whole = UIStackView(arrangedSubviews: [said, scroller])
        whole.axis = .vertical
        whole.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(whole)
        NSLayoutConstraint.activate([
            whole.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            whole.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor),
            whole.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            whole.trailingAnchor.constraint(equalTo: view.trailingAnchor),
        ])
        page.addArrangedSubview(label(task.str("intro")))
        for (i, song) in task.list("songs").enumerated() {
            page.addArrangedSubview(button(song.str("label")) { [weak self] in self?.playOrPause(i) })
        }
        for question in task.list("questions") { add(question) }
        page.addArrangedSubview(button(texts.str("send")) { [weak self] in self?.send() })
        page.addArrangedSubview(button(texts.str("skip")) { [weak self] in self?.skip() })
        navigationItem.leftBarButtonItem = UIBarButtonItem(title: Core.text("cancel"), style: .plain, target: self, action: #selector(leave))
        updateShown()
        // What was playing waits, so the songs to rate can be heard.
        Playback.rating = true
        listener = Core.listen { [weak self] event in
            guard let self, self.inFront else { return }
            switch event.str("event") {
            case "say": self.say(event.str("said"), level: event.str("level"))
            case "failed": self.say(event.str("error"), level: "error")
            default: break
            }
        }
        // In the common mode, so it counts while the page is being scrolled too.
        let ticking = Timer(timeInterval: 1, repeats: true) { [weak self] _ in self?.tick() }
        RunLoop.main.add(ticking, forMode: .common)
        timer = ticking
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        inFront = true
        Core.formShowing = true
        // "Rating sent.", for the one before: this screen is in front when it's said. Once, not again each time a
        // page over this one closes.
        guard !opened else { return }
        opened = true
        let said = task.str("said")
        Core.remember(said)
        guard Core.spoken("") else { return }
        status.text = said
        Core.announceAfterOpening(said)
    }

    override func viewWillDisappear(_ animated: Bool) {
        inFront = false
        Core.formShowing = false
        super.viewWillDisappear(animated)
    }

    private func label(_ text: String) -> UILabel {
        let made = UILabel()
        made.text = text
        made.numberOfLines = 0
        made.font = .preferredFont(forTextStyle: .body)
        return made
    }

    private func button(_ title: String, _ action: @escaping () -> Void) -> UIButton {
        let made = UIButton(type: .system)
        made.setTitle(title, for: .normal)
        made.titleLabel?.numberOfLines = 0
        made.contentHorizontalAlignment = .leading
        made.addAction(UIAction { _ in action() }, for: .touchUpInside)
        return made
    }

    // ── The songs ───────────────────────────────────────────────────────

    private func playOrPause(_ i: Int) {
        if i == current, let player {
            if player.rate > 0 {
                player.pause()
                say(Core.text("paused"), level: "")
            } else {
                // One heard to the end starts over.
                let length = player.currentItem?.duration.seconds.nanToZero ?? 0
                if length > 0 && player.currentTime().seconds.nanToZero >= length - 0.5 { player.seek(to: .zero) }
                player.play()
                say(Core.text("playing"), level: "")
            }
            return
        }
        player?.pause()
        let path = task.list("songs")[i].str("path")
        guard FileManager.default.fileExists(atPath: path) else {
            player = nil
            current = -1
            return say(Core.text("didnt_play"), level: "error")
        }
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .default)
        try? AVAudioSession.sharedInstance().setActive(true)
        let made = AVPlayer(url: URL(fileURLWithPath: path))
        made.play()
        player = made
        current = i
    }

    /// Each second a song plays counts; once it's been heard long enough, that's said once.
    private func tick() {
        guard let player, current >= 0 else { return }
        if player.currentItem?.status == .failed {
            self.player = nil
            current = -1
            return say(Core.text("didnt_play"), level: "error")
        }
        guard player.rate > 0 else { return }
        heard[current] += 1
        if heard[current] == minSeconds {
            say(texts.str("heard").replacingOccurrences(of: "{0}", with: task.list("songs")[current].str("letter")), level: "")
        }
    }

    private func listened() -> Json {
        var all: Json = [:]
        for (i, song) in task.list("songs").enumerated() { all[song.str("key")] = heard[i] }
        return all
    }

    // ── The questions ───────────────────────────────────────────────────

    private func add(_ question: Json) {
        var views: [UIView] = []
        let heading = label(question.str("label"))
        heading.font = .preferredFont(forTextStyle: .headline)
        heading.accessibilityTraits.insert(.header)
        page.addArrangedSubview(heading)
        views.append(heading)
        let choices = question.list("choices")
        let labels = choices.map { $0.str("label") }
        let values = choices.map { $0.str("value") }
        let allowOther = question.bool("allow_other")
        let otherChoice = allowOther ? [texts.str("other")] : []
        let otherValue = other
        let chosen: () -> [String]
        switch question.str("kind") {
        case "one":
            let items = [texts.str("not_answered")] + labels + otherChoice
            var at = 0
            let picker = UIButton(type: .system)
            picker.contentHorizontalAlignment = .leading
            // Weakly: the button holds the action that holds this.
            let show = { [weak picker] in
                guard let picker else { return }
                picker.setTitle(items[at], for: .normal)
                picker.accessibilityLabel = question.str("label")
                picker.accessibilityValue = items[at]
            }
            show()
            picker.addAction(UIAction { [weak self, weak picker] _ in
                let sheet = UIAlertController(title: question.str("label"), message: nil, preferredStyle: .actionSheet)
                for (i, item) in items.enumerated() {
                    sheet.addAction(UIAlertAction(title: item, style: .default) { _ in
                        at = i
                        show()
                        self?.updateShown()
                    })
                }
                sheet.addAction(UIAlertAction(title: Core.text("cancel"), style: .cancel))
                sheet.popoverPresentationController?.sourceView = picker
                self?.present(sheet, animated: true)
            }, for: .touchUpInside)
            page.addArrangedSubview(picker)
            views.append(picker)
            chosen = { at == 0 ? [] : at <= values.count ? [values[at - 1]] : [otherValue] }
        case "many":
            var boxes: [UISwitch] = []
            for item in labels + otherChoice {
                let box = UISwitch()
                box.accessibilityLabel = item
                box.addAction(UIAction { [weak self] _ in self?.updateShown() }, for: .valueChanged)
                let row = UIStackView(arrangedSubviews: [label(item), box])
                row.spacing = 8
                row.alignment = .center
                row.arrangedSubviews[0].isAccessibilityElement = false
                page.addArrangedSubview(row)
                views.append(row)
                boxes.append(box)
            }
            chosen = { boxes.enumerated().compactMap { i, box in box.isOn ? (i < values.count ? values[i] : otherValue) : nil } }
        default:
            let words = UITextView()
            words.font = .preferredFont(forTextStyle: .body)
            words.inputAccessoryView = scroller.keyboardBar
            words.accessibilityLabel = question.str("label")
            words.layer.borderWidth = 1
            words.layer.borderColor = UIColor.separator.cgColor
            words.heightAnchor.constraint(greaterThanOrEqualToConstant: 72).isActive = true
            words.isScrollEnabled = false
            page.addArrangedSubview(words)
            views.append(words)
            chosen = {
                let typed = words.text.trimmingCharacters(in: .whitespacesAndNewlines)
                return typed.isEmpty ? [] : [typed]
            }
        }
        // The words for Other: there only once Other is chosen (a typed answer has no Other).
        var otherViews: [UIView] = []
        var otherBox: UITextField?
        if allowOther && question.str("kind") != "text" {
            let box = UITextField()
            box.borderStyle = .roundedRect
            box.inputAccessoryView = scroller.keyboardBar
            box.accessibilityLabel = question.str("other_label")
            let named = label(question.str("other_label"))
            page.addArrangedSubview(named)
            page.addArrangedSubview(box)
            otherViews = [named, box]
            otherBox = box
        }
        asked.append(Asked(key: question.str("key"), chosen: chosen, other: otherBox, views: views, shownWhen: question.obj("shown_when"), otherViews: otherViews))
    }

    /// A question asked only after a certain answer to another is shown once that answer is given.
    private func isShown(_ question: Asked, _ answers: [String: [String]]) -> Bool {
        guard let wanted = question.shownWhen, let values = wanted["values"] as? [String] else { return true }
        let given = answers[wanted.str("key")] ?? []
        return values.contains { given.contains($0) }
    }

    private func answers() -> [String: [String]] {
        Dictionary(asked.map { ($0.key, $0.chosen()) }, uniquingKeysWith: { first, _ in first })
    }

    private func updateShown() {
        let all = answers()
        for question in asked {
            let shown = isShown(question, all)
            question.views.forEach { $0.isHidden = !shown }
            // The words for Other are asked only with Other chosen.
            let otherShown = shown && (all[question.key] ?? []).contains(other)
            question.otherViews.forEach { $0.isHidden = !otherShown }
        }
    }

    // ── Sending ─────────────────────────────────────────────────────────

    private func send() {
        let all = answers()
        var values: Json = [:]
        var others: Json = [:]
        // Every question's answer: Tin Pan's own code decides which were asked, as on the desktop.
        for question in asked {
            values[question.key] = all[question.key] ?? []
            if let typed = question.other?.text?.trimmingCharacters(in: .whitespaces), !typed.isEmpty { others[question.key] = typed }
        }
        finish(with: ["op": "listen_send", "values": values, "others": others, "listened": listened()])
    }

    private func skip() { finish(with: ["op": "listen_skip", "listened": listened()]) }

    /// The rating or the skip: the screen closes once Tin Pan takes it, and says why when it doesn't.
    private func finish(with request: Json) {
        guard !done else { return }
        // What's said about it comes after the screen has gone: the screen under it says it.
        inFront = false
        Core.formShowing = false
        if let refused = Core.ask(request) {
            inFront = true
            Core.formShowing = true
            return say(refused, level: "error")
        }
        done = true
        close()
    }

    /// Left without sending or skipping: Suno gives the task to someone else, or again later.
    /// VoiceOver's escape (a two-finger scrub) is Cancel; with the keyboard up it only puts that away.
    override func accessibilityPerformEscape() -> Bool {
        if view.typing { view.endEditing(true) } else { leave() }
        return true
    }

    @objc private func leave() {
        if !done { Core.send(["op": "listen_release"]) }
        done = true
        close()
    }

    private func close() {
        timer?.invalidate()
        player?.pause()
        player = nil
        Playback.rating = false
        Core.unlisten(listener)
        closePage()
    }

    /// Says one line, at the speech level Settings allows for it.
    private func say(_ text: String, level: String) {
        guard !text.isEmpty else { return }
        Core.remember(text)
        guard Core.spoken(level) else { return }
        status.text = text
        Core.announce(text)
    }
}
