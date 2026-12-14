import UIKit
import UniformTypeIdentifiers

/// A form on a page of its own (Settings, Report a problem, Upload...): it closes once its request is taken, and
/// says why when it isn't. Cancel closes it without sending. Create and the forms made from a song open as tabs of
/// the main screen instead.
final class FormViewController: UIViewController, FormHost, UIDocumentPickerDelegate {
    private let described: Json
    private var form: FormView!
    private let status = UILabel()
    private var inFront = false
    private var saidMeanwhile: String?
    private var picking: (folder: String, done: (String) -> Void)?

    init(_ form: Json) {
        described = form
        super.init(nibName: nil, bundle: nil)
        title = form.str("title")
    }

    required init?(coder: NSCoder) { nil }

    var showing: Bool { inFront }
    var speaksEvents: Bool { true }
    var presenter: UIViewController { self }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        form = FormView(described, host: self)
        status.numberOfLines = 0
        status.font = .preferredFont(forTextStyle: .footnote)
        let page = UIStackView(arrangedSubviews: [status, form.view])
        page.axis = .vertical
        page.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(page)
        NSLayoutConstraint.activate([
            page.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            page.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor),
            page.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            page.trailingAnchor.constraint(equalTo: view.trailingAnchor),
        ])
        navigationItem.leftBarButtonItem = UIBarButtonItem(title: Core.text("cancel"), style: .plain, target: self, action: #selector(cancel))
        // What opening it did (Reuse prompt filled it), said once it's in front.
        say(described.str("said"), level: "")
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        inFront = true
        Core.formShowing = true
        if let line = saidMeanwhile {
            saidMeanwhile = nil
            say(line, level: "")
        }
        form.shown()
    }

    override func viewWillDisappear(_ animated: Bool) {
        inFront = false
        Core.formShowing = false
        super.viewWillDisappear(animated)
    }

    @objc private func cancel() { close() }

    /// VoiceOver's escape (a two-finger scrub) is Cancel.
    override func accessibilityPerformEscape() -> Bool {
        cancel()
        return true
    }

    private func close() {
        form.close()
        dismiss(animated: true)
    }

    // What's said about it ("Sending to Suno.") comes after the form has gone: the screen under it says it.
    func sending(_ going: Bool) {
        inFront = !going
        Core.formShowing = !going
    }

    func sent() { close() }

    /// Says one line, at the speech level Settings allows for it.
    func say(_ text: String, level: String) {
        guard !text.isEmpty else { return }
        Core.remember(text)
        guard Core.spoken(level) else { return }
        guard inFront else {
            saidMeanwhile = text
            return
        }
        status.text = text
        Core.announce(text)
    }

    func pick(types: [String], folder: String, done: @escaping (String) -> Void) {
        picking = (folder, done)
        let kinds = types.compactMap { UTType(mimeType: $0) }
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: kinds.isEmpty ? [.audio] : kinds, asCopy: true)
        picker.delegate = self
        present(picker, animated: true)
    }

    /// The chosen file, kept in the app's own folder under its own name, which goes in the form.
    func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        guard let (folder, done) = picking, let chosen = urls.first else { return }
        picking = nil
        let dir = Core.folder(.applicationSupportDirectory, "Tin Pan").appendingPathComponent(folder, isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let name = chosen.lastPathComponent
        let kept = dir.appendingPathComponent(name)
        do {
            if FileManager.default.fileExists(atPath: kept.path) { try FileManager.default.removeItem(at: kept) }
            try FileManager.default.copyItem(at: chosen, to: kept)
            done(name)
        } catch {
            say(Core.text("went_wrong"), level: "error")
        }
    }
}
