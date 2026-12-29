import UIKit

/// What shows a form: a page of its own (Settings, reports), or a tab of the main screen (Create, a cover).
protocol FormHost: AnyObject {
    /// Says a line at a speech level: "quiet" news, an "error", or asked for ("").
    func say(_ text: String, level: String)
    /// Whether the form is what's on screen now, so a list to choose from can open over it.
    var showing: Bool { get }
    /// Whether the form says the lines Tin Pan's network thread reports, or its host does already.
    var speaksEvents: Bool { get }
    /// What dialogs open over.
    var presenter: UIViewController { get }
    /// The form's own request is about to go (true), or came back refused (false).
    func sending(_ going: Bool)
    /// The form's own request was taken.
    func sent()
    /// A file to choose, of `types`, kept in the app's own `folder`: `done` gets its name there.
    func pick(types: [String], folder: String, done: @escaping (String) -> Void)
}

extension FormHost {
    func sending(_ going: Bool) {}
}

/// A form Tin Pan's own code describes (Create a song, Cover, Settings...): headings, fields and buttons, in its
/// order. A button sends its request with every field's value. A `stay` button (Style boost, Write lyrics...)
/// leaves the form as it is: what comes back fills its boxes (`fill`) or offers lines to pick from (`choose`).
final class FormView: NSObject, UITextFieldDelegate {
    private weak var host: FormHost?
    let title: String
    let view = FieldsView()
    private let fields = UIStackView()
    /// Each field's value as it is now, by the field's id.
    private var values: [(id: String, value: () -> Any)] = []
    private var boxes: [String: UISwitch] = [:]
    private var editors: [String: UITextField] = [:]
    private var notes: [String: UITextView] = [:]
    private var readOnly: Set<UITextField> = []
    private var chooseLater: Json?
    private var listener = 0
    /// This form's number, which its requests carry, so what they asked for comes back here.
    private var number = 0
    private var sentAt = Date.distantPast

    init(_ form: Json, host: FormHost) {
        self.host = host
        title = form.str("title")
        super.init()
        fields.axis = .vertical
        fields.spacing = 8
        fields.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(fields)
        NSLayoutConstraint.activate([
            fields.topAnchor.constraint(equalTo: view.contentLayoutGuide.topAnchor, constant: 8),
            fields.bottomAnchor.constraint(equalTo: view.contentLayoutGuide.bottomAnchor, constant: -16),
            fields.leadingAnchor.constraint(equalTo: view.frameLayoutGuide.leadingAnchor, constant: 16),
            fields.trailingAnchor.constraint(equalTo: view.frameLayoutGuide.trailingAnchor, constant: -16),
        ])
        if !form.str("intro").isEmpty { fields.addArrangedSubview(label(form.str("intro"))) }
        for field in form.list("fields") { add(field) }
        listener = Core.listen { [weak self] event in self?.heard(event) }
        number = Core.openForm { [weak self] event in self?.answered(event) }
    }

    private func heard(_ event: Json) {
        guard let host else { return }
        switch event.str("event") {
        case "failed": if host.speaksEvents { host.say(event.str("error"), level: "error") }
        case "sign_in_failed", "song_failed": if host.speaksEvents { host.say(event.str("error"), level: "error") }
        // Playing is said by the screen under the form, which knows what it asked to play.
        case "song": break
        default: if host.speaksEvents && host.showing { host.say(event.str("said"), level: event.str("level")) }
        }
    }

    /// A button of the host's own after the form's (Close tab).
    func addButton(_ title: String, action: @escaping () -> Void) {
        fields.addArrangedSubview(button(title, action))
    }

    /// The form is on screen again: a list that came meanwhile opens.
    func shown() {
        if let later = chooseLater {
            chooseLater = nil
            choose(later)
        }
    }

    /// The form is gone for good.
    func close() {
        Core.unlisten(listener)
        Core.closeForm(number)
    }

