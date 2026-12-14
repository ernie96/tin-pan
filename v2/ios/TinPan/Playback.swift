import AVFoundation
import MediaPlayer
import UIKit

/// What's playing. It lives as long as the app, so songs go on one after another with the app in the background
/// or the screen locked; the lock screen, Control Center and a headset's buttons work too.
///
/// As on the desktop: songs queued in Up next play after the current one, before the list it came from carries
/// on; the song and where it was are kept for Resume; and the song's timed lyrics can be read as they're sung.
enum Playback {
    static let seekSeconds = 10.0
    private static let songFilesKept = 4
    /// Near the end, Resume starts the song over instead of at its last seconds.
    private static let startOverWithin = 15.0
    /// Speech takes a moment to start, so lines are said this much early.
    private static let lyricsLead = 0.15

    private static var player: AVPlayer?
    private static var endObserver: NSObjectProtocol?
    private static var failObserver: NSObjectProtocol?
    private static var timer: Timer?

    /// The song being fetched to play, the list it was asked for from, and whether it's from Up next.
    private static var wanted: Row?
    private static var wantedFrom: Screen?
    private static var wantedQueued = false

    /// The song playing, and the list it's playing from: the next and the previous song are that list's.
    private(set) static var playing: String? {
        didSet { if oldValue != playing { playingChanged?() } }
    }
    /// The main screen's list, shown again when the playing song changes: it can say "playing" after it.
    static var playingChanged: (() -> Void)?
    private static var playingRow: Row?
    private static var playingTitle = ""
    private static var from: Screen?
    /// The last song played from that list: after Up next's songs, the list goes on from it.
    private static var fromAt: String?
    /// Up next, in order.
    private static var queue: [Row] = []
    /// The song Resume started, and where in it to start.
    private static var resumeAt: (id: String, seconds: Double)?
    /// The playing song's timed lines, the last one said, and whether to say when it has none.
    private static var lines: [(start: Double, text: String)]?
    private static var lineSaid = -1
    private static var sayNoLines = false
    private static var keptAt = -1.0
    private static var waitingForPicks = false
    private static var endSaid = ""

    private static let defaults = UserDefaults.standard

    static func start() {
        Core.listen(heard)
        let commands = MPRemoteCommandCenter.shared()
        commands.playCommand.addTarget { _ in
            guard playing != nil, let player else { return .noActionableNowPlayingItem }
            player.play()
            return .success
        }
        commands.pauseCommand.addTarget { _ in
            player?.pause()
            keepForResume()
            return .success
        }
        commands.togglePlayPauseCommand.addTarget { _ in _ = playOrPause(); return .success }
        commands.nextTrackCommand.addTarget { _ in next(atEnd: false); return .success }
        commands.previousTrackCommand.addTarget { _ in previous(); return .success }
        commands.stopCommand.addTarget { _ in stop(said: true); return .success }
        commands.skipForwardCommand.preferredIntervals = [NSNumber(value: seekSeconds)]
        commands.skipBackwardCommand.preferredIntervals = [NSNumber(value: seekSeconds)]
        commands.skipForwardCommand.addTarget { _ in seekBy(seekSeconds); return .success }
        commands.skipBackwardCommand.addTarget { _ in seekBy(-seekSeconds); return .success }
        // A phone call or Siri pauses the song; it goes on afterwards when the iPhone says it should.
        NotificationCenter.default.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { note in
            guard let raw = note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt, let kind = AVAudioSession.InterruptionType(rawValue: raw) else { return }
            switch kind {
            case .began:
                // The iPhone may have paused it already; it was playing if it played a moment ago.
                pausedByInterruption = pausedByInterruption || (playing != nil && Date().timeIntervalSince(lastHeardPlaying) < 0.5)
                keepForResume()
            case .ended:
                let options = AVAudioSession.InterruptionOptions(rawValue: note.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0)
                if pausedByInterruption && options.contains(.shouldResume) && playing != nil { player?.play() }
                pausedByInterruption = false
            @unknown default: break
            }
        }
    }

    private static var pausedByInterruption = false
    /// The last tick that found the song playing.
    private static var lastHeardPlaying = Date.distantPast

    private static func text(_ id: String, _ values: String...) -> String {
        var said = Core.text(id)
        for (i, value) in values.enumerated() { said = said.replacingOccurrences(of: "{\(i)}", with: value) }
        return said
    }

