import Foundation
import UIKit

/// A JSON object as Tin Pan's own code sends it.
typealias Json = [String: Any]

extension Dictionary where Key == String, Value == Any {
    func str(_ key: String) -> String { (self[key] as? String) ?? "" }
    func bool(_ key: String) -> Bool { (self[key] as? Bool) ?? false }
    func int(_ key: String) -> Int { (self[key] as? NSNumber)?.intValue ?? Int(str(key)) ?? 0 }
    func obj(_ key: String) -> Json? { self[key] as? Json }
    func list(_ key: String) -> [Json] { (self[key] as? [Json]) ?? [] }
    func has(_ key: String) -> Bool { self[key] != nil && !(self[key] is NSNull) }
}

func jsonText(_ value: Any) -> String {
    guard let data = try? JSONSerialization.data(withJSONObject: value), let text = String(data: data, encoding: .utf8) else { return "{}" }
    return text
}

func parseJson(_ text: String) -> Any? {
    guard let data = text.data(using: .utf8) else { return nil }
    return try? JSONSerialization.jsonObject(with: data)
}

/// A copy of a request, to change without changing the one it came from.
func copyJson(_ value: Json) -> Json { (parseJson(jsonText(value)) as? Json) ?? [:] }

/// Tin Pan's own code, the Rust library the desktop app is built on (crates/tinpan-mobile). Requests go to its
/// network thread and come back at once; what happened arrives later as events, on the main thread.
enum Core {
    private static var texts: Json = [:]
    /// The app's menus' entries: each a label, the request it sends, and the menu it's in (`group`).
    private(set) static var menu: [Json] = []
    private static var listeners: [(id: Int, hear: (Json) -> Void)] = []
    private static var nextListener = 0
    /// A form is in front: it says what's said, so the page under it doesn't keep it to say again later.
    static var formShowing = false
    static let defaults = UserDefaults.standard

    private static func call(_ json: String) -> String {
        guard let answer = json.withCString({ tinpan_request($0) }) else { return "{}" }
        defer { tinpan_free(answer) }
        return String(cString: answer)
    }

    private static func waitForEvents(_ ms: UInt64) -> String {
        guard let answer = tinpan_events(ms) else { return "[]" }
        defer { tinpan_free(answer) }
        return String(cString: answer)
    }

    /// What went wrong in the app's own code, for Tin Pan's log, which a problem report can include, and the iPhone's
    /// own. On its own, NSLog would take a percent sign in it (a file's address has them)
    /// for a format, and read a value that isn't there.
    static func log(_ line: String) {
        NSLog("%@", "TinPan: \(line)")
        let request: Json = ["op": "log", "line": line]
        _ = call(jsonText(request))
    }