    private func label(_ text: String) -> UILabel {
        let made = UILabel()
        made.text = text
        made.numberOfLines = 0
        made.font = .preferredFont(forTextStyle: .body)
        made.adjustsFontForContentSizeCategory = true
        return made
    }

    private func button(_ title: String, _ action: @escaping () -> Void) -> UIButton {
        let made = UIButton(type: .system)
        made.setTitle(title, for: .normal)
        made.titleLabel?.font = .preferredFont(forTextStyle: .body)
        made.titleLabel?.numberOfLines = 0
        made.contentHorizontalAlignment = .leading
        made.addAction(UIAction { _ in action() }, for: .touchUpInside)
        return made
    }

    private func add(_ field: Json) {
        let name = field.str("label")
        let id = field.str("id")
        switch field.str("kind") {
        case "heading":
            let heading = label(name)
            heading.font = .preferredFont(forTextStyle: .title3)
            heading.accessibilityTraits.insert(.header)
            fields.addArrangedSubview(heading)
        case "note":
            fields.addArrangedSubview(label(name))
        case "button":
            let made = button(name) { [weak self] in self?.pressed(field) }
            // The form's own button (Create, Save) is filled in; the others only change what's in the form.
            if field.obj("pick") == nil && !field.bool("stay") {
                var look = UIButton.Configuration.filled()
                look.title = name
                look.buttonSize = .large
                made.configuration = look
                made.contentHorizontalAlignment = .center
            }
            fields.addArrangedSubview(made)
        case "check":
            let box = UISwitch()
            box.isOn = field.bool("value")
            box.accessibilityLabel = name
            let row = UIStackView(arrangedSubviews: [label(name), box])
            row.spacing = 8
            row.alignment = .center
            // VoiceOver reads the switch with its name; the line beside it is the same words.
            row.arrangedSubviews[0].isAccessibilityElement = false
            fields.addArrangedSubview(row)
            if let ask = field.obj("ask") { asksFirst(box, ask) }
            boxes[id] = box
            values.append((id, { box.isOn }))
        case "choice":
            let choices = (field["choices"] as? [String]) ?? []
            var chosen = min(max(field.int("value"), 0), max(choices.count - 1, 0))
            let picker = UIButton(type: .system)
            picker.contentHorizontalAlignment = .leading
            picker.titleLabel?.numberOfLines = 0
            // Weakly: the button holds the action that holds this.
            let show = { [weak picker] in
                guard let picker else { return }
                picker.setTitle("\(name): \(choices.isEmpty ? "" : choices[chosen])", for: .normal)
                picker.accessibilityLabel = name
                picker.accessibilityValue = choices.isEmpty ? "" : choices[chosen]
            }
            show()
            picker.addAction(UIAction { [weak self, weak picker] _ in
                guard let presenter = self?.host?.presenter else { return }
                let sheet = UIAlertController(title: name, message: nil, preferredStyle: .actionSheet)
                for (i, choice) in choices.enumerated() {
                    sheet.addAction(UIAlertAction(title: i == chosen ? "\(choice), \(Core.text("chosen"))" : choice, style: .default) { _ in
                        chosen = i
                        show()
                    })
                }
                sheet.addAction(UIAlertAction(title: Core.text("cancel"), style: .cancel))
                sheet.popoverPresentationController?.sourceView = picker
                presenter.present(sheet, animated: true)
            }, for: .touchUpInside)
            fields.addArrangedSubview(picker)
            values.append((id, { chosen }))
        case "lines":
            fields.addArrangedSubview(label(name))
            let editor = UITextView()
            editor.text = field.str("value")
            editor.font = .preferredFont(forTextStyle: .body)
            editor.accessibilityLabel = name
            editor.isEditable = !field.bool("read_only")
            if editor.isEditable { editor.inputAccessoryView = view.keyboardBar }
            editor.layer.borderWidth = 1
            editor.layer.borderColor = UIColor.separator.cgColor
            editor.heightAnchor.constraint(greaterThanOrEqualToConstant: 96).isActive = true
            editor.isScrollEnabled = false
            fields.addArrangedSubview(editor)
            notes[id] = editor
            values.append((id, { editor.text ?? "" }))
        default:
            fields.addArrangedSubview(label(name))
            let editor = UITextField()
            editor.text = field.str("value")
            editor.borderStyle = .roundedRect
            editor.accessibilityLabel = name
            editor.font = .preferredFont(forTextStyle: .body)
            editor.delegate = self
            editor.inputAccessoryView = view.keyboardBar
            if field.str("kind") == "key" { takesKey(editor) }
            if field.str("kind") == "number" { editor.keyboardType = field.bool("signed") ? .numbersAndPunctuation : .numberPad }
            if field.bool("read_only") { readOnly.insert(editor) }
            // A number typed where Suno can choose it instead means Suno isn't to choose, as on the desktop.
            if let sunoChooses = boxes["suno_\(id)"] {
                editor.addAction(UIAction { _ in sunoChooses.isOn = false }, for: .editingChanged)
            }
            fields.addArrangedSubview(editor)
            editors[id] = editor
            values.append((id, { editor.text ?? "" }))
        }
    }