    private static func heard(_ event: Json) {
        switch event.str("event") {
        case "song": startPlaying(event)
        // A song moved to the trash or deleted stops if it's the one playing, and leaves Up next.
        case "removed":
            let ids = (event["ids"] as? [String]) ?? []
            queue.removeAll { ids.contains($0.id) }
            if let playing, ids.contains(playing) { stop() }
        case "autoplay": picked(event.list("rows"))
        case "signed_out":
            queue.removeAll()
            stop()
            forgetResume()
        // Only while lyrics are being read: one switched off before its lines came isn't armed.
        case "timed_lyrics":
            guard event.str("id") == playing, defaults.bool(forKey: "live_lyrics") else { return }
            lines = event.list("lines").map { ($0["start"] as? Double ?? 0, $0.str("text")) }
            lineSaid = -1
            if (lines ?? []).isEmpty && sayNoLines { Core.say(text("no_timed_lyrics")) }
        default: break
        }
    }

    /// Asks for a song's file; it plays when the file is in.
    static func play(_ row: Row, from list: Screen?, queued: Bool = false) {
        // Resume's place goes with the song Resume asked for, and with no other.
        if resumeAt?.id != row.id { resumeAt = nil }
        guard row.canPlay else {
            resumeAt = nil
            return Core.say(Core.text("not_ready"))
        }
        wanted = row
        wantedFrom = list
        wantedQueued = queued
        Core.send(["op": "play", "clip": row.clip])
    }

    /// Whether this song is the one waited for, which then no longer is: fetching it failed.
    static func gaveUp(on id: String) -> Bool {
        guard wanted?.id == id else { return false }
        wanted = nil
        resumeAt = nil
        return true
    }

    /// A list took the place of another on screen: what plays from the old one goes on from the new one.
    static func moved(_ old: Screen, _ new: Screen) {
        if from === old { from = new }
        if wantedFrom === old { wantedFrom = new }
    }

