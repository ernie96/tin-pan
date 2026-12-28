import AVKit
import UIKit
import UniformTypeIdentifiers

extension UIViewController {
    /// Closes this page. One open over it (a question that came meanwhile) is waited for: `dismiss` would close that
    /// one instead, and leave this page on screen.
    func closePage() {
        let page = navigationController ?? self
        guard page.presentedViewController == nil else {
            return DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { [weak self] in self?.closePage() }
        }
        page.presentingViewController?.dismiss(animated: true)
    }
}

/// Where the sound goes: the iPhone's own button for it, which opens the list Control Center has.
final class OutputViewController: UIViewController {
    override func viewDidLoad() {
        super.viewDidLoad()
        title = Core.text("output_title")
        view.backgroundColor = .systemBackground
        let picker = AVRoutePickerView()
        picker.accessibilityLabel = Core.text("output_title")
        picker.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(picker)
        NSLayoutConstraint.activate([
            picker.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            picker.centerYAnchor.constraint(equalTo: view.centerYAnchor),
            picker.widthAnchor.constraint(equalToConstant: 88),
            picker.heightAnchor.constraint(equalToConstant: 88),
        ])
        navigationItem.rightBarButtonItem = UIBarButtonItem(systemItem: .done, primaryAction: UIAction { [weak self] _ in self?.closePage() })
    }

    override func accessibilityPerformEscape() -> Bool {
        closePage()
        return true
    }
}

extension UIView {
    /// Whether one of the fields in it has the keyboard.
    var typing: Bool { isFirstResponder || subviews.contains(where: \.typing) }
}

/// A page of fields. What the keyboard covers can still be scrolled to, and Done above it puts it away: a number pad
/// and a box of several lines have no key for that.
final class FieldsView: UIScrollView {
    lazy var keyboardBar: UIToolbar = {
        let bar = UIToolbar(frame: CGRect(x: 0, y: 0, width: 320, height: 44))
        let done = UIBarButtonItem(systemItem: .done, primaryAction: UIAction { [weak self] _ in self?.endEditing(true) })
        bar.items = [UIBarButtonItem(systemItem: .flexibleSpace), done]
        return bar
    }()

    override init(frame: CGRect) {
        super.init(frame: frame)
        keyboardDismissMode = .interactive
        NotificationCenter.default.addObserver(self, selector: #selector(keyboardMoved(_:)), name: UIResponder.keyboardWillChangeFrameNotification, object: nil)
    }

    required init?(coder: NSCoder) { nil }

    @objc private func keyboardMoved(_ note: Notification) {
        guard let window, let place = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else { return }
        let keyboard = convert(place, from: window.screen.coordinateSpace)
        let covered = max(0, bounds.maxY - keyboard.minY)
        contentInset.bottom = covered
        verticalScrollIndicatorInsets.bottom = covered
    }
}

/// Files chosen on the phone, for a request or a form.
enum Picked {
    /// The iPhone's file picker, for files of these types; with none, for any file.
    static func picker(_ types: [String], for delegate: UIDocumentPickerDelegate) -> UIDocumentPickerViewController {
        let kinds = types.compactMap(kind)
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: kinds.isEmpty ? [.item] : kinds, asCopy: true)
        picker.delegate = delegate
        return picker
    }

    /// The iPhone's own name for a type. It has none for "every kind of sound", and makes one up that no file has.
    private static func kind(_ mime: String) -> UTType? {
        switch mime {
        case "audio/*": return .audio
        case "audio/midi": return .midi
        case "image/*": return .image
        default: return UTType(mimeType: mime)
        }
    }

    /// Keeps a chosen file in the app's own `folder`, under its own name. That name, or nil when it couldn't be kept.
    static func keep(_ chosen: URL, in folder: String) -> String? {
        let dir = Core.folder(.applicationSupportDirectory, "Tin Pan").appendingPathComponent(folder, isDirectory: true)
        let name = chosen.lastPathComponent
        return move(chosen, to: dir.appendingPathComponent(name)) ? name : nil
    }

    /// Puts a chosen file where Tin Pan's own code reads it, under a name of its own, so one still being sent isn't
    /// written over.
    static func toSend(_ chosen: URL) -> URL? {
        let to = sending.appendingPathComponent("picked-\(Int(Date().timeIntervalSince1970 * 1000)).\(chosen.pathExtension.lowercased())")
        return move(chosen, to: to) ? to : nil
    }

    private static var sending: URL { FileManager.default.temporaryDirectory.appendingPathComponent("picked", isDirectory: true) }

    /// As the app starts, nothing is being sent: the files sent before can go.
    static func clearSent() { try? FileManager.default.removeItem(at: sending) }

    /// The picker's copy of the file, moved: it isn't needed a second time.
    private static func move(_ chosen: URL, to place: URL) -> Bool {
        let files = FileManager.default
        do {
            try files.createDirectory(at: place.deletingLastPathComponent(), withIntermediateDirectories: true)
            if files.fileExists(atPath: place.path) { try files.removeItem(at: place) }
            try files.copyItem(at: chosen, to: place)
        } catch {
            Core.log("the chosen file wasn't copied: \(error)")
            return false
        }
        try? files.removeItem(at: chosen)
        return true
    }
}