    /// A box that's asked about before it changes to `to` (taking the AI generated tag off, spending credits): it goes
    /// back to what it was until the answer is yes. Changed the other way, nothing is asked.
    private func asksFirst(_ box: UISwitch, _ ask: Json) {
        let to = ask.bool("to")
        box.addAction(UIAction { [weak self, weak box] _ in
            guard let box, box.isOn == to else { return }
            box.setOn(!to, animated: false)
            let dialog = UIAlertController(title: ask.str("title"), message: ask.str("text"), preferredStyle: .alert)
            dialog.addAction(UIAlertAction(title: Core.text("cancel"), style: .cancel))
            dialog.addAction(UIAlertAction(title: ask.str("ok"), style: .default) { _ in
                box.setOn(to, animated: false)
                // VoiceOver may have read the box as it was already, when the question closed.
                UIAccessibility.post(notification: .layoutChanged, argument: box)
            })
            self?.host?.presenter.present(dialog, animated: true)
        }, for: .valueChanged)
    }

    /// A box for an API key: shown as it's pasted, but not corrected or suggested by the keyboard.
    private func takesKey(_ editor: UITextField) {
        editor.autocapitalizationType = .none
        editor.autocorrectionType = .no
        editor.spellCheckingType = .no
        editor.smartDashesType = .no
        editor.smartQuotesType = .no
    }

    /// Filled by Tin Pan, not typed (a reference song's name): it can still be read.
    func textField(_ textField: UITextField, shouldChangeCharactersIn range: NSRange, replacementString string: String) -> Bool {
        !readOnly.contains(textField)
    }