    static func folder(_ base: FileManager.SearchPathDirectory, _ name: String) -> URL {
        let url = FileManager.default.urls(for: base, in: .userDomainMask)[0].appendingPathComponent(name, isDirectory: true)
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    /// Where songs fetched for playing are kept.
    static var songDir: URL { folder(.cachesDirectory, "songs") }

    static func start() {
        Secrets.forgetEarlierInstall()
        NotificationCenter.default.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in
            // After VoiceOver has read the screen it came back to, which would cut the line off.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
                let waiting = copyLater
                copyLater = []
                waiting.forEach { tell($0) }
            }
        }
        let support = folder(.applicationSupportDirectory, "Tin Pan")
        var start: Json = [
            "op": "start",
            "language": defaults.string(forKey: "language") ?? "",
            "system_language": Locale.current.languageCode ?? "en",
            "system": "iOS \(UIDevice.current.systemVersion)",
            "download_format": defaults.string(forKey: "download_format") ?? "mp3",
            "skipped_version": defaults.string(forKey: "skipped_version") ?? "",
            "seen_message": defaults.string(forKey: "seen_message") ?? "0",
            "log_dir": support.appendingPathComponent("logs").path,
            "song_dir": songDir.path,
            "files_dir": support.path,
            "download_dir": folder(.cachesDirectory, "downloads").path,
            "library_filters": defaults.string(forKey: libraryFilters) ?? "",
            "any_audio_key": Secrets.anyAudioKey ?? "",
        ]
        for key in extras { start[key] = defaults.bool(forKey: key) }
        keptCleanup(into: &start)
        let started = (parseJson(call(jsonText(start))) as? Json) ?? [:]
        texts = started.obj("texts") ?? [:]
        menu = started.list("menu")
        let thread = Thread {
            while true {
                // Each wait's objects go when it's done: the thread never ends to let them go.
                autoreleasepool {
                    let happened = (parseJson(waitForEvents(60_000)) as? [Json]) ?? []
                    if !happened.isEmpty { DispatchQueue.main.async { happened.forEach(tell) } }
                }
            }
        }
        thread.name = "events"
        thread.start()
    }

    /// One of the app's own texts, in the phone's language.
    static func text(_ id: String) -> String { texts.str(id).isEmpty ? id : texts.str(id) }

    /// Hears every event, on the main thread, until `unlisten`.
    @discardableResult
    static func listen(_ hear: @escaping (Json) -> Void) -> Int {
        nextListener += 1
        listeners.append((nextListener, hear))
        return nextListener
    }

    static func unlisten(_ id: Int) { listeners.removeAll { $0.id == id } }

    /// Sends a request from the main thread. It doesn't wait: the result is an event.
    static func send(_ message: Json) {
        var reply = (parseJson(call(jsonText(message))) as? Json) ?? [:]
        // A request that couldn't be sent, or one that needed no waiting.
        if reply.has("error") { reply["event"] = "failed" }
        if reply.has("event") { DispatchQueue.main.async { tell(reply) } }
    }

    /// Sends a request whose refusal the caller shows itself: why it can't be done, or nil when it was sent.
    static func ask(_ message: Json) -> String? {
        let reply = (parseJson(call(jsonText(message))) as? Json) ?? [:]
        if reply.has("error") { return reply.str("error") }
        if reply.has("event") { DispatchQueue.main.async { tell(reply) } }
        return nil
    }

    /// A song's row drawn again with the change a "row" event brought; nil when it can't be.
    static func redrawn(_ row: Json, _ change: Json) -> Json? {
        let request: Json = ["op": "row", "row": row, "change": change]
        guard let drawn = parseJson(call(jsonText(request))) as? Json, drawn.has("text") else { return nil }
        return drawn
    }

    /// Says a line from the app's own code, as if Tin Pan's network thread had: every listener hears it.
    static func say(_ text: String, level: String = "") {
        guard !text.isEmpty else { return }
        var event: Json = ["event": "say", "said": text]
        if !level.isEmpty { event["level"] = level }
        tell(event)
    }

    /// A line that only means something now (a lyric as it's sung): not kept to say later.
    static func sayNow(_ text: String) {
        guard !text.isEmpty else { return }
        tell(["event": "say", "said": text, "now_only": true])
    }

    /// An event's AnyAudio key is kept, or forgotten (""), and goes no further than here.
    private static func keepingKey(_ event: Json) -> Json {
        var rest = event
        if let key = rest.removeValue(forKey: "any_audio_key") as? String, !Secrets.keepAnyAudioKey(key) {
            rest["said"] = text("key_not_saved")
            rest["level"] = "error"
        }
        return rest
    }

    /// Links that came while the app was in the background, where an upload can end: the iPhone keeps the clipboard from
    /// it there, so they're copied, and said, once it's in front again.
    private static var copyLater: [Json] = []

    private static func tell(_ told: Json) {
        let event = keepingKey(told)
        if event.str("event") == "copy", UIApplication.shared.applicationState == .background {
            copyLater.append(event)
            return
        }
        // New sign-in cookies, or ones Suno's sign-in service changed: the newest are the ones to keep.
        if event.has("cookies"), !event.str("cookies").isEmpty { Secrets.save(event.str("cookies")) }
        if !event.str("library_filters").isEmpty { defaults.set(event.str("library_filters"), forKey: libraryFilters) }
        // New Settings, kept: the player reads its own from the same place.
        if let chosen = event.obj("settings") { keep(chosen) }
        // A finished download is kept whatever screen is open: then it's said like anything else.
        if event.str("event") == "saved" {
            DispatchQueue.global(qos: .utility).async {
                let kept = Downloads.keep(event)
                DispatchQueue.main.async {
                    tell(["event": "say", "said": kept ? event.str("said") : text("went_wrong"), "level": kept ? event.str("level") : "error"])
                }
            }
            return
        }
        // A form's answer (lyrics written, style ideas) goes to the form that asked, by its number; one closed since
        // then gets none.
        if ["fill", "choose"].contains(event.str("event")) {
            forms[event.int("form")]?(event)
            return
        }
        for listener in listeners { listener.hear(event) }
    }

    /// The open forms, each by the number its requests carry, with what hears its answers.
    private static var forms: [Int: (Json) -> Void] = [:]
    private static var lastForm = 0

    /// A form opened: the number its requests carry, so what it asked for comes back to `answered`.
    static func openForm(_ answered: @escaping (Json) -> Void) -> Int {
        lastForm += 1
        forms[lastForm] = answered
        return lastForm
    }

    /// A form closed: answers it asked for go nowhere.
    static func closeForm(_ number: Int) { forms[number] = nil }

    /// Keeps settings: ticks as ticks, anything else as text.
    static func keep(_ chosen: Json) {
        for (key, value) in chosen {
            if let flag = value as? Bool { defaults.set(flag, forKey: key) } else { defaults.set("\(value)", forKey: key) }
        }
    }

    // ── What's said ─────────────────────────────────────────────────────

    /// Messages kept for the message history, newest first, each with its time, as many as the desktop keeps; and the
    /// last one, for Repeat.
    private static var history: [String] = []
    private static let historySize = 100
    private static var lastAt = Date.distantPast
    private(set) static var last: String?

    static func remember(_ text: String) {
        guard !text.isEmpty else { return }
        // One event heard by two screens is one message.
        if text == last && Date().timeIntervalSince(lastAt) < 1 { return }
        last = text
        lastAt = Date()
        let time = DateFormatter()
        time.dateFormat = "HH:mm"
        history.insert("\(time.string(from: Date())) \(text)", at: 0)
        if history.count > historySize { history.removeLast() }
    }

    static func messages() -> [String] { history }

    /// Whether a line is spoken at the speech level in Settings, as on the desktop.
    static func spoken(_ level: String) -> Bool {
        switch defaults.string(forKey: "speech_level") ?? "Everything" {
        case "ErrorsOnly": return level == "error"
        case "AskedFor": return level != "quiet"
        default: return true
        }
    }

    /// Speaks a line through VoiceOver, or whatever screen reader is on.
    static func announce(_ text: String) {
        UIAccessibility.post(notification: .announcement, argument: text)
    }

    /// Speaks a line as a screen opens or comes back. VoiceOver says where it is first, which would cut the line
    /// short, so it waits its turn.
    static func announceAfterOpening(_ text: String) {
        guard !text.isEmpty else { return }
        let line = NSAttributedString(string: text, attributes: [.accessibilitySpeechQueueAnnouncement: true])
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { UIAccessibility.post(notification: .announcement, argument: line) }
    }

    /// The Settings as kept, for the Settings form to start from. No "outputs", as Android has: without them, the form
    /// offers no output to choose. An iPhone app can't send sound to one; Playback's Audio output opens the phone's own list.
    static func currentSettings() -> Json {
        var kept: Json = [
            "language": defaults.string(forKey: "language") ?? "",
            "live_lyrics": defaults.bool(forKey: "live_lyrics"),
            "all_lyric_lines": defaults.bool(forKey: "all_lyric_lines"),
            "autoplay": defaults.bool(forKey: "autoplay"),
            "download_format": defaults.string(forKey: "download_format") ?? "mp3",
            "speech_level": defaults.string(forKey: "speech_level") ?? "Everything",
            "playing_cue": playingCue,
            "check_updates": checksUpdates,
        ]
        for key in extras { kept[key] = defaults.bool(forKey: key) }
        keptCleanup(into: &kept)
        return kept
    }

    static var playingCue: String { defaults.string(forKey: "playing_cue") ?? "Click" }
    static var cueSays: Bool { ["Say", "ClickAndSay"].contains(playingCue) }
    static var cueClicks: Bool { ["Click", "ClickAndSay"].contains(playingCue) }
    static var checksUpdates: Bool { defaults.object(forKey: "check_updates") as? Bool ?? true }

    private static func keptCleanup(into json: inout Json) {
        for (key, value) in defaults.dictionaryRepresentation() where key.hasPrefix("cleanup_") { json[key] = value }
    }

    private static let extras = ["save_lyrics", "save_timed_lyrics", "save_details", "save_cover"]
    private static let libraryFilters = "library_filters"
}