    private static func startPlaying(_ event: Json) {
        let id = event.str("id")
        // Another song was asked for meanwhile, or Stop was pressed.
        guard let row = wanted, row.id == id else { return }
        wanted = nil
        let file = URL(fileURLWithPath: event.str("path"))
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .default)
        try? AVAudioSession.sharedInstance().setActive(true)
        let startAt = resumeAt?.id == id ? resumeAt?.seconds ?? 0 : 0
        resumeAt = nil
        let made = AVPlayer(url: file)
        if let endObserver { NotificationCenter.default.removeObserver(endObserver) }
        endObserver = NotificationCenter.default.addObserver(forName: .AVPlayerItemDidPlayToEndTime, object: made.currentItem, queue: .main) { _ in next(atEnd: true) }
        if let failObserver { NotificationCenter.default.removeObserver(failObserver) }
        failObserver = NotificationCenter.default.addObserver(forName: .AVPlayerItemFailedToPlayToEndTime, object: made.currentItem, queue: .main) { _ in didntPlay() }
        player?.pause()
        player = made
        if startAt > 0 { made.seek(to: CMTime(seconds: startAt, preferredTimescale: 1000)) }
        made.play()
        playing = id
        playingRow = row
        playingTitle = event.str("title")
        if !wantedQueued {
            from = wantedFrom
            fromAt = id
        }
        keepNewestFiles(file)
        lines = nil
        sayNoLines = false
        if defaults.bool(forKey: "live_lyrics") { askForLines(row) }
        // The song is kept for Resume once; afterwards only where it is.
        defaults.set(jsonText(row.json), forKey: "resume_row")
        defaults.set(startAt, forKey: "resume_seconds")
        keptAt = startAt
        MPNowPlayingInfoCenter.default().nowPlayingInfo = [MPMediaItemPropertyTitle: event.str("title"), MPMediaItemPropertyArtist: event.str("artist")]
        showCover(event.str("image"), for: id)
        startTicking()
        fetchAhead()
    }

    /// The song's cover picture on the lock screen and in Control Center, once it's fetched, if the song still plays.
    private static func showCover(_ address: String, for id: String) {
        guard let url = URL(string: address), url.scheme == "https" else { return }
        URLSession.shared.dataTask(with: url) { data, _, _ in
            guard let data, let picture = UIImage(data: data) else { return }
            DispatchQueue.main.async {
                guard playing == id, var shown = MPNowPlayingInfoCenter.default().nowPlayingInfo else { return }
                shown[MPMediaItemPropertyArtwork] = MPMediaItemArtwork(boundsSize: picture.size) { _ in picture }
                MPNowPlayingInfoCenter.default().nowPlayingInfo = shown
            }
        }.resume()
    }

    /// Where the song is, and how long it is, for the lock screen's place in the song.
    private static func showPlace() {
        guard var shown = MPNowPlayingInfoCenter.default().nowPlayingInfo else { return }
        shown[MPNowPlayingInfoPropertyElapsedPlaybackTime] = position
        shown[MPMediaItemPropertyPlaybackDuration] = length
        shown[MPNowPlayingInfoPropertyPlaybackRate] = isPlaying ? 1.0 : 0.0
        MPNowPlayingInfoCenter.default().nowPlayingInfo = shown
    }

    /// The song after the playing one is fetched now, so it starts at once when its turn comes.
    private static func fetchAhead() {
        guard playing != nil, let next = following() else { return }
        Core.send(["op": "fetch_ahead", "clip": next.clip])
    }

    private static func following() -> Row? { queue.first(where: { $0.canPlay }) ?? afterInList() }

    /// Nil when the last song played from the list has left it (the list was read again).
    private static func afterInList() -> Row? {
        guard let rows = from?.rows, let at = rows.firstIndex(where: { $0.id == fromAt }) else { return nil }
        return rows[(at + 1)...].first { $0.isSong && $0.canPlay }
    }

    /// The next song: Up next's first, or the one after in the list it's playing from, fetching the list's next
    /// page when it has one. `atEnd`: the song ended by itself, so the end of the list is said.
    static func next(atEnd: Bool) {
        guard playing != nil else {
            if !atEnd { Core.say(Core.text("nothing_playing")) }
            return
        }
        if let queued = queue.first(where: { $0.canPlay }) {
            queue.removeAll { $0.id == queued.id }
            return play(queued, from: from, queued: true)
        }
        guard let list = from else { return ended(atEnd, Core.text("stopped")) }
        let was = playing
        if let next = afterInList() {
            play(next, from: list)
        } else if list.more?({ if playing == was && wanted == nil { next(atEnd: atEnd) } }) == true {
            // Once the page is in, unless another song was chosen meanwhile.
        } else {
            ended(atEnd, list.end ?? Core.text("stopped"))
        }
    }

    /// The list has no song after this one. When the song ended by itself and Settings allows it, songs Suno
    /// picks keep playing, as on the desktop; otherwise the end is said.
    private static func ended(_ atEnd: Bool, _ said: String) {
        if atEnd, let seed = playing, !waitingForPicks, defaults.bool(forKey: "autoplay") {
            endSaid = said
            waitingForPicks = Core.ask(["op": "autoplay", "seed": seed]) == nil
            if waitingForPicks { return }
        }
        waitingForPicks = false
        if atEnd { finished() }
        Core.say(said)
    }

    /// The last song ended: nothing plays, the lock screen no longer shows it, and other apps may play again.
    private static func finished() {
        playing = nil
        playingRow = nil
        lines = nil
        timer?.invalidate()
        MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
        letOthersPlay()
    }

    private static func letOthersPlay() {
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    /// The song's file couldn't be played: that's said, and nothing more plays.
    private static func didntPlay() {
        guard playing != nil else { return }
        stop()
        Core.say(Core.text("went_wrong"), level: "error")
    }

    private static func picked(_ rows: [Json]) {
        guard waitingForPicks else { return }
        waitingForPicks = false
        if wanted != nil || isPlaying { return }
        if rows.isEmpty {
            finished()
            return Core.say(endSaid)
        }
        queue.append(contentsOf: rows.map(Row.init))
        next(atEnd: true)
    }

    static func previous() {
        guard playing != nil, let list = from else {
            if playing == nil { Core.say(Core.text("nothing_playing")) } else { player?.seek(to: .zero) }
            return
        }
        let at = list.rows.firstIndex { $0.id == fromAt } ?? 0
        if let before = list.rows[..<at].last(where: { $0.isSong && $0.canPlay }) {
            play(before, from: list)
        } else {
            player?.seek(to: .zero)
            Core.say(text("first_song"))
        }
    }

    private static var isPlaying: Bool { (player?.rate ?? 0) > 0 }
    private static var position: Double { player?.currentTime().seconds.nanToZero ?? 0 }
    private static var length: Double { player?.currentItem?.duration.seconds.nanToZero ?? 0 }

    static func seekBy(_ seconds: Double) {
        guard playing != nil, let player else { return Core.say(Core.text("nothing_playing")) }
        player.seek(to: CMTime(seconds: max(position + seconds, 0), preferredTimescale: 1000))
    }

    /// Back or forward a part of the song, in percent of its length.
    static func seekPercent(_ percent: Int) {
        guard length > 0 else { return Core.say(Core.text("nothing_playing")) }
        seekBy(length * Double(percent) / 100)
    }

    static func restart() {
        guard playing != nil else { return Core.say(Core.text("nothing_playing")) }
        player?.seek(to: .zero)
    }

    /// Pauses or goes on, saying which. False when nothing is playing.
    static func playOrPause() -> Bool {
        guard playing != nil, let player else { return false }
        if isPlaying {
            player.pause()
            keepForResume()
            Core.say(Core.text("paused"))
        } else {
            player.play()
            Core.say(Core.text("playing"))
        }
        return true
    }

    /// The cue that VoiceOver reached the playing song: the desktop's soft 30 ms tick, made here, over the song.
    private static let tick: AVAudioPlayer? = {
        let rate = 44_100
        let count = rate * 30 / 1000
        var samples = Data(capacity: count * 2)
        for i in 0..<count {
            let t = Double(i) / Double(rate)
            let value = Int16(sin(2 * .pi * 1800 * t) * exp(-t * 180) * 0.3 * Double(Int16.max))
            withUnsafeBytes(of: value.littleEndian) { samples.append(contentsOf: $0) }
        }
        // A WAV file around the samples, so the system's player takes it.
        var wav = Data()
        func put<T: FixedWidthInteger>(_ value: T) { withUnsafeBytes(of: value.littleEndian) { wav.append(contentsOf: $0) } }
        wav.append(contentsOf: Array("RIFF".utf8)); put(UInt32(36 + samples.count))
        wav.append(contentsOf: Array("WAVEfmt ".utf8)); put(UInt32(16)); put(UInt16(1)); put(UInt16(1))
        put(UInt32(rate)); put(UInt32(rate * 2)); put(UInt16(2)); put(UInt16(16))
        wav.append(contentsOf: Array("data".utf8)); put(UInt32(samples.count))
        wav.append(samples)
        return try? AVAudioPlayer(data: wav)
    }()

    static func click() {
        guard let tick else { return }
        tick.currentTime = 0
        tick.play()
    }

    /// Pauses what's playing, without a word: Listen for Credits' songs are about to play.
    static func pauseIfPlaying() {
        if isPlaying { player?.pause() }
    }

    static func stop(said: Bool = false) {
        wanted = nil
        waitingForPicks = false
        resumeAt = nil
        playing = nil
        playingRow = nil
        from = nil
        fromAt = nil
        lines = nil
        timer?.invalidate()
        player?.pause()
        player = nil
        MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
        letOthersPlay()
        if said { Core.say(Core.text("stopped")) }
    }

    /// What's playing: the song and where it is, as the desktop's F3 says it.
    static func nowPlaying() {
        guard playing != nil, player != nil else { return Core.say(Core.text("nothing_playing")) }
        let at = time(position)
        let place = length > 0 ? text("of", at, time(length)) : at
        Core.say(text(isPlaying ? "playing_at" : "paused_at", playingTitle, place))
    }

    private static func time(_ seconds: Double) -> String {
        let total = Int(seconds)
        let (h, m, s) = (total / 3600, total / 60 % 60, total % 60)
        return h > 0 ? String(format: "%d:%02d:%02d", h, m, s) : String(format: "%d:%02d", m, s)
    }

    // ── Up next ─────────────────────────────────────────────────────────

    private static func title(_ row: Row) -> String {
        let named = (row.clip["title"] as? String) ?? ""
        return named.trimmingCharacters(in: .whitespaces).isEmpty ? row.text : named
    }

    /// Add to queue (last) or Play next (first).
    static func enqueue(_ row: Row, first: Bool) {
        guard row.canPlay else { return Core.say(text("cant_play_yet", title(row))) }
        queue.removeAll { $0.id == row.id }
        if first { queue.insert(row, at: 0) } else { queue.append(row) }
        Core.say(first ? text("plays_next", title(row)) : text("added_to_queue", title(row)))
        fetchAhead()
    }

    static func queued() -> [Row] { queue }

    static func unqueue(_ row: Row) {
        queue.removeAll { $0.id == row.id }
        Core.say(text("removed_from_queue", title(row)))
        fetchAhead()
    }

    static func clearQueue() {
        guard !queue.isEmpty else { return Core.say(text("queue_empty")) }
        queue.removeAll()
        Core.say(text("queue_cleared"))
        fetchAhead()
    }

    /// A song picked in the Up next list plays from there, and leaves it.
    static func playQueued(_ row: Row) {
        queue.removeAll { $0.id == row.id }
        play(row, from: from, queued: true)
    }

    // ── Resume ──────────────────────────────────────────────────────────

    /// The last song played, from where it was.
    static func resume() {
        guard let saved = defaults.string(forKey: "resume_row"), let json = parseJson(saved) as? Json else { return Core.say(text("nothing_to_resume")) }
        let row = Row(json)
        let seconds = defaults.double(forKey: "resume_seconds")
        resumeAt = (row.id, seconds)
        Core.say(text("resuming", title(row), time(seconds)))
        play(row, from: nil)
    }

    /// Where the song is, for Resume; written only when it has moved, as the desktop does.
    private static func keepForResume() {
        guard playingRow != nil else { return }
        let seconds = position.rounded(.down)
        let at = length > 0 && length - seconds < startOverWithin ? 0 : seconds
        guard at != keptAt else { return }
        keptAt = at
        defaults.set(at, forKey: "resume_seconds")
    }

    private static func forgetResume() {
        defaults.removeObject(forKey: "resume_row")
        defaults.removeObject(forKey: "resume_seconds")
    }

    // ── Lyrics as they're sung ──────────────────────────────────────────

    static func toggleLiveLyrics() {
        let on = !defaults.bool(forKey: "live_lyrics")
        defaults.set(on, forKey: "live_lyrics")
        Core.say(text(on ? "lyrics_on" : "lyrics_off"))
        lines = nil
        if on, let row = playingRow {
            sayNoLines = true
            askForLines(row)
        }
    }

    static func toggleAllLines() {
        let on = !defaults.bool(forKey: "all_lyric_lines")
        defaults.set(on, forKey: "all_lyric_lines")
        Core.say(text(on ? "all_lines_on" : "all_lines_off"))
        if defaults.bool(forKey: "live_lyrics"), let row = playingRow { askForLines(row) }
    }

    private static func askForLines(_ row: Row) {
        Core.send(["op": "timed_lyrics", "clip": row.clip, "all_lines": defaults.bool(forKey: "all_lyric_lines")])
    }

    /// Every tenth of a second while playing: the line being sung, said once it starts; and now and then, where
    /// the song is, for Resume.
    private static func startTicking() {
        timer?.invalidate()
        var lastKept = Date()
        var lastShown = Date.distantPast
        let ticking = Timer(timeInterval: 0.1, repeats: true) { _ in
            guard playing != nil else { return }
            if player?.currentItem?.status == .failed { return didntPlay() }
            // The lock screen's place in the song, once a second, paused or not.
            if Date().timeIntervalSince(lastShown) >= 1 {
                lastShown = Date()
                showPlace()
            }
            guard isPlaying else { return }
            lastHeardPlaying = Date()
            if let all = lines {
                let at = position + lyricsLead
                let index = all.lastIndex { $0.start <= at } ?? -1
                if index != lineSaid {
                    lineSaid = index
                    if index >= 0, !all[index].text.trimmingCharacters(in: .whitespaces).isEmpty { Core.sayNow(all[index].text) }
                }
            }
            if Date().timeIntervalSince(lastKept) >= 5 {
                lastKept = Date()
                keepForResume()
            }
        }
        // In the common mode, so lines are still said while a list is being scrolled.
        RunLoop.main.add(ticking, forMode: .common)
        timer = ticking
    }

    /// Song files are kept for playing again; only the newest few stay.
    private static func keepNewestFiles(_ current: URL) {
        try? FileManager.default.setAttributes([.modificationDate: Date()], ofItemAtPath: current.path)
        let all = (try? FileManager.default.contentsOfDirectory(at: Core.songDir, includingPropertiesForKeys: [.contentModificationDateKey])) ?? []
        let newestFirst = all.sorted {
            let a = (try? $0.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast
            let b = (try? $1.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast
            return a > b
        }
        // A song is kept as it came and as the WAV played here, so twice as many files.
        for old in newestFirst.dropFirst(songFilesKept * 2) { try? FileManager.default.removeItem(at: old) }
    }
}

extension Double {
    var nanToZero: Double { isNaN || isInfinite ? 0 : self }
}