    /// Return puts the keyboard away.
    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
        textField.resignFirstResponder()
        return true
    }

    private func filled(_ request: Json) -> Json {
        var all: Json = [:]
        for (id, value) in values { all[id] = value() }
        var sent = copyJson(request)
        sent["values"] = all
        sent["form"] = number
        return sent
    }

    private func pressed(_ field: Json) {
        // A file chosen on the phone goes in one of the form's boxes, by its name (a reference song).
        if let pick = field.obj("pick") {
            host?.pick(types: [pick.str("mime")], folder: pick.str("folder")) { [weak self] name in
                self?.editors[pick.str("field")]?.text = name
                let said = pick.str("said").replacingOccurrences(of: "{0}", with: (name as NSString).deletingPathExtension)
                self?.host?.say(said.isEmpty ? name : said, level: "")
            }
            return
        }
        let request = field.obj("request") ?? [:]
        if field.bool("stay") { perform(field, request) } else { send(request) }
    }

    /// The form's own request; the host decides what follows once it's taken. A double tap sends it once.
    private func send(_ request: Json) {
        guard let host, Date().timeIntervalSince(sentAt) > 1.5 else { return }
        sentAt = Date()
        host.sending(true)
        if let refused = Core.ask(filled(request)) {
            sentAt = .distantPast
            host.sending(false)
            host.say(refused, level: "error")
        } else {
            host.sent()
        }
    }

    /// A request that leaves the form as it is: after the line it needs has been typed (`ask`), or after a yes
    /// (`confirm`). A line picked from a `choose` that holds a `fill` fills the form instead.
    private func perform(_ wanted: Json, _ request: Json?) {
        if let fill = wanted.obj("fill") { return self.fill(fill) }
        guard let request, let presenter = host?.presenter else { return }
        let go: (Json) -> Void = { [weak self] sent in
            guard let self else { return }
            if let refused = Core.ask(self.filled(sent)) { self.host?.say(refused, level: "error") }
        }
        if let ask = wanted.obj("ask") {
            let dialog = UIAlertController(title: ask.str("title"), message: nil, preferredStyle: .alert)
            dialog.addTextField { line in
                line.accessibilityLabel = ask.str("title")
                if ask.str("kind") == "key" { self.takesKey(line) }
                // Starting as one of the form's boxes (a new draft's name is the Title), or as a given text.
                let from = ask.str("from")
                line.text = from.isEmpty ? ask.str("value") : self.editors[from]?.text?.trimmingCharacters(in: .whitespaces)
            }
            dialog.addAction(UIAlertAction(title: Core.text("cancel"), style: .cancel))
            dialog.addAction(UIAlertAction(title: ask.str("ok"), style: .default) { _ in
                var sent = copyJson(request)
                sent[ask.str("field")] = dialog.textFields?.first?.text ?? ""
                go(sent)
            })
            presenter.present(dialog, animated: true)
        } else if let confirm = wanted.obj("confirm") {
            let dialog = UIAlertController(title: nil, message: confirm.str("text"), preferredStyle: .alert)
            dialog.addAction(UIAlertAction(title: Core.text("cancel"), style: .cancel))
            dialog.addAction(UIAlertAction(title: confirm.str("ok"), style: .default) { _ in go(request) })
            presenter.present(dialog, animated: true)
        } else {
            go(request)
        }
    }

    private func answered(_ event: Json) {
        if event.str("event") == "fill" {
            fill(event)
        } else if host?.showing == true {
            choose(event)
        } else {
            chooseLater = event
        }
    }

    /// Boxes Tin Pan filled in: `fields` always, `if_empty` only where the box is empty.
    private func fill(_ event: Json) {
        var filled = false
        for (id, value) in event.obj("fields") ?? [:] {
            if let editor = editors[id] { editor.text = "\(value)"; filled = true }
            if let note = notes[id] { note.text = "\(value)"; filled = true }
            if let box = boxes[id], let on = value as? Bool { box.isOn = on; filled = true }
        }
        for (id, value) in event.obj("if_empty") ?? [:] {
            if let editor = editors[id], (editor.text ?? "").trimmingCharacters(in: .whitespaces).isEmpty { editor.text = "\(value)" }
            if let note = notes[id], note.text.trimmingCharacters(in: .whitespaces).isEmpty { note.text = "\(value)" }
        }
        // Said only when it went in: a form without that box has nothing to say.
        if filled { host?.say(event.str("said"), level: "") }
    }

    /// Lines to pick one of: Style ideas, lyrics drafts and what to do with one.
    private func choose(_ event: Json) {
        guard let presenter = host?.presenter else { return }
        // A question or another list is open: this one waits for it, as the iPhone would drop it.
        guard presenter.presentedViewController == nil else {
            return DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in self?.answered(event) }
        }
        let picks = event.list("choices")
        let sheet = UIAlertController(title: event.str("title"), message: nil, preferredStyle: .actionSheet)
        for pick in picks {
            sheet.addAction(UIAlertAction(title: pick.str("label"), style: .default) { [weak self] _ in self?.perform(pick, pick.obj("request")) })
        }
        sheet.addAction(UIAlertAction(title: Core.text("cancel"), style: .cancel))
        sheet.popoverPresentationController?.sourceView = view
        presenter.present(sheet, animated: true)
    }
}
