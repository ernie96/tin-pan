import UIKit

/// A page of text (lyrics, details, help, the message about Tin Pan), to read line by line.
final class TextViewController: UIViewController {
    private let text: String

    init(title: String, text: String) {
        self.text = text
        super.init(nibName: nil, bundle: nil)
        self.title = title
    }

    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        let page = UITextView()
        page.text = text
        page.isEditable = false
        page.font = .preferredFont(forTextStyle: .body)
        page.adjustsFontForContentSizeCategory = true
        page.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(page)
        NSLayoutConstraint.activate([
            page.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            page.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor),
            page.leadingAnchor.constraint(equalTo: view.layoutMarginsGuide.leadingAnchor),
            page.trailingAnchor.constraint(equalTo: view.layoutMarginsGuide.trailingAnchor),
        ])
        navigationItem.rightBarButtonItem = UIBarButtonItem(title: Core.text("close"), style: .done, target: self, action: #selector(close))
    }

    @objc private func close() { dismiss(animated: true) }

    /// VoiceOver's escape (a two-finger scrub) closes the page.
    override func accessibilityPerformEscape() -> Bool {
        close()
        return true
    }
}
